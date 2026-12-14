//! Studio native layout jobs only. No transport, gallery uploads or face activation here.
//! The existing watch worker serializes RPCs. The UI owns the debounce and cancellation.
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use crate::{
    proto::{self, GalleryWidget, Packet, Tlv, WatchFaceLayout},
    watch::{ConnectedWatch, TransferState},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const QUIET: Duration = Duration::from_millis(420);
const QUEUE_LIMIT: Duration = Duration::from_secs(3);
const READ_LIMIT: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(40);
const MANUAL: &str = "Incomplete slot data · refresh slots";
const UNVERIFIED: &str = "Not verified - check the watch";
const VERIFIED: &str = "Verified on watch";
const SAME: &str = "Already matches watch";
const IDLE: &str = "Auto sync ready";
const CANCELED: &str = "Auto sync canceled";
const REJECTED: &str = "Watch rejected layout";
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AutoReply {
    id: u64,
    message: &'static str,
}

impl AutoReply {
    pub fn status(&self) -> &'static str {
        self.message
    }
    pub fn verified(&self) -> bool {
        matches!(self.message, VERIFIED | SAME)
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Slot {
    Photo {
        index: u8,
        name: String,
    },
    Video {
        index: u8,
        name: String,
        kind: u8,
        png: String,
        hidden: bool,
    },
}

impl Slot {
    fn name(&self) -> &str {
        match self {
            Self::Photo { name, .. } | Self::Video { name, .. } => name,
        }
    }
    fn visible(&self) -> bool {
        !matches!(self, Self::Video { hidden: true, .. })
    }
    fn editable(&self) -> bool {
        matches!(
            self,
            Self::Photo { .. }
                | Self::Video {
                    kind: 2,
                    hidden: false,
                    ..
                }
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    session: u64,
    video: bool,
    face: String,
    version: String,
    flags: u32,
    capacity: u8,
    slots: Vec<Slot>,
    selected: usize,
}

fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && s.trim() == s && !s.chars().any(char::is_control)
}

impl Target {
    fn capture(w: &ConnectedWatch, video: bool, selected: Option<&str>) -> Option<Self> {
        if w.layout_session == 0 || w.call_id.is_some()
            || !matches!(w.transfer, TransferState::Idle)
            || w.contact_device != crate::watch::contact_gate::ContactDevice::CurrentD3
        {
            return None;
        }
        let mut current = w.faces.iter().filter(|f| f.is_current());
        let f = current.next()?;
        if current.next().is_some()
            || f.is_video() != video
            || f.is_photo() == video
            || !name_ok(&f.name)
            || !name_ok(&f.version)
            || f.expand_type != 0
            || w.faces.iter().filter(|a| a.name == f.name).count() != 1
        {
            return None;
        }
        let capacity = if video { w.video_max } else { w.gallery_max };
        let count = if video {
            w.gallery_videos.len()
        } else {
            w.gallery_photos.len()
        };
        if count == 0 || count > usize::from(capacity) {
            return None;
        }
        let mut slots: Vec<Slot> = Vec::with_capacity(count);
        for i in 0..count {
            let slot = if video {
                let v = w.gallery_videos.get(i)?;
                if usize::from(v.index) != i + 1
                    || !matches!(v.kind, 1 | 2)
                    || v.is_custom() != (v.kind == 2)
                    || (!v.png.is_empty() && !name_ok(&v.png))
                {
                    return None;
                }
                Slot::Video {
                    index: v.index,
                    name: v.mp4.clone(),
                    kind: v.kind,
                    png: v.png.clone(),
                    hidden: v.hidden,
                }
            } else {
                let p = w.gallery_photos.get(i)?;
                if usize::from(p.index) != i {
                    return None;
                }
                Slot::Photo {
                    index: p.index,
                    name: p.name.clone(),
                }
            };
            if !name_ok(slot.name()) || slots.iter().any(|a| a.name().eq_ignore_ascii_case(slot.name())) {
                return None;
            }
            slots.push(slot);
        }
        let mut matches = slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.visible() && selected.is_none_or(|name| name == slot.name()));
        let (index, slot) = matches.next()?;
        if !slot.editable() || matches.next().is_some() {
            return None;
        }
        Some(Self {
            session: w.layout_session,
            video,
            face: f.name.clone(),
            version: f.version.clone(),
            flags: f.face_type,
            capacity,
            selected: index,
            slots,
        })
    }
}

// Merge only deliberate field edits. A local preset may differ from every watch row.
#[derive(Clone, PartialEq, Eq)]
struct Change {
    before: WatchFaceLayout,
    after: WatchFaceLayout,
}
impl Change {
    fn merge(&self, current: &mut WatchFaceLayout) {
        let (b, a) = (&self.before, &self.after);
        if a.style != b.style {
            current.style = a.style;
        }
        if a.pos != b.pos || !WatchFaceLayout::valid_positions(current.style).contains(&current.pos) {
            current.pos = a.pos;
        }
        if a.size != b.size || !WatchFaceLayout::valid_sizes(current.style).contains(&current.size) {
            current.size = a.size;
        }
        if a.font != b.font {
            current.font = a.font;
        }
        if a.color != b.color {
            current.color.clone_from(&a.color);
        }
        // Wrist-driven switching is behavior, not a cosmetic. Keep its fresh value.
        for ((target, new), old) in current.widgets.iter_mut().zip(a.widgets).zip(b.widgets) {
            if new != old {
                *target = new;
            }
        }
    }
}

#[derive(Clone)]
pub struct AutoRequest {
    id: u64,
    target: Arc<Target>,
    edit: Change,
    created: Instant,
    canceled: Arc<AtomicBool>,
    phase: Arc<AtomicU8>,
    observed: Arc<std::sync::OnceLock<Vec<WatchFaceLayout>>>,
}
impl std::fmt::Debug for AutoRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutoRequest")
            .field("id", &self.id)
            .field("video", &self.target.video)
            .finish_non_exhaustive()
    }
}

