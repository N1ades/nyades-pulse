//! Foreground-only Auto Elbow. Pose is a locally drawn model, never a tracker.
//! The rendering fixture has the same mailbox and lease but cannot attach VR or D3.
use super::*;
use crate::{
    diagnostics::{Operation as Op, Outcome as Out, Subsystem, record},
    elbow::{
        self, Ingest, Preview,
        temporal::{self, Frame, Tracker},
    },
    vr_source::{Client, Fault, Pose},
    watch::arm_api::{ArmPhase, ArmRequest, MAX_AGE},
};
use Font::{Regular as R, Semibold as B};

pub(super) const OPEN: Rect = Rect::new(486., 606., 192., 38.);
const LEFT: Rect = Rect::new(494., 132., 94., 42.);
const RIGHT: Rect = Rect::new(602., 132., 94., 42.);
const START: Rect = Rect::new(722., 132., 200., 42.);
const BACK: Rect = Rect::new(39., 594., 154., 40.);
#[cfg(feature = "vr-dashboard")]
const DASH: Rect = Rect::new(437., 181., 179., 24.);
const MODES: [Rect; 3] = [
    Rect::new(42., 181., 123., 24.),
    Rect::new(171., 181., 123., 24.),
    Rect::new(300., 181., 123., 24.),
];
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Variant {
    Baseline,
    Torso,
    #[default]
    Hybrid,
}
impl Variant {
    const ALL: [Self; 3] = [Self::Baseline, Self::Torso, Self::Hybrid];
    fn label(self) -> &'static str {
        match self {
            Self::Baseline => "Baseline",
            Self::Torso => "Torso",
            Self::Hybrid => "Hybrid",
        }
    }
    fn select(self, f: Frame) -> Option<Preview> {
        match self {
            Self::Baseline => f.baseline,
            Self::Torso => f.torso,
            Self::Hybrid => f.hybrid,
        }
    }
}

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Optical(Fault),
    Pending,
    Waiting,
    Ik,
    Range,
    Gap,
    Outside,
    Closing,
    Done,
    Paused,
    Unverified,
}
#[derive(Default)]
pub(crate) struct Auto {
    pub(crate) open: bool,
    left: Option<bool>,
    press: Option<(u8, u64)>,
    stage: Stage,
    message: Option<&'static str>,
    owner: u64,
    link: u64,
    optical: u64,
    arm_optical: bool,
    pending: bool,
    client: Option<Client>,
    #[cfg(test)]
    pub(crate) sim: Option<crate::vr_source::SimFeed>,
    reader: Option<ArmRequest>,
    received: Option<Instant>,
    gaps: u64,
    model: Tracker,
    variant: Variant,
    views: Option<Frame>,
    pub(crate) frame: Option<Preview>,
    #[cfg(test)]
    pub(crate) sim_waist: Option<temporal::Waist>,
}

fn event(op: Op, out: Out) {
    record(Subsystem::AutoElbow, op, out);
}
fn read_time(t: Instant) -> Instant {
    #[cfg(not(test))]
    {
        std::cmp::max(t, Instant::now())
    }
    #[cfg(test)]
    {
        t
    }
}