pub struct LayoutAuto {
    enabled: bool,
    target: Option<Arc<Target>>,
    pending: Option<(Instant, Change)>,
    running: Option<AutoRequest>,
    last: Option<Change>,
    message: &'static str,
}
impl Default for LayoutAuto {
    fn default() -> Self {
        Self {
            enabled: true,
            target: None,
            pending: None,
            running: None,
            last: None,
            message: "Connect for auto sync",
        }
    }
}
impl LayoutAuto {
    pub fn target_name(&self)->Option<&str>{
        let target=self.target.as_ref()?;
        target.slots.get(target.selected).map(Slot::name)
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, value: bool) {
        if value != self.enabled {
            self.cancel();
            self.enabled = value;
            self.message = if self.target.is_some() { IDLE } else { MANUAL };
        }
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.last = None;
        self.message = CANCELED;
        if let Some(req) = self.running.take() {
            req.canceled.store(true, Ordering::Release);
            if req.phase.load(Ordering::Acquire) >= 2 {
                self.message = UNVERIFIED;
            }
        }
    }
    pub fn bind(&mut self, w: Option<&ConnectedWatch>, video: bool) {
        self.bind_target(w, video, None);
    }
    pub fn bind_target(&mut self, w: Option<&ConnectedWatch>, video: bool, slot: Option<&str>) {
        let target = w.and_then(|watch| Target::capture(watch, video, slot));
        if self.target.as_deref() != target.as_ref() {
            self.cancel();
            self.target = target.map(Arc::new);
            self.message = if self.target.is_some() { IDLE } else { MANUAL };
        }
        if self.target.is_none() {
            self.message = match w {
                None => "Connect a watch to sync",
                Some(w) if !matches!(w.transfer, TransferState::Idle) => "Wait for the transfer to finish",
                Some(w) if w.contact_device!=crate::watch::contact_gate::ContactDevice::CurrentD3 => "Watch session not confirmed",
                Some(w) if !w.faces.iter().any(|f| f.is_current() && if video{f.is_video()}else{f.is_photo()}) =>
                    if video{"Activate the Video face on your watch"}else{"Activate the Photo face on your watch"},
                Some(w) if slot.is_none() && if video{w.gallery_videos.iter().any(|v|v.kind==2&&!v.hidden)}else{!w.gallery_photos.is_empty()} => "Choose a slot for clock and widget edits",
                Some(w) if if video{w.gallery_videos.is_empty()}else{w.gallery_photos.is_empty()} =>"No slots loaded · refresh the gallery",
                Some(_) => MANUAL,
            };
        } else if let Some(reply) = w.and_then(|w| w.layout_reply) {
            self.complete(reply);
        }
    }
    pub fn edit(&mut self, before: &WatchFaceLayout, after: &WatchFaceLayout, now: Instant) {
        if !self.enabled || self.target.is_none() || before == after {
            return;
        }
        // Exclude the manual wrist setting from both change detection and coalescing.
        let mut b = before.clone();
        let mut a = after.clone();
        b.wrist_switch = false;
        a.wrist_switch = false;
        let (before, after) = (&b, &a);
        if before == after {
            return;
        }
        if !valid_layout(after) {
            self.cancel();
            self.message = MANUAL;
            return;
        }
        if self.pending.as_ref().is_some_and(|(_, p)| p.after == *after) {
            return;
        }
        let first = self
            .pending
            .take()
            .map(|(_, p)| p)
            .filter(|p| p.after == *before)
            .map_or_else(|| before.clone(), |p| p.before);
        let change = Change {
            before: first,
            after: after.clone(),
        };
        if change.before == change.after
            || self.running.as_ref().is_some_and(|r| r.edit.after == *after)
            || (self.running.is_none() && self.last.as_ref() == Some(&change))
        {
            return;
        }
        self.pending = Some((now + QUIET, change));
    }
    pub fn next_due(&self) -> Option<Instant> {
        self.running
            .as_ref()
            .map(|r| r.created + TIMEOUT)
            .or_else(|| self.pending.as_ref().map(|(due, _)| *due))
    }
    pub fn poll(&mut self, now: Instant) -> Option<AutoRequest> {
        if self
            .running
            .as_ref()
            .is_some_and(|r| now.saturating_duration_since(r.created) >= TIMEOUT)
        {
            self.cancel();
            self.message = UNVERIFIED;
            return None;
        }
        if !self.enabled || self.running.is_some() || self.pending.as_ref()?.0 > now {
            return None;
        }
        let target = self.target.clone()?;
        let (due, edit) = self.pending.take()?;
        if now.saturating_duration_since(due) > QUEUE_LIMIT {
            self.message = CANCELED;
            return None;
        }
        let req = AutoRequest {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            target,
            edit,
            created: now,
            canceled: Arc::new(AtomicBool::new(false)),
            phase: Arc::new(AtomicU8::new(0)),
            observed: Arc::new(std::sync::OnceLock::new()),
        };
        self.running = Some(req.clone());
        Some(req)
    }
    pub fn failed(&mut self, req: &AutoRequest) {
        self.complete(AutoReply {
            id: req.id,
            message: "Not queued · watch is busy",
        });
    }
    pub fn complete(&mut self, reply: AutoReply) {
        if self.running.as_ref().is_none_or(|r| r.id != reply.id) {
            return;
        }
        if let Some(req) = self.running.take() {
            req.canceled.store(true, Ordering::Release);
            self.last = reply.verified().then_some(req.edit);
        }
        if !reply.verified() {
            self.pending = None;
        } else if let Some((due, _)) = &mut self.pending {
            // A successful slow readback must not age out the next intentional edit.
            *due = (*due).max(Instant::now());
        }
        self.message = reply.message;
    }
    pub fn status(&self) -> &'static str {
        if !self.enabled {
            return "Auto sync off";
        }
        if let Some(req) = &self.running {
            return match req.phase.load(Ordering::Acquire) {
                2 => "Sending layout...",
                3 => "Checking watch...",
                _ => "Checking active layout...",
            };
        }
        if self.pending.is_some() {
            "Layout pending..."
        } else {
            self.message
        }
    }
}

// The normal gallery parser supplies defaults and uses the first row. Neither
// behavior is safe here. Accept only the known complete read schema; fail closed
// on extras, unsupported values, ambiguous identity or a changed slot roster.
fn valid_layout(l: &WatchFaceLayout) -> bool {
    l.normalized() == *l
        && l.color.len() == 9
        && l.color.starts_with('#')
        && l.color.bytes().skip(1).all(|c| c.is_ascii_hexdigit())
}