impl Auto {
    pub(crate) fn dirty(&self) -> bool {
        self.reader.is_some() || self.client.is_some() || self.pending || self.arm_optical
    }
    pub(super) fn blocks(&self) -> bool {
        self.dirty() || self.stage == Stage::Unverified
    }
    fn update(&mut self, stage: Stage) {
        use Stage::*;
        if self.stage == stage {
            return;
        }
        self.stage = stage;
        let (op, out) = match stage {
            Idle => return,
            Optical(Fault::Starting) => (Op::SteamVR, Out::Pending),
            Optical(Fault::Missing) => (Op::SteamVR, Out::Unavailable),
            Optical(Fault::Head) => (Op::HeadPose, Out::Unavailable),
            Optical(Fault::Hand) => (Op::ControllerPose, Out::Unavailable),
            Optical(_) => (Op::SteamVR, Out::Failed),
            Pending => (Op::SteamVR, Out::Ok),
            Waiting => (Op::WatchStream, Out::Pending),
            Ik => (Op::IkPreview, Out::Ok),
            Range => (Op::ElbowRange, Out::Ok),
            Outside => (Op::IkPreview, Out::Unavailable),
            Gap => (Op::WatchStream, Out::Invalid),
            Closing => (Op::Stop, Out::Started),
            Done => (Op::Stop, Out::Acknowledged),
            Paused => (Op::Preview, Out::Cancelled),
            Unverified => (Op::Stop, Out::Unverified),
        };
        event(op, out);
    }
    pub(crate) fn status(&self) -> &'static str {
        match self.stage {
            Stage::Idle => "Local preview",
            Stage::Optical(Fault::Missing) => "Waiting for SteamVR",
            Stage::Optical(Fault::Head) => "Waiting for the headset",
            Stage::Optical(Fault::Hand) => "Waiting for the controller",
            Stage::Optical(_) => "Reading SteamVR",
            Stage::Pending | Stage::Waiting => "Waiting for D3",
            Stage::Ik => "Estimated elbow",
            Stage::Range => "Possible range with D3",
            Stage::Outside => "Outside the arm model",
            Stage::Gap => "Waiting for fresh pairs",
            Stage::Closing => "Stopping both sensors",
            Stage::Paused => "Preview paused",
            Stage::Done => "Both sensors stopped",
            Stage::Unverified => "Stop not verified",
        }
    }

    fn target(&self, snap: &AppSnapshot) -> Result<(u64, u64), &'static str> {
        if self.blocks() {
            return Err("Check sensor status first.");
        }
        // Baseline/Torso can be deliberately started as optical-only.
        // Selection changes what we draw, never the active radio lease.
        if self.variant != Variant::Hybrid {
            return Ok((0, 0));
        }
        let w = snap.watch.link.contact_target()?;
        if w.layout_session == 0 || w.motion_link == 0 || !w.motion.can_start() {
            return Err("Both motion sensors must be available on this D3.");
        }
        Ok((w.layout_session, w.motion_link))
    }
    fn begin(&mut self, owner: u64, link: u64) {
        if self.left.is_none() || self.blocks() || !self.open {
            return;
        }
        self.owner = owner;
        self.link = link;
        self.optical = 0;
        self.gaps = 0;
        self.received = None;
        self.message = None;
        self.model.reset();
        self.views = None;
        self.frame = None;
        // The click does not attach anything. Win32 checks the current HWND
        // again *after* drawing before granting this one-shot request.
        self.arm_optical = true;
        self.update(Stage::Optical(Fault::Starting));
    }
    fn attach_optical(&mut self) {
        if !self.open || !std::mem::take(&mut self.arm_optical) {
            return;
        }
        let Some(left) = self.left else { return };
        event(Op::Start, Out::Started);
        #[cfg(not(test))]
        {
            self.client = Some(Client::start(left));
        }
        #[cfg(test)]
        {
            let _ = left;
            let (c, f) = Client::simulated();
            self.client = Some(c);
            self.sim = Some(f);
        }
    }
    fn withdraw(&mut self) {
        #[cfg(feature = "vr-dashboard")]
        crate::vr_dashboard::offer(None);
        self.arm_optical = false;
        self.pending = false;
        self.frame = None;
        self.views = None;
        self.model.reset();
        #[cfg(test)]
        {
            self.sim_waist = None;
        }
        self.received = None;
        if let Some(mut c) = self.client.take() {
            c.stop();
        }
        self.press = None;
    }
    fn stop(&mut self, why: &'static str) {
        self.press = None;
        if !self.dirty() || self.stage == Stage::Closing {
            return;
        }
        self.withdraw();
        self.message = Some(why);
        if let Some(r) = &self.reader {
            r.stop();
            self.update(Stage::Closing);
        } else {
            self.update(Stage::Paused);
        }
    }
    pub(super) fn cancel(&mut self) {
        self.stop("Preview left the foreground. Start again to resume.");
    }
    fn finish(&mut self, stage: Stage) {
        self.withdraw();
        self.reader = None;
        self.update(stage);
    }
    fn terminal(&mut self, now: Instant) -> bool {
        let Some(r) = &self.reader else { return false };
        let v = r.view(now);
        match v.phase {
            ArmPhase::Stopped
                if v.session == self.owner
                    && v.stop_ack == [true; 2]
                    && (v.clean_stop || v.stop_detail.closed) =>
            {
                // clean_stop also tracks whether the *stream* was healthy.
                // A faulty stream can still have two verified replies + tail.
                if !v.clean_stop {
                    self.message =
                        Some("The sensor stream ended early. The preview has been cleared.");
                }
                self.finish(Stage::Done);
            }
            ArmPhase::Stopped
                if v.session == self.owner
                    && v.stop_detail.closed
                    && v.stop_detail
                        .sensors
                        .iter()
                        .zip(v.stop_ack)
                        .all(|(lane, ack)| !lane.required || ack) =>
            {
                self.message = Some("The incomplete sensor start was cancelled.");
                self.finish(Stage::Paused);
            }
            ArmPhase::Unavailable
                if v.start_ack == [false; 2]
                    && !v.stop_detail.sensors.iter().any(|s| s.required) =>
            {
                self.message = Some("The watch could not start both sensors.");
                self.finish(Stage::Paused);
            }
            ArmPhase::Unverified | ArmPhase::Unavailable | ArmPhase::Stopped => {
                self.message =
                    Some("Check the watch and reconnect before starting another stream.");
                self.finish(Stage::Unverified);
            }
            ArmPhase::Stopping | ArmPhase::Tail => {
                if self.stage != Stage::Closing {
                    self.stop("The watch is closing its sensor stream.");
                }
            }
            _ => return false,
        }
        true
    }
    pub(super) fn sync(&mut self, snap: &AppSnapshot) {
        let w = snap.watch.link.connected();
        if self.dirty()
            && self.owner != 0
            && !w.is_some_and(|w| w.layout_session == self.owner && w.motion_link == self.link)
        {
            let streaming = self.reader.is_some();
            self.stop("The D3 connection changed. Start again to resume.");
            if (streaming && !self.terminal(Instant::now())) || self.stage == Stage::Closing {
                self.finish(Stage::Unverified);
            }
        }
        if self.stage == Stage::Closing {
            self.terminal(Instant::now());
        }
        if self.stage == Stage::Unverified
            && w.is_some_and(|w| {
                w.layout_session != 0
                    && w.layout_session != self.owner
                    && w.motion_link > self.link
                    && w.contact_device == crate::watch::contact_gate::ContactDevice::CurrentD3
            })
        {
            self.message = Some("New watch connection. The old stream was not verified.");
            self.finish(Stage::Paused);
        }
    }
    fn optical(&self, now: Instant) -> Result<Pose, Fault> {
        let c = self.client.as_ref().ok_or(Fault::Off)?;
        let p = c.latest(read_time(now))?;
        if !elbow::usable(read_time(now), p) {
            return Err(Fault::Stale);
        }
        if self.optical != 0 && self.optical != p.epoch {
            return Err(Fault::Changed);
        }
        Ok(p)
    }
    fn input_lost(&mut self, f: Fault) {
        let op = match f {
            Fault::Head => Op::HeadPose,
            Fault::Hand => Op::ControllerPose,
            _ => Op::SteamVR,
        };
        let how = match f {
            Fault::Stale => Out::Timeout,
            Fault::Changed | Fault::Missing | Fault::Off => Out::Disconnected,
            _ => Out::Unavailable,
        };
        event(op, how);
        self.stop(f.label());
    }
    fn poll(&mut self, now: Instant, snap: &AppSnapshot) -> UiAction {
        if self.client.is_none() || self.stage == Stage::Closing {
            return UiAction::None;
        }
        let pose = match self.optical(now) {
            Ok(p) => p,
            Err(f @ (Fault::Missing | Fault::Starting | Fault::Head | Fault::Hand))
                if self.reader.is_none() && !self.pending =>
            {
                self.update(Stage::Optical(f));
                return UiAction::None;
            }
            Err(f) => {
                self.input_lost(f);
                return UiAction::None;
            }
        };
        if self.owner == 0 {
            self.optical = pose.epoch;
            self.render_pose(read_time(now), pose);
            return UiAction::None;
        }
        if self.reader.is_none() {
            if self.pending {
                return UiAction::None;
            }
            if !snap.watch.link.contact_target().is_ok_and(|w| {
                w.layout_session == self.owner && w.motion_link == self.link && w.motion.can_start()
            }) {
                self.stop("D3 is no longer available. Start again when connected.");
                return UiAction::None;
            }
            self.pending = true;
            self.optical = pose.epoch;
            self.update(Stage::Pending);
            return UiAction::PreviewArm(self.owner);
        }
        self.stream(read_time(now), pose);
        UiAction::None
    }
    fn stream(&mut self, now: Instant, pose: Pose) {
        self.frame = None;
        self.views = None;
        if self.terminal(now) {
            return;
        }
        let Some(r) = &self.reader else {
            return;
        };
        r.mark_foreground(now);
        // Never render the previous evidence with a pre-drain snapshot if
        // the worker closed this stream during the read.
        let rows = r.drain(now);
        let v = r.view(read_time(now));
        if v.session != self.owner || v.stream == 0 {
            self.stop("The D3 stream changed. Start again to resume.");
            return;
        }
        if v.phase != ArmPhase::Streaming {
            if self.received.is_some() {
                self.stop("The D3 stream stopped.");
            } else {
                self.update(Stage::Waiting);
            }
            return;
        }
        if v.start_ack != [true; 2] {
            self.stop("The watch did not confirm both sensors.");
            return;
        }
        if let Some(p) = rows.last() {
            self.received = Some(p.received);
        }
        if self
            .received
            .is_some_and(|at| now.saturating_duration_since(at) > MAX_AGE)
        {
            event(Op::WatchStream, Out::Timeout);
            self.stop("D3 readings went stale. Start again to resume.");
            return;
        }
        if !v.fresh || self.received.is_none() {
            self.update(Stage::Gap);
            return;
        }
        let status = if v.gaps != self.gaps {
            self.gaps = v.gaps;
            self.model.mark_gap();
            Ingest::Reset
        } else {
            self.model.ingest(
                now,
                pose,
                self.left == Some(true),
                (v.session, v.stream),
                &rows,
            )
        };
        match status {
            Ingest::Invalid => {
                self.stop("Sensor or tracking origin changed. Start again.");
                return;
            }
            Ingest::Reset => {
                self.update(Stage::Gap);
                return;
            }
            Ingest::Good => {}
        }
        if rows.is_empty() && self.stage == Stage::Gap {
            return;
        }
        self.render_pose(now, pose);
    }
    fn render_pose(&mut self, now: Instant, pose: Pose) {
        // A GenericTracker or a guessed SteamVR role is not waist input.
        // Until an independently verified waist role supplies a stamped
        // sample, the ordinary app explicitly leaves this cue absent.
        #[cfg(not(test))]
        let waist = None;
        #[cfg(test)]
        let waist = self.sim_waist;
        let f = self
            .model
            .advance(now, pose, self.left == Some(true), waist);
        self.frame = self.variant.select(f);
        self.views = Some(f);
        self.update(match f.hybrid {
            Some(v) if v.hypotheses.is_some() => Stage::Range,
            Some(_) => Stage::Ik,
            None => Stage::Outside,
        });
    }
    /// Read-only staged consumer. No persistence or data transport here.
    #[allow(dead_code)]
    pub(crate) fn diagnostic(&self) -> Option<temporal::Diagnostic> {
        self.views.map(|f| f.diagnostic)
    }
}
impl UiState {
    /// One dispatch gate for the platform loop and the isolated renderer.
    /// Return false if a stale foreground frame must not be presented.
    pub(crate) fn authorize_auto(&mut self, focused: bool) -> bool {
        let a = &mut self.motion.auto;
        if !a.open || !a.dirty() {
            return true;
        }
        if self.page != Page::Motion || !focused {
            let stale = a.frame.is_some();
            a.cancel();
            return !stale;
        }
        a.attach_optical();
        true
    }
    pub(crate) fn connect_auto(
        &mut self,
        session: u64,
        now: Instant,
        start: impl FnOnce(u64) -> Result<ArmRequest, &'static str>,
    ) {
        let a = &mut self.motion.auto;
        if self.page != Page::Motion
            || !a.open
            || !a.pending
            || a.owner == 0
            || a.owner != session
            || a.reader.is_some()
        {
            return;
        }
        if let Err(f) = a.optical(now) {
            a.input_lost(f);
            return;
        }
        a.pending = false;
        match start(session) {
            Ok(r) => {
                a.reader = Some(r);
                a.update(Stage::Waiting);
            }
            Err(_) => {
                a.stop("The watch is busy. Start again when connected.");
            }
        }
    }
}

impl Auto {
    fn hit(&mut self, r: Rect, i: InputState, key: bool, id: u8, stamp: u64) -> bool {
        if !r.contains(i.mx, i.my) {
            return false;
        }
        if i.pressed {
            self.press = Some((id, stamp));
        }
        i.clicked && (key || self.press == Some((id, stamp)))
    }
    pub(super) fn entry(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        i: InputState,
        key: bool,
        busy: bool,
    ) {
        if busy || self.dirty() {
            self.press = None;
            liquid::muted_button(cv, p, OPEN, "Auto Elbow");
            return;
        }
        let hit = self.hit(OPEN, i, key, 0, 0);
        if !i.down || i.clicked {
            self.press = None;
        }
        if draw_btn(cv, p, OPEN, "Auto Elbow", true, false, i) && hit {
            self.open = true;
        }
    }
    fn draw(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        i: InputState,
        snap: &AppSnapshot,
        keys: [bool; 7],
        #[cfg(feature = "vr-dashboard")] dash_key: bool,
    ) -> UiAction {
        cv.text(B, 24., 42., 123., p.fg, "Auto Elbow");
        cv.text(
            R,
            14.,
            43.,
            160.,
            p.muted,
            "Local preview only. No virtual tracker or role changes.",
        );
        let active = self.dirty();
        for (r, side, label, idx) in [
            (LEFT, true, "Left", 0usize),
            (RIGHT, false, "Right", 1usize),
        ] {
            if active {
                if self.left == Some(side) {
                    cv.rounded(r, 15., p.raised, 255);
                    cv.text(B, 15., r.x + 24., r.y + 10., p.fg, label);
                } else {
                    liquid::muted_button(cv, p, r, label);
                }
            } else if draw_btn(cv, p, r, label, self.left == Some(side), false, i)
                && self.hit(r, i, keys[idx], 1 + idx as u8, 0)
            {
                self.left = Some(side);
            } else if i.pressed {
                self.hit(r, i, false, 1 + idx as u8, 0);
            }
        }
        for (i_mode, v) in Variant::ALL.iter().copied().enumerate() {
            let hit = self.hit(MODES[i_mode], i, keys[i_mode + 4], 4 + i_mode as u8, 0);
            if draw_btn(cv, p, MODES[i_mode], v.label(), self.variant == v, false, i) && hit {
                self.variant = v;
                self.frame = self.views.and_then(|f| v.select(f));
            }
        }
        #[cfg(feature = "vr-dashboard")]
        {
            use crate::vr_dashboard::{Status, status};
            let phase = status();
            let on = matches!(phase, Status::Starting | Status::Enabled);
            let hit = self.hit(DASH, i, dash_key, 7, 0);
            let mut action = None;
            if matches!(phase, Status::Unavailable | Status::Closing) {
                liquid::muted_button(cv, p, DASH, "SteamVR dashboard");
            } else if draw_btn(cv, p, DASH, "SteamVR dashboard", on, false, i) && hit {
                action = Some(UiAction::Dashboard(!on));
            }
            cv.text_clip(
                R,
                13.,
                Rect::new(627., 181., 293., 24.),
                p.muted,
                phase.label(),
                false,
            );
            if let Some(a) = action {
                self.press = None;
                self.display(cv, p, snap);
                return a;
            }
        }
        let target = self.target(snap);
        if self.stage == Stage::Closing {
            liquid::muted_button(cv, p, START, "Stopping");
        } else if active {
            if draw_btn(cv, p, START, "Stop preview", false, true, i) {
                self.stop("Start again to reconnect. No motion was saved.");
            }
        } else if let Ok((session, link)) = target
            && self.left.is_some()
        {
            let hit = self.hit(START, i, keys[2], 3, session);
            if draw_btn(cv, p, START, "Start preview", true, false, i) && hit {
                self.begin(session, link);
            }
        } else {
            self.press = self.press.filter(|p| p.0 != 3);
            liquid::muted_button(cv, p, START, "Start preview");
        }
        if draw_btn(cv, p, BACK, "Back", false, false, i) {
            self.stop("Preview closed.");
            self.open = false;
            return UiAction::None;
        }
        if !i.down || i.clicked {
            self.press = None;
        }
        let action = self.poll(i.now, snap);
        #[cfg(feature = "vr-dashboard")]
        crate::vr_dashboard::offer(self.diagnostic());
        self.display(cv, p, snap);
        action
    }
    fn display(&self, cv: &mut Canvas, p: Paint, snap: &AppSnapshot) {
        let module = Rect::new(40., 206., 882., 358.);
        cv.surface(module, p.panel, p.line);
        let tone = match self.stage {
            Stage::Range | Stage::Ik => p.ok,
            Stage::Unverified => p.err,
            Stage::Gap | Stage::Paused | Stage::Closing | Stage::Outside => p.warn,
            _ => p.accent,
        };
        cv.dot(67., 244., 5., tone);
        cv.text(B, 21., 85., 228., p.fg, self.status());
        cv.line(63., 273., 900., 273., 1., p.line);
        if let Some(frame) = self.frame {
            let yellow = theme::legible(theme::blend(0xffaf3f, p.fg, 0.12), &[p.panel]);
            let ink = theme::legible(theme::blend(0x20c6e7, p.fg, 0.14), &[p.panel]);
            let v = frame.right;
            // Two projections at one common scale. Filled markers denote
            // model joints; *both* cyan branches are permitted by the D3.
            for (x, axis, title) in [(207., v, "FRONT"), (492., [v[2], 0., -v[0]], "SIDE")] {
                cv.text(B, 12., x - 122., 290., p.muted, title);
                let center =
                    std::array::from_fn::<_, 3, _>(|j| (frame.shoulder[j] + frame.hand[j]) * 0.5);
                let project = |a: elbow::V| {
                    let d = std::array::from_fn(|j| a[j] - center[j]);
                    (
                        x + elbow::dot(d, axis) as f32 * 300.,
                        423. - d[1] as f32 * 300.,
                    )
                };
                cv.line(x - 120., 423., x + 120., 423., 1., p.line);
                cv.line(x, 316., x, 530., 1., p.line);
                let s = project(frame.shoulder);
                let e = project(frame.estimate);
                let w = project(frame.hand);
                cv.line(s.0, s.1, e.0, e.1, 4., p.fg);
                cv.line(e.0, e.1, w.0, w.1, 4., p.fg);
                if let Some(band) = frame.hypotheses {
                    let ends = band.branches(0.);
                    let mut last = [project(ends.0), project(ends.1)];
                    for j in 1..=64 {
                        let (a, b) = band.branches(f64::from(j) / 64.);
                        for (prev, point) in last.iter_mut().zip([a, b]) {
                            let (x, y) = project(point);
                            cv.line(prev.0, prev.1, x, y, 4., ink);
                            *prev = (x, y);
                        }
                    }
                }
                cv.dot(s.0, s.1, 7., p.fg);
                cv.dot(s.0, s.1, 4., p.panel);
                cv.dot(w.0, w.1, 7., p.fg);
                cv.dot(e.0, e.1, 9., p.panel);
                cv.dot(e.0, e.1, 6., yellow);
            }
            cv.line(635., 290., 635., 540., 1., p.line);
            for (y, color, name, desc) in [
                (304., yellow, "Arm model", "Estimated, not measured"),
                (
                    376.,
                    ink,
                    match self.variant {
                        Variant::Baseline => "Optical input",
                        Variant::Torso => "Waist cue",
                        Variant::Hybrid => "D3 possibilities",
                    },
                    match self.variant {
                        Variant::Baseline => "Headset + controller",
                        Variant::Torso => "Soft shoulder adjustment",
                        Variant::Hybrid if self.owner == 0 => "D3 not started",
                        Variant::Hybrid if frame.hypotheses.is_some() => "Both arcs are possible",
                        Variant::Hybrid => "No narrow range yet",
                    },
                ),
            ] {
                if name == "Arm model" || frame.hypotheses.is_some() {
                    cv.dot(663., y + 11., 5., color);
                }
                cv.text(B, 16., 679., y, p.fg, name);
                cv.text(R, 14., 679., y + 26., p.muted, desc);
            }
            let note = match self.variant {
                Variant::Baseline => "Headset and hand only".into(),
                Variant::Torso => "Waist is a soft cue".into(),
                Variant::Hybrid if self.owner == 0 => "Start Hybrid to use D3".into(),
                Variant::Hybrid => {
                    if let Some(width) = self.views.and_then(|f| f.advisory_width()) {
                        format!("Spread at most   {:.0} cm", (width * 100.).ceil())
                    } else {
                        format!("Distinct views   {}", frame.accepted)
                    }
                }
            };
            cv.text(B, 14., 659., 465., p.fg, &note);
            let line = match self.variant {
                Variant::Baseline | Variant::Torso => "Inferred elbow".into(),
                Variant::Hybrid => frame
                    .tilt
                    .map(|a| format!("Tilt change   {:.0} deg", a))
                    .unwrap_or_else(|| "Tilt not isolated".into()),
            };
            cv.text(R, 14., 659., 493., p.muted, &line);
            cv.text(
                R,
                14.,
                213.,
                601.,
                p.muted,
                if cfg!(feature = "vr-dashboard") {
                    "View only. No tracker poses are sent to SteamVR."
                } else {
                    "Switching views only changes the display. Nothing is sent to SteamVR."
                },
            );
        } else {
            let (title, line1, line2) = match self.stage {
                Stage::Ik | Stage::Range | Stage::Outside if self.variant == Variant::Torso => (
                    "No current waist pose",
                    "Torso needs a separate waist reading. It will not reuse the Baseline estimate.",
                    "Choose Baseline to see the estimate from your headset and controller.",
                ),
                Stage::Idle if self.target(snap).is_err() => (
                    if cfg!(feature = "vr-dashboard") {
                        "Hybrid needs a Watch D3"
                    } else {
                        "Connect your Watch D3"
                    },
                    "Connect the watch from Connection, then return to Auto Elbow.",
                    if cfg!(feature = "vr-dashboard") {
                        "Baseline and the SteamVR dashboard work without the watch."
                    } else {
                        "No wrist calibration or extra tracker is needed."
                    },
                ),
                Stage::Idle if self.left.is_none() => (
                    "Which hand wears the D3?",
                    "Choose Left or Right, then start the preview with the controller in that hand.",
                    "Your Vive trackers stay on your waist and feet.",
                ),
                Stage::Idle => (
                    "Ready for a local preview",
                    "Baseline uses your headset and controller. Hybrid can also use D3.",
                    "No calibration routine. The preview does not start SteamVR.",
                ),
                Stage::Optical(Fault::Missing) => (
                    "No SteamVR session found",
                    "D3 motion is off. Pulse will not launch SteamVR.",
                    "When SteamVR and the selected controller are ready, the preview can connect.",
                ),
                Stage::Optical(Fault::Hand) => (
                    "No tracked controller on this side",
                    "The selected controller must be visible to SteamVR.",
                    "A waist or foot tracker will never substitute for your hand.",
                ),
                Stage::Optical(Fault::Head) => (
                    "Headset not tracked",
                    "Waiting for a valid headset pose in SteamVR.",
                    "Watch motion stays off until both poses are ready.",
                ),
                Stage::Optical(_) => (
                    "Waiting for tracked poses",
                    "Checking the headset and the selected controller.",
                    "The watch sensors stay off until both poses are ready.",
                ),
                Stage::Pending | Stage::Waiting => (
                    "Checking both sensors",
                    "The preview needs accelerometer and gyroscope samples from this D3.",
                    "No previous motion will appear here.",
                ),
                Stage::Outside => (
                    "The estimate is out of reach",
                    "The controller lies outside this simple arm model.",
                    "The preview returns when the pose fits. No old pose is held.",
                ),
                Stage::Gap => (
                    "An input batch was interrupted",
                    "Previous D3 evidence has been cleared. Waiting for fresh paired data.",
                    "You do not need to restart or perform any gesture.",
                ),
                Stage::Closing => (
                    "Preview cleared",
                    self.message.unwrap_or("Closing the watch stream."),
                    "Waiting for both replies and a quiet connection.",
                ),
                Stage::Unverified => (
                    "Check your watch",
                    "Reconnect your D3 before starting a new motion stream.",
                    "Pulse could not verify the previous Stop.",
                ),
                Stage::Done => (
                    "D3 motion is off",
                    self.message.unwrap_or("Both sensors acknowledged Stop."),
                    "The previous estimate has been cleared.",
                ),
                Stage::Paused => (
                    "No live preview",
                    self.message.unwrap_or("Start again to resume."),
                    "Previous data will not be reused.",
                ),
                _ => (
                    "Waiting for a current pose",
                    "No estimate is available yet.",
                    "",
                ),
            };
            for (y, sz, font, color, text) in [
                (339., 23., B, p.fg, title),
                (390., 16., R, p.fg, line1),
                (430., 15., R, p.muted, line2),
            ] {
                cv.text_clip(font, sz, Rect::new(88., y, 786., 41.), color, text, false);
            }
            cv.text(
                R,
                14.,
                214.,
                602.,
                p.muted,
                if cfg!(feature="vr-dashboard") {"Leaving pauses this local preview, not the SteamVR dashboard."} else {"Switching apps or leaving this page stops the preview. No motion data is saved."},
            );
        }
    }
}
impl UiState {
    pub(super) fn page_auto_elbow(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let keys =
            [LEFT, RIGHT, START, BACK, MODES[0], MODES[1], MODES[2]].map(|r| self.focus.focused(r));
        #[cfg(feature = "rust-glass-ui")]
        let split = std::mem::replace(&mut cv.split, false);
        let opacity = std::mem::replace(&mut cv.glass[4], 1.);
        cv.rounded(Rect::new(16., 101., 928., 558.), 24., p.bg, 255);
        #[cfg(feature = "vr-dashboard")]
        let a = self
            .motion
            .auto
            .draw(cv, p, inp, snap, keys, self.focus.focused(DASH));
        #[cfg(not(feature = "vr-dashboard"))]
        let a = self.motion.auto.draw(cv, p, inp, snap, keys);
        cv.glass[4] = opacity;
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.split = split;
        }
        a
    }
}