fn schema(t: &Tlv, required: &[u8], optional: &[u8]) -> Option<()> {
    let mut seen = [false; 256];
    for (tag, _) in &t.items {
        let used = seen.get_mut(usize::from(*tag))?;
        if *used || !(required.contains(tag) || optional.contains(tag)) {
            return None;
        }
        *used = true;
    }
    required.iter().all(|tag| t.get(*tag).is_some()).then_some(())
}
fn nested(bytes: &[u8]) -> Option<Tlv> {
    let t = Tlv::parse(bytes)?;
    (t.serialize() == bytes).then_some(t)
}
fn byte(t: &Tlv, tag: u8) -> Option<u8> {
    let [value] = t.get(tag)? else {
        return None;
    };
    Some(*value)
}
fn flag(t: &Tlv, tag: u8) -> Option<bool> {
    match byte(t, tag)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
fn text(t: &Tlv, tag: u8) -> Option<&str> {
    std::str::from_utf8(t.get(tag)?).ok()
}

fn read_widgets(t: &Tlv, video: bool) -> Option<[GalleryWidget; 4]> {
    let (outer, item, corner, option) = if video {
        (0x95, 0x96, 0x17, 0x18)
    } else {
        (0x93, 0x94, 0x15, 0x16)
    };
    let list = nested(t.get(outer)?)?;
    if list.items.len() != 4 {
        return None;
    }
    let mut slots = [GalleryWidget::None; 4];
    let mut seen = [false; 4];
    for (tag, raw) in list.items {
        if tag != item {
            return None;
        }
        let entry = nested(&raw)?;
        schema(&entry, &[corner, option], &[])?;
        let c = byte(&entry, corner)?;
        let n = byte(&entry, option)?;
        let idx = usize::from(c.checked_sub(1)?);
        if std::mem::replace(seen.get_mut(idx)?, true) {
            return None;
        }
        let widget = GalleryWidget::from_option(n);
        if widget.option_for_container(c) != n {
            return None;
        }
        *slots.get_mut(idx)? = widget;
    }
    Some(slots)
}

#[derive(Clone, PartialEq, Eq)]
struct Gallery {
    rows: Vec<WatchFaceLayout>,
    style: u8,
    pos: u8,
    photo_format: Option<u8>,
}
impl Gallery {
    fn parse(t: &Tlv, target: &Target) -> Option<Self> {
        let v = target.video;
        let (outer, item, pos, style, wrist) = if v {
            schema(t, &[1, 0x83, 0x0A, 0x0B, 0x0D, 0x95], &[0x7F])?;
            (0x83, 0x84, 0x0A, 0x0B, 0x0D)
        } else {
            schema(t, &[1, 0x84, 8, 9, 0x11, 0x93], &[0x0B, 0x7F])?;
            (0x84, 0x85, 8, 9, 0x11)
        };
        let photo_format = if !v && t.get(0x0B).is_some() {
            Some(byte(t, 0x0B).filter(|n| *n <= 2)?)
        } else {
            None
        };
        let (style, pos) = (byte(t, style)?, byte(t, pos)?);
        if byte(t, 1)? != target.capacity
            || !(1..=10).contains(&style)
            || !WatchFaceLayout::valid_positions(style).contains(&pos)
        {
            return None;
        }
        let list = nested(t.get(outer)?)?;
        if list.items.len() != target.slots.len() {
            return None;
        }
        let widgets = read_widgets(t, v)?;
        let wrist_switch = flag(t, wrist)?;
        let mut rows = Vec::with_capacity(list.items.len());
        for ((tag, raw), slot) in list.items.iter().zip(&target.slots) {
            if *tag != item {
                return None;
            }
            let r = nested(raw)?;
            let (style, font, size, pos, color) = match slot {
                Slot::Photo { index, name } => {
                    schema(&r, &[6, 7, 0x0C, 0x0E, 0x0F, 0x19, 0x29], &[])?;
                    if byte(&r, 6)? != *index || text(&r, 7)? != name {
                        return None;
                    }
                    (0x0E, 0x19, 0x29, 0x0C, 0x0F)
                }
                Slot::Video {
                    index,
                    name,
                    kind,
                    png,
                    hidden,
                } => {
                    schema(&r, &[5, 6, 7, 8, 9, 0x10, 0x11, 0x12, 0x13, 0x14], &[])?;
                    if byte(&r, 5)? != *index
                        || text(&r, 6)? != name
                        || byte(&r, 7)? != *kind
                        || text(&r, 8)? != png
                        || flag(&r, 9)? != *hidden
                    {
                        return None;
                    }
                    (0x10, 0x11, 0x12, 0x14, 0x13)
                }
            };
            let l = WatchFaceLayout {
                style: byte(&r, style)?,
                font: byte(&r, font)?,
                size: byte(&r, size)?,
                pos: byte(&r, pos)?,
                color: text(&r, color)?.to_owned(),
                wrist_switch,
                widgets,
            };
            if !valid_layout(&l) {
                return None;
            }
            rows.push(l);
        }
        Some(Self {
            rows,
            style,
            pos,
            photo_format,
        })
    }

    fn edited(&self, t: &Target, edit: &Change) -> Option<Self> {
        let mut next = self.clone();
        let row = next.rows.get_mut(t.selected)?;
        let old = (row.style, row.pos);
        edit.merge(row);
        if !valid_layout(row) {
            return None;
        }
        if old != (row.style, row.pos) && t.slots.iter().filter(|s| s.visible()).count() == 1 {
            if (self.style, self.pos) != old {
                return None;
            }
            next.style = row.style;
            next.pos = row.pos;
        }
        // The four corners and wrist preference exist only once per face.
        let (wrist, widgets) = (row.wrist_switch, row.widgets);
        for l in &mut next.rows {
            l.wrist_switch = wrist;
            l.widgets = widgets;
        }
        Some(next)
    }

    fn write(&self, t: &Target) -> Option<Tlv> {
        if self.rows.len() != t.slots.len() {
            return None;
        }
        let mut list = Tlv::new();
        for (slot, l) in t.slots.iter().zip(&self.rows) {
            match slot {
                Slot::Photo { index, name } => {
                    // Use the stock encoder for its fixed write-only markers, but never
                    // let it broadcast a single clock to every row or renumber this ID.
                    let photo = proto::GalleryPhoto {
                        index: *index,
                        name: name.clone(),
                        layout: l.pos,
                        color: l.color.clone(),
                    };
                    let single = proto::build_gallery_save(&[photo], l);
                    let wrapped = nested(single.get(0x82)?)?;
                    let mut row = nested(wrapped.get(0x83)?)?;
                    replace(&mut row, 4, vec![*index])?;
                    list = list.sub(0x83, &row);
                }
                Slot::Video {
                    index,
                    name,
                    kind,
                    png,
                    hidden,
                } => {
                    let video = proto::GalleryVideo {
                        index: *index,
                        mp4: name.clone(),
                        kind: *kind,
                        png: png.clone(),
                        hidden: *hidden,
                        style: l.style,
                        pos: l.pos,
                        color: l.color.clone(),
                    };
                    let single = proto::build_video_save(&[video], l);
                    let wrapped = nested(single.get(0x83)?)?;
                    let mut row = nested(wrapped.get(0x84)?)?;
                    replace(&mut row, 5, vec![*index])?;
                    replace(&mut row, 8, png.as_bytes().to_vec())?;
                    list = list.sub(0x84, &row);
                }
            }
        }
        let mut shared = self.rows.get(t.selected)?.clone();
        shared.style = self.style;
        shared.pos = self.pos;
        let mut body = if t.video {
            proto::build_video_save(&[], &shared)
        } else {
            proto::build_gallery_save(&[], &shared)
        };
        replace(&mut body, 1, vec![u8::try_from(self.rows.len()).ok()?])?;
        replace(&mut body, if t.video { 0x83 } else { 0x82 }, list.serialize())?;
        (body.serialize().len() < 60_000).then_some(body)
    }
}
fn replace(t: &mut Tlv, tag: u8, value: Vec<u8>) -> Option<()> {
    t.items.iter_mut().find(|(k, _)| *k == tag)?.1 = value;
    Some(())
}

fn checked(packet: Packet, cid: u8) -> Option<Tlv> {
    if packet.sid != 0x27 || packet.cid != cid || packet.is_encrypted() {
        return None;
    }
    let t = packet.tlv?;
    if t.items.iter().filter(|(k, _)| *k == 0x7F).count() > 1
        || (t.get(0x7F).is_some() && !matches!(t.get_u64(0x7F)?, 0 | 100_000))
    {
        return None;
    }
    Some(t)
}
fn active(t: &Tlv, target: &Target) -> Option<()> {
    schema(t, &[0x81], &[0x7F])?;
    let list = nested(t.get(0x81)?)?;
    let mut found = false;
    let mut names = std::collections::BTreeSet::new();
    for (tag, bytes) in list.items {
        if tag != 0x82 {
            return None;
        }
        let f = nested(&bytes)?;
        schema(&f, &[3, 4, 5], &[6, 0x10])?;
        let (name, version) = (text(&f, 3)?, text(&f, 4)?);
        if !name_ok(name) || !name_ok(version) || !names.insert(name.to_ascii_lowercase()) {
            return None;
        }
        let flags = u32::try_from(f.get_u64(5)?).ok()?;
        if flags & 1 != 0 {
            if found
                || name != target.face
                || version != target.version
                || flags != target.flags
                || (f.get(0x10).is_some() && f.get_u64(0x10)? != 0)
            {
                return None;
            }
            found = true;
        }
    }
    found.then_some(())
}

/// Decode one exact slot on a normal refresh. The caller must pass the checked
/// 27/08 or 27/0F body and discard cached results on failed reads/session changes.
/// This supplies an editor value, not evidence that a new write succeeded.
pub fn layout_from_read(
    w: &ConnectedWatch,
    video: bool,
    slot: Option<&str>,
    tlv: &Tlv,
) -> Option<(String, WatchFaceLayout)> {
    if tlv.get(0x7F).is_some() && !matches!(tlv.get_u64(0x7F)?, 0 | 100_000) {
        return None;
    }
    let t = Target::capture(w, video, slot)?;
    let gallery = Gallery::parse(tlv, &t)?;
    Some((
        t.slots.get(t.selected)?.name().to_owned(),
        gallery.rows.get(t.selected)?.clone(),
    ))
}

type Rpc<'a> = dyn FnMut(u8, &Tlv, bool) -> Result<Packet, String> + 'a;

impl AutoRequest {
    /// Only the selected row of a freshly validated read, never the first-row fallback.
    pub fn readback(&self, reply: AutoReply) -> Option<(String, WatchFaceLayout)> {
        if reply.id != self.id || !reply.verified() {
            return None;
        }
        Some((
            self.target.slots.get(self.target.selected)?.name().to_owned(),
            self.observed.get()?.get(self.target.selected)?.clone(),
        ))
    }
    /// Every editable row from this one verified read, including untouched clocks.
    /// Replace the cache for the entire face instead of reusing stale neighbours.
    pub fn readback_rows(&self, reply: AutoReply) -> Option<Vec<(String, WatchFaceLayout)>> {
        if reply.id != self.id || !reply.verified() {
            return None;
        }
        let rows = self.observed.get()?;
        if rows.len() != self.target.slots.len() {
            return None;
        }
        Some(
            self.target
                .slots
                .iter()
                .zip(rows)
                .filter(|(slot, _)| slot.editable())
                .map(|(slot, row)| (slot.name().to_owned(), row.clone()))
                .collect(),
        )
    }
    fn observe(&self, actual: &Gallery) -> bool {
        actual.rows.len() == self.target.slots.len() && self.observed.set(actual.rows.clone()).is_ok()
    }
    pub fn validate(&self, w: &ConnectedWatch) -> bool {
        !self.canceled.load(Ordering::Acquire)
            && self.target.slots.get(self.target.selected).is_some_and(|s| {
                Target::capture(w, self.target.video, Some(s.name())).as_ref() == Some(self.target.as_ref())
            })
    }
    fn read(&self, rpc: &mut Rpc<'_>) -> Option<Gallery> {
        let (cid, body) = if self.target.video {
            (0x0F, (1..=0x15).fold(Tlv::new(), Tlv::empty))
        } else {
            (
                0x08,
                [1, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13]
                    .into_iter()
                    .fold(Tlv::new(), Tlv::empty),
            )
        };
        if self.canceled.load(Ordering::Acquire) {
            return None;
        }
        let gallery = Gallery::parse(&checked(rpc(cid, &body, false).ok()?, cid)?, &self.target)?;
        if self.canceled.load(Ordering::Acquire) {
            return None;
        }
        let faces = checked(rpc(2, &Tlv::new().u8(1, 1).u8(2, 1), false).ok()?, 2)?;
        active(&faces, &self.target)?;
        Some(gallery)
    }
    // The transport owner must additionally call validate(live_watch) before each RPC.
    // In particular a queued job cannot move to another connection.
    pub fn run(&self, mut rpc: impl FnMut(u8, &Tlv, bool) -> Result<Packet, String>) -> AutoReply {
        let finish = |message| {
            let outcome = match message {
                VERIFIED => Outcome::Complete, // matched post-write readback, not just receipt
                SAME => Outcome::Skipped,         // already matches
                CANCELED => Outcome::Cancelled,
                MANUAL => Outcome::Unavailable,
                REJECTED => Outcome::Rejected,
                _ => Outcome::Unverified,
            };
            diagnose(Subsystem::Studio, Operation::Sync, outcome);
            AutoReply { id: self.id, message }
        };
        if self
            .phase
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
            || self.canceled.load(Ordering::Acquire)
            || self.created.elapsed() > QUEUE_LIMIT
        {
            return finish(CANCELED);
        }
        diagnose(Subsystem::Studio, Operation::Sync, Outcome::Started);
        let start = Instant::now();
        let Some(old) = self.read(&mut rpc) else {
            return finish(MANUAL);
        };
        let Some(next) = old.edited(&self.target, &self.edit) else {
            return finish(MANUAL);
        };
        if start.elapsed() > READ_LIMIT || self.canceled.load(Ordering::Acquire) {
            return finish(CANCELED);
        }
        if old == next {
            return finish(if self.observe(&old) { SAME } else { UNVERIFIED });
        }
        let Some(body) = next.write(&self.target) else {
            return finish(MANUAL);
        };
        let cid = if self.target.video { 0x10 } else { 9 };
        self.phase.store(2, Ordering::Release);
        if self.canceled.load(Ordering::Acquire) || start.elapsed() > READ_LIMIT {
            return finish(CANCELED);
        }
        let Ok(packet) = rpc(cid, &body, true) else {
            return finish(UNVERIFIED);
        };
        if packet.sid != 0x27 || packet.cid != cid || packet.is_encrypted() {
            return finish(UNVERIFIED);
        }
        if let Some(code) = packet.result_code()
            && !matches!(code, 0 | 100_000)
        {
            return finish(REJECTED);
        }
        if checked(packet, cid).is_none() {
            return finish(UNVERIFIED);
        }
        self.phase.store(3, Ordering::Release);
        if let Some(actual) = self.read(&mut rpc)
            && actual == next
            && !self.canceled.load(Ordering::Acquire)
            && self.observe(&actual)
        {
            finish(VERIFIED)
        } else {
            finish(UNVERIFIED)
        }
    }
}

impl Drop for LayoutAuto {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{GalleryPhoto, GalleryVideo, InstalledFace};
    type Test = Result<(), String>;
    fn watch(video: bool) -> ConnectedWatch {
        let mut w = ConnectedWatch {
            layout_session: 71,
            gallery_max: 20,
            video_max: 11,
            ..Default::default()
        };
        w.info.model = "RIV-B10".into();
        w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
        w.faces.push(InstalledFace {
            name: "studio".into(),
            version: "3".into(),
            face_type: if video { 0x11 } else { 0x21 },
            ..Default::default()
        });
        for (i, key) in [(0, "day"), (1, "night")] {
            w.gallery_photos.push(GalleryPhoto {
                index: i,
                name: format!("{key}.png"),
                ..Default::default()
            });
        }
        for (index, name, kind, hidden) in [
            (1, "A100_Default", 1, true),
            (2, "motion", 2, false),
            (3, "other", 2, true),
        ] {
            w.gallery_videos.push(GalleryVideo {
                index,
                mp4: format!("{name}.mp4"),
                kind,
                png: format!("{name}.png"),
                hidden,
                ..Default::default()
            });
        }
        w
    }
    fn faces(w: &ConnectedWatch) -> Tlv {
        let mut list = Tlv::new();
        for f in &w.faces {
            list = list.sub(
                0x82,
                &Tlv::new()
                    .str(3, &f.name)
                    .str(4, &f.version)
                    .u32(5, f.face_type)
                    .u8(0x10, 0),
            );
        }
        Tlv::new().sub(0x81, &list)
    }
    fn packet(cid: u8, body: &Tlv) -> Packet {
        Packet::new(0x27, cid, &body.serialize())
    }
    fn layout() -> WatchFaceLayout {
        WatchFaceLayout {
            style: 4,
            pos: 7,
            font: 6,
            size: 3,
            color: "#FF123456".into(),
            wrist_switch: true,
            ..Default::default()
        }
    }
    fn read_gallery(
        w: &ConnectedWatch,
        video: bool,
        rows: &[WatchFaceLayout],
        summary: &WatchFaceLayout,
    ) -> Tlv {
        let mut entries = Tlv::new();
        let mut corners = Tlv::new();
        for (i, opt) in summary.corner_pairs() {
            corners = if video {
                corners.sub(0x96, &Tlv::new().u8(0x17, i).u8(0x18, opt))
            } else {
                corners.sub(0x94, &Tlv::new().u8(0x15, i).u8(0x16, opt))
            };
        }
        if video {
            for (v, l) in w.gallery_videos.iter().zip(rows) {
                entries = entries.sub(
                    0x84,
                    &Tlv::new()
                        .u8(5, v.index)
                        .str(6, &v.mp4)
                        .u8(7, v.kind)
                        .str(8, &v.png)
                        .u8(9, u8::from(v.hidden))
                        .u8(0x10, l.style)
                        .u8(0x11, l.font)
                        .u8(0x12, l.size)
                        .str(0x13, &l.color)
                        .u8(0x14, l.pos),
                );
            }
            Tlv::new()
                .u8(1, w.video_max)
                .sub(0x83, &entries)
                .u8(0x0A, summary.pos)
                .u8(0x0B, summary.style)
                .u8(0x0D, u8::from(summary.wrist_switch))
                .sub(0x95, &corners)
        } else {
            for (v, l) in w.gallery_photos.iter().zip(rows) {
                entries = entries.sub(
                    0x85,
                    &Tlv::new()
                        .u8(6, v.index)
                        .str(7, &v.name)
                        .u8(0x0C, l.pos)
                        .u8(0x0E, l.style)
                        .str(0x0F, &l.color)
                        .u8(0x19, l.font)
                        .u8(0x29, l.size),
                );
            }
            Tlv::new()
                .u8(1, w.gallery_max)
                .sub(0x84, &entries)
                .u8(8, summary.pos)
                .u8(9, summary.style)
                .u8(0x0B, 2)
                .u8(0x11, u8::from(summary.wrist_switch))
                .sub(0x93, &corners)
        }
    }
    fn queued(
        w: &ConnectedWatch,
        video: bool,
        slot: Option<&str>,
    ) -> Result<(LayoutAuto, AutoRequest), String> {
        let mut auto = LayoutAuto::default();
        let now = Instant::now();
        auto.bind_target(Some(w), video, slot);
        let before = WatchFaceLayout::default();
        let after = WatchFaceLayout {
            font: 8,
            ..before.clone()
        };
        auto.edit(&before, &after, now);
        let job = auto.poll(now + QUIET).ok_or("expected queued edit")?;
        Ok((auto, job))
    }
    fn simulate(
        req: &AutoRequest,
        w: &ConnectedWatch,
        initial: &Tlv,
        after: &Tlv,
    ) -> (AutoReply, Vec<(u8, Tlv)>) {
        let mut calls = vec![];
        let mut written = false;
        let reply = req.run(|cid, tlv, sliced| {
            assert!(req.validate(w));
            calls.push((cid, tlv.clone()));
            assert_eq!(sliced, matches!(cid, 9 | 0x10));
            match cid {
                2 => Ok(packet(2, &faces(w))),
                8 | 0x0F => Ok(packet(cid, if written { after } else { initial })),
                9 | 0x10 if !written => {
                    written = true;
                    Ok(packet(cid, &Tlv::new().u32(0x7F, 100_000)))
                }
                _ => Err("unexpected operation".into()),
            }
        });
        (reply, calls)
    }
    #[test]
    fn riva_b10_clock_changes_one_of_five_active_videos_and_never_touches_stock() -> Test {
        let mut w=watch(true);
        w.info.model="Riva-B10".into();
        w.info.firmware="7.0.0.109(SP28C00M01)".into();
        w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
        w.gallery_videos=(1..=11).map(|index| {
            let custom=index<=5;
            let name=if custom{format!("motion{index}")}else{format!("A100_Rom{index}")};
            GalleryVideo{index,kind:if custom{2}else{1},hidden:!custom,mp4:format!("{name}.mp4"),png:format!("{name}.png"),..Default::default()}
        }).collect();
        assert!(queued(&w,true,None).is_err());
        let base=WatchFaceLayout {style:9,pos:3,font:5,size:1,..Default::default()};
        let mut rows=vec![base.clone();11];
        let before=read_gallery(&w,true,&rows,&base);
        for i in 0..5{
            let name=&w.gallery_videos[i].mp4;
            let (_auto,req)=queued(&w,true,Some(name))?;
            rows[i].font=8;
            let after=read_gallery(&w,true,&rows,&base);
            let (reply,calls)=simulate(&req,&w,&before,&after);
            assert!(reply.verified(),"{i}: {reply:?}");
            assert_eq!(calls.iter().map(|(cid,_)|*cid).collect::<Vec<_>>(),[15,2,16,15,2]);
            assert_eq!(calls[2].1.get(0x83),after.get(0x83));
            assert_eq!(req.readback(reply).map(|(n,_)|n),Some(name.clone()));
            rows[i].font=5;
        }
        let (_auto,req)=queued(&w,true,Some("motion1.mp4"))?;
        let (reply,_)=simulate(&req,&w,&before,&before);
        assert!(!reply.verified(),"old gallery is not a successful sync");
        assert!(queued(&w,true,Some("A100_Rom6.mp4")).is_err());
        w.info.model="RIV-B10B".into();
        w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
        assert!(queued(&w,true,Some("motion1.mp4")).is_err());
        Ok(())
    }
    #[test]
    fn ordinary_refresh_selects_the_requested_row_and_rejects_bad_snapshots() {
        let w = watch(false);
        let first = WatchFaceLayout::default();
        let night = layout();
        let t = read_gallery(&w, false, &[first.clone(), night.clone()], &night);
        assert!(layout_from_read(&w, false, None, &t).is_none());
        assert!(layout_from_read(&w, false, Some("absent.png"), &t).is_none());
        assert_eq!(
            layout_from_read(&w, false, Some("night.png"), &t),
            Some(("night.png".into(), night))
        );
        assert!(layout_from_read(&w, false, Some("night.png"), &t.clone().u32(0x7F, 123)).is_none());
        assert!(layout_from_read(&w, false, Some("night.png"), &t.clone().empty(0x7F)).is_none());
        assert!(layout_from_read(&w, false, Some("night.png"), &t.clone().u8(1, 1)).is_none());
        let v = watch(true);
        let vread = read_gallery(&v, true, &vec![first.clone(); 3], &first);
        assert!(layout_from_read(&v, true, Some("A100_Default.mp4"), &vread).is_none());
        assert!(layout_from_read(&v, true, Some("other.mp4"), &vread).is_none());
        assert_eq!(
            layout_from_read(&v, true, None, &vread),
            Some(("motion.mp4".into(), first))
        );
    }

    #[test]
    fn wrist_is_manual_but_all_four_corners_are_merged_from_live_values() -> Test {
        let mut w = watch(false);
        w.gallery_photos.truncate(1);
        let mut a = LayoutAuto::default();
        assert!(a.enabled());
        a.bind(Some(&w), false);
        let now = Instant::now();
        let first = WatchFaceLayout::default();
        let manual = WatchFaceLayout {
            wrist_switch: true,
            ..first.clone()
        };
        a.edit(&first, &manual, now);
        assert!(a.next_due().is_none());
        let wanted = WatchFaceLayout {
            widgets: [
                GalleryWidget::Date,
                GalleryWidget::Calories,
                GalleryWidget::SpO2,
                GalleryWidget::None,
            ],
            ..manual.clone()
        };
        a.edit(&first, &wanted, now);
        let req = a.poll(now + QUIET).ok_or("corners not queued")?;
        let original = WatchFaceLayout {
            wrist_switch: false,
            ..layout()
        };
        let expected = WatchFaceLayout {
            widgets: wanted.widgets,
            ..original.clone()
        };
        let initial = read_gallery(&w, false, std::slice::from_ref(&original), &original);
        let after = read_gallery(&w, false, std::slice::from_ref(&expected), &expected);
        let (reply, calls) = simulate(&req, &w, &initial, &after);
        assert!(reply.verified());
        let sent = &calls.get(2).ok_or("missing write")?.1;
        assert_eq!(sent.get_u64(0x0F), Some(0));
        assert_eq!(
            proto::parse_corner_widgets(sent, 0x91, 0x92, 0x13, 0x14),
            expected.corner_pairs()
        );
        assert_eq!(req.readback(reply), Some(("day.png".into(), expected)));
        Ok(())
    }
    #[test]
    fn no_change_and_stale_jobs_do_not_emit_any_write() -> Test {
        let w = watch(true);
        let l = WatchFaceLayout { font: 8, ..layout() };
        let t = read_gallery(&w, true, &vec![l.clone(); 3], &l);
        let (mut a, req) = queued(&w, true, None)?;
        let (reply, calls) = simulate(&req, &w, &t, &t);
        assert_eq!(reply.status(), SAME);
        assert_eq!(calls.len(), 2);
        a.complete(reply);
        a.edit(&req.edit.before, &req.edit.after, Instant::now());
        assert!(a.next_due().is_none());
        let (_a, mut stale) = queued(&w, true, None)?;
        stale.created = Instant::now().checked_sub(QUEUE_LIMIT + QUIET).ok_or("clock")?;
        let (reply, calls) = simulate(&stale, &w, &t, &t);
        assert!(!reply.verified() && calls.is_empty());
        Ok(())
    }

    #[test]
    fn opening_selection_reconnect_and_background_changes_do_not_arm() {
        let w = watch(false);
        let mut a = LayoutAuto::default();
        let now = Instant::now();
        let d = layout();
        let e = WatchFaceLayout { font: 1, ..d.clone() };
        a.bind(None, false);
        a.edit(&d, &e, now);
        a.bind(Some(&w), false);
        a.edit(&d, &e, now); // ambiguous, not a first-row fallback
        a.bind_target(Some(&w), false, Some("night.png"));
        a.edit(&d, &d, now); // only local backdrop changed
        assert!(a.poll(now + QUIET).is_none());
        a.edit(&d, &e, now);
        a.bind(None, false);
        a.bind_target(Some(&w), false, Some("night.png"));
        assert!(a.next_due().is_none());
        a.edit(&d, &e, now);
        a.bind_target(Some(&w), false, Some("day.png"));
        assert!(a.poll(now + QUIET).is_none());
        a.bind_target(Some(&w), true, Some("motion.mp4"));
        a.edit(&d, &e, now);
        assert!(a.next_due().is_none());
    }
    #[test]
    fn debounce_undo_duplicate_one_in_flight_and_latest_only() -> Test {
        let mut w = watch(false);
        w.gallery_photos.truncate(1);
        let mut a = LayoutAuto::default();
        let now = Instant::now();
        let old = WatchFaceLayout::default();
        let mut new = old.clone();
        a.bind(Some(&w), false);
        new.font = 2;
        a.edit(&old, &new, now);
        a.edit(&new, &old, now);
        assert!(a.next_due().is_none());
        a.edit(&old, &new, now);
        let later = now + Duration::from_millis(100);
        let last = WatchFaceLayout {
            font: 8,
            ..new.clone()
        };
        a.edit(&new, &last, later);
        a.edit(&new, &last, later + Duration::from_millis(50));
        assert_eq!(a.next_due(), Some(later + QUIET));
        assert!(
            a.poll(
                (later + QUIET)
                    .checked_sub(Duration::from_millis(1))
                    .ok_or("clock")?
            )
            .is_none()
        );
        let job = a.poll(later + QUIET).ok_or("missing request")?;
        assert_eq!(job.edit.before, old);
        assert_eq!(job.edit.after, last);
        a.edit(&last, &old, later + QUIET);
        assert!(a.poll(later + QUIET + QUIET).is_none());
        a.complete(AutoReply {
            id: job.id + 1,
            message: VERIFIED,
        });
        assert!(a.poll(later + QUIET + QUIET).is_none());
        w.layout_reply = Some(AutoReply {
            id: job.id,
            message: VERIFIED,
        });
        a.bind(Some(&w), false);
        let second = a.poll(later + QUIET + QUIET).ok_or("undo lost")?;
        assert_eq!(second.edit.after, old);
        a.failed(&second);
        assert!(a.next_due().is_none());
        assert!(!second.validate(&w));
        Ok(())
    }
    #[test]
    fn queued_copies_revoked_by_cancel_disable_reconnect_upload_and_drop() -> Test {
        let w = watch(true);
        for case in 0..6 {
            let (mut a, req) = queued(&w, true, None)?;
            let mut changed = w.clone();
            match case {
                0 => a.cancel(),
                1 => a.set_enabled(false),
                2 => {
                    changed.layout_session += 1;
                    a.bind(Some(&changed), true);
                }
                3 => {
                    changed.transfer = TransferState::Running {
                        label: "fixture".into(),
                        pct: 0,
                    };
                    a.bind(Some(&changed), true);
                }
                4 => drop(a),
                _ => a.bind(None, true),
            }
            assert!(!req.validate(&w));
            let mut calls = 0;
            let reply = req.run(|_, _, _| {
                calls += 1;
                Err("canceled".into())
            });
            assert_eq!(calls, 0);
            assert!(!reply.verified());
        }
        Ok(())
    }
    #[test]
    fn selected_second_photo_keeps_first_metadata_wrist_and_top_level() -> Test {
        let w = watch(false);
        let first = WatchFaceLayout::default();
        let mut second = layout();
        let summary = WatchFaceLayout {
            wrist_switch: true,
            ..first.clone()
        };
        let initial = read_gallery(&w, false, &[first.clone(), second.clone()], &summary);
        let (_a, req) = queued(&w, false, Some("night.png"))?;
        second.font = 8;
        let after = read_gallery(&w, false, &[first.clone(), second], &summary);
        let (reply, calls) = simulate(&req, &w, &initial, &after);
        assert_eq!(reply.status(), VERIFIED);
        let (target, observed) = req.readback(reply).ok_or("missing readback")?;
        assert_eq!(target, "night.png");
        assert_eq!(observed.font, 8);
        assert!(observed.wrist_switch);
        assert_eq!(observed.style, 4);
        assert!(
            req.readback(AutoReply {
                id: reply.id + 1,
                message: VERIFIED
            })
            .is_none()
        );
        assert_eq!(calls.iter().map(|(c, _)| *c).collect::<Vec<_>>(), [8, 2, 9, 8, 2]);
        let body = &calls.get(2).ok_or("missing write")?.1;
        assert_eq!(body.get_u64(1), Some(2));
        assert_eq!(body.get_u64(6), Some(1));
        assert_eq!(body.get_u64(7), Some(2));
        assert_eq!(body.get_u64(0x0F), Some(1));
        let entries = nested(body.get(0x82).ok_or("list")?).ok_or("list parse")?;
        let original = proto::build_gallery_save(&w.gallery_photos, &first);
        let expected = nested(original.get(0x82).ok_or("expected")?).ok_or("expected parse")?;
        assert_eq!(entries.items.first(), expected.items.first());
        let row = nested(&entries.items.get(1).ok_or("row")?.1).ok_or("row parse")?;
        assert_eq!(row.get_u64(4), Some(1));
        assert_eq!(row.get_str(5), "night.png");
        assert_eq!(row.get_u64(0x16), Some(8));
        assert_eq!(row.get_u64(0x0C), Some(4));
        assert_eq!(row.get_str(0x0D), "#FF123456");
        let (again, replayed) = simulate(&req, &w, &initial, &after);
        assert!(!again.verified() && replayed.is_empty());
        Ok(())
    }
    #[test]
    fn video_preserves_hidden_presets_preview_and_each_inactive_row_byte_for_byte() -> Test {
        let w = watch(true);
        let first = WatchFaceLayout::default();
        let mid = layout();
        let last = WatchFaceLayout {
            font: 5,
            pos: 2,
            ..first.clone()
        };
        let initial = read_gallery(&w, true, &[first.clone(), mid.clone(), last.clone()], &mid);
        let (_a, req) = queued(&w, true, None)?;
        let changed = WatchFaceLayout {
            font: 8,
            ..mid.clone()
        };
        let after = read_gallery(&w, true, &[first, changed, last], &mid);
        let (reply, calls) = simulate(&req, &w, &initial, &after);
        assert!(reply.verified());
        assert_eq!(
            calls.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            [15, 2, 16, 15, 2]
        );
        let sent = &calls.get(2).ok_or("no write")?.1;
        assert_eq!(sent.get(0x83), after.get(0x83));
        assert_eq!(
            req.readback_rows(reply),
            Some(vec![req.readback(reply).ok_or("no motion row")?])
        );
        assert_eq!(sent.get_u64(0x0F), Some(1));
        assert_eq!(sent.get_u64(1), Some(3));
        assert_eq!(sent.get(0x95), initial.get(0x95));
        Ok(())
    }
    #[test]
    fn incomplete_unknown_or_reordered_snapshot_never_writes() -> Test {
        let w = watch(true);
        let l = layout();
        let rows = vec![l.clone(); 3];
        let full = read_gallery(&w, true, &rows, &l);
        let mut short = full.clone();
        short.items.retain(|(tag, _)| *tag != 0x95);
        let mut bad = vec![
            short,
            full.clone().u8(0x66, 2),
            full.clone().u8(1, 11),
            read_gallery(&w, true, &[], &l),
            full.clone().u32(0x7F, 100_001),
        ];
        for n in 0..7 {
            let mut sample = full.clone();
            let mut list = nested(full.get(0x83).ok_or("list")?).ok_or("list parse")?;
            let row = &mut list.items.get_mut(2).ok_or("row")?.1;
            let mut entry = nested(row).ok_or("entry")?;
            match n {
                0 => entry.items.retain(|(k, _)| *k != 0x11),
                1 => entry = entry.u8(0x0A, 8),
                2 => replace(&mut entry, 8, b"changed.png".to_vec()).ok_or("png")?,
                3 => replace(&mut entry, 9, vec![2]).ok_or("hidden")?,
                4 => replace(&mut entry, 0x10, vec![0]).ok_or("style")?,
                5 => replace(&mut entry, 6, b"motion.mp4".to_vec()).ok_or("rename")?,
                _ => replace(&mut entry, 0x13, b"#FFZZZ000".to_vec()).ok_or("color")?,
            }
            *row = entry.serialize();
            if n == 5 {
                list.items.reverse();
            }
            replace(&mut sample, 0x83, list.serialize()).ok_or("container")?;
            bad.push(sample);
        }
        for initial in bad {
            let (_a, req) = queued(&w, true, None)?;
            let (reply, calls) = simulate(&req, &w, &initial, &full);
            assert!(!reply.verified() && calls.iter().all(|(cid, _)| *cid == 15));
        }
        Ok(())
    }
    #[test]
    fn all_clock_attributes_use_selected_row_and_fresh_inactive_readback_is_required() -> Test {
        let w = watch(false);
        let mut a = LayoutAuto::default();
        a.bind_target(Some(&w), false, Some("night.png"));
        let now = Instant::now();
        let base = WatchFaceLayout::default();
        let wanted = WatchFaceLayout {
            wrist_switch: false,
            ..layout()
        };
        let other = WatchFaceLayout {
            font: 5,
            color: "#FF113355".into(),
            ..base.clone()
        };
        let initial = read_gallery(&w, false, &[other.clone(), base.clone()], &other);
        let actual = read_gallery(&w, false, &[other.clone(), wanted.clone()], &other);
        a.edit(&base, &wanted, now);
        let req = a.poll(now + QUIET).ok_or("missing cosmetic request")?;
        let (reply, calls) = simulate(&req, &w, &initial, &actual);
        assert!(reply.verified());
        let list = nested(calls.get(2).ok_or("write")?.1.get(0x82).ok_or("slots")?).ok_or("list")?;
        let row = nested(&list.items.get(1).ok_or("missing second row")?.1).ok_or("clock")?;
        for (tag, value) in [
            (0x0C, wanted.style),
            (0x15, wanted.style),
            (0x0A, wanted.pos),
            (0x17, wanted.pos),
            (0x16, wanted.font),
            (0x29, wanted.size),
        ] {
            assert_eq!(row.get_u64(tag), Some(u64::from(value)));
        }
        assert_eq!(row.get_str(0x0D), wanted.color);
        assert_eq!(req.readback(reply), Some(("night.png".into(), wanted.clone())));
        assert_eq!(
            req.readback_rows(reply),
            Some(vec![
                ("day.png".into(), other.clone()),
                ("night.png".into(), wanted.clone())
            ])
        );
        let mut b = LayoutAuto::default();
        b.bind_target(Some(&w), false, Some("night.png"));
        b.edit(&base, &wanted, now);
        let req = b.poll(now + QUIET).ok_or("missing cosmetic request")?;
        // The target matches, but the unrelated slot changed after sending.
        let drifted = read_gallery(&w, false, &[base, wanted], &other);
        let (reply, calls) = simulate(&req, &w, &initial, &drifted);
        assert_eq!(reply.status(), UNVERIFIED);
        assert_eq!(calls.iter().filter(|(cid, _)| *cid == 9).count(), 1);
        assert!(req.readback(reply).is_none());
        Ok(())
    }

    #[test]
    fn cancellation_after_dispatch_is_unverified_and_does_not_retry() -> Test {
        let w = watch(true);
        let l = layout();
        let old = read_gallery(&w, true, &vec![l.clone(); 3], &l);
        let (mut a, req) = queued(&w, true, None)?;
        let mut calls = vec![];
        let reply = req.run(|cid, _, _| {
            calls.push(cid);
            match cid {
                15 => Ok(packet(cid, &old)),
                2 => Ok(packet(cid, &faces(&w))),
                16 => {
                    a.cancel();
                    Ok(packet(cid, &Tlv::new().u32(0x7F, 100_000)))
                }
                _ => Err("unexpected".into()),
            }
        });
        assert_eq!(calls, [15, 2, 16]);
        assert!(!reply.verified());
        assert_eq!(a.status(), UNVERIFIED);
        a.complete(reply);
        assert_eq!(a.status(), UNVERIFIED);
        assert!(a.poll(Instant::now() + TIMEOUT).is_none());
        Ok(())
    }

    #[test]
    fn malformed_single_byte_values_are_not_rewritten() -> Test {
        let w = watch(true);
        let l = layout();
        let mut old = read_gallery(&w, true, &vec![l.clone(); 3], &l);
        replace(&mut old, 0x0D, vec![0, 1]).ok_or("switch")?;
        let (_a, req) = queued(&w, true, None)?;
        let (reply, calls) = simulate(&req, &w, &old, &old);
        assert!(!reply.verified());
        assert!(calls.iter().all(|(cid, _)| *cid == 15));
        Ok(())
    }

    #[test]
    fn face_swap_or_cancellation_between_reads_prevents_write() -> Test {
        let w = watch(true);
        let l = layout();
        let full = read_gallery(&w, true, &vec![l.clone(); 3], &l);
        for cancel in [true, false] {
            let (mut a, req) = queued(&w, true, None)?;
            let mut writes = 0;
            let reply = req.run(|cid, _, _| {
                if cid == 15 {
                    return Ok(packet(cid, &full));
                }
                if cid == 2 {
                    let mut alt = w.clone();
                    if cancel {
                        a.cancel();
                    } else if let Some(face) = alt.faces.first_mut() {
                        face.version = "4".into();
                    }
                    return Ok(packet(cid, &faces(&alt)));
                }
                writes += 1;
                Err("unexpected".into())
            });
            assert!(!reply.verified() && writes == 0);
        }
        Ok(())
    }
    #[test]
    fn ack_is_not_readback_mismatch_failure_and_late_reply_never_retry() -> Test {
        let w = watch(true);
        let l = layout();
        let old = read_gallery(&w, true, &vec![l.clone(); 3], &l);
        for case in 0..5 {
            let (mut a, req) = queued(&w, true, None)?;
            let mut writes = 0;
            let reply = req.run(|cid, _, _| match cid {
                15 => Ok(packet(cid, &old)),
                2 => Ok(packet(cid, &faces(&w))),
                16 => {
                    writes += 1;
                    match case {
                        0 => Ok(packet(16, &Tlv::new().u32(0x7F, 100_000))),
                        1 => Err("timeout".into()),
                        2 => Ok(packet(16, &Tlv::new().u32(0x7F, 100_001))),
                        3 => Ok(packet(9, &Tlv::new().u32(0x7F, 100_000))),
                        _ => Ok(packet(16, &Tlv::new().u32(0x7F, 100_000).u8(0x7F, 0))),
                    }
                }
                _ => Err("unexpected".into()),
            });
            assert_eq!(writes, 1);
            assert!(req.readback(reply).is_none());
            assert!(req.readback_rows(reply).is_none());
            assert!(!reply.verified());
            a.complete(reply);
            a.complete(AutoReply {
                id: req.id,
                message: VERIFIED,
            });
            assert_ne!(a.status(), VERIFIED);
            assert!(a.poll(Instant::now() + TIMEOUT).is_none());
        }
        Ok(())
    }
}
