//! The graph reads one ordered stream from history. It never appends the
//! in-memory tracker ring: those are the same observations, not extra samples.
use super::*;
use crate::history::{Browser, Metric, Row, UNSOLICITED};
use Font::{Regular as R, Semibold as B};
use history_view::local_time;

const AREA: Rect = Rect::new(34., 207., 854., 236.);
const LIMIT: usize = 200;
const WINDOW_GAP_MS: i64 = 40_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Direct,
    Derived,
    WithoutRequest,
    Interval,
    Archive,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    id: i64,
    group: u32,
    prior: bool,
    ms: i64,
    bpm: u16,
    kind: Kind,
    measured: bool,
    source: &'static str,
}

impl Point {
    fn from(row: Row) -> Option<Self> {
        if row.metric != Metric::Bpm || row.value <= 0 {
            return None;
        }
        let kind = match row.source {
            "Live HR" => Kind::Direct,
            "From RR" => Kind::Derived,
            UNSOLICITED => Kind::WithoutRequest,
            crate::history::PERIODIC => Kind::Interval,
            crate::history::ARCHIVE => Kind::Archive,
            _ => Kind::Other,
        };
        Some(Self {
            id: row.id,
            group: row.link_group,
            prior: false,
            ms: row.measured_ms.unwrap_or(row.received_ms),
            bpm: u16::try_from(row.value).ok()?,
            measured: row.measured_ms.is_some(),
            kind,
            source: if kind == Kind::WithoutRequest {
                "No request in recording session"
            } else {
                row.source
            },
        })
    }
    fn joins(self, prev: Self) -> bool {
        // The dashboard has only a page-local link group and a process
        // boundary, not a durable connection log. Don't interpolate older
        // observations, archive/one-shot points or mixed sources.
        !self.prior
            && !prev.prior
            && self.group != 0
            && self.group == prev.group
            && self.kind == prev.kind
            && matches!(self.kind, Kind::Direct | Kind::Derived)
            && self.measured == prev.measured
            && self.ms > prev.ms
            && self.ms.saturating_sub(prev.ms) <= WINDOW_GAP_MS
    }
}

#[derive(Default, Debug)]
pub(crate) struct Timeline {
    reader: Browser,
    saved: Option<u64>,
    issued: Option<Instant>,
    waiting: bool,
    failed: bool,
    rows: Vec<Point>,
    pinned: Option<i64>,
    selected: Option<i64>,
}

#[derive(Clone, Copy)]
struct Scale {
    from: i64,
    to: i64,
    low: i32,
    step: i32,
}
impl Scale {
    fn new(rows: &[Point]) -> Self {
        let min = rows.iter().map(|r| i32::from(r.bpm)).min().unwrap_or(1);
        let max = rows.iter().map(|r| i32::from(r.bpm)).max().unwrap_or(1);
        let low = (min - 3).max(0) / 5 * 5;
        let step = ((max + 2 - low + 19) / 20 * 5).max(5);
        Self {
            from: rows.first().map_or(0, |p| p.ms),
            to: rows.last().map_or(0, |p| p.ms),
            low,
            step,
        }
    }
    fn x(self, ms: i64) -> f32 {
        if self.to == self.from {
            return AREA.x + AREA.w / 2.;
        }
        let f =
            (ms as i128 - self.from as i128) as f64 / (self.to as i128 - self.from as i128) as f64;
        AREA.x + 5. + (AREA.w - 10.) * (f.clamp(0., 1.) as f32)
    }
    fn y(self, value: i32) -> f32 {
        AREA.y + AREA.h
            - 4.
            - (AREA.h - 8.) * ((value - self.low) as f32 / (4 * self.step) as f32).clamp(0., 1.)
    }
    fn at(self, r: Point) -> (f32, f32) {
        (self.x(r.ms), self.y(i32::from(r.bpm)))
    }
}

impl Timeline {
    pub(super) fn leave(&mut self) {
        self.rows.clear();
        self.issued = None;
        self.saved = None;
        self.pinned = None;
        self.selected = None;
        self.waiting = false;
        self.failed = false;
    }

    pub(super) fn unpin(&mut self) -> bool {
        let had = self.pinned.take().is_some();
        if had {
            self.selected = None;
        }
        had
    }

    pub(crate) fn dirty(&self, now: Instant) -> bool {
        if self.waiting {
            return true;
        }
        let Some(last) = self.issued else { return true };
        if now.saturating_duration_since(last) < Duration::from_millis(300) {
            return false;
        }
        let s = self.reader.status();
        self.saved != Some(s.saved)
            || (self.failed
                && s.running
                && s.error.is_none()
                && now.saturating_duration_since(last) >= Duration::from_secs(8))
    }
    pub(super) fn update(&mut self, now: Instant) {
        if !self.waiting && self.dirty(now) {
            self.saved = Some(self.reader.status().saved);
            self.reader
                .request(Some(Metric::Bpm), None, None, None, LIMIT);
            self.issued = Some(now);
            self.waiting = true;
        }
        if self.waiting
            && let Some(reply) = self.reader.poll()
        {
            self.waiting = false;
            self.failed = reply.is_err();
            if let Ok(page) = reply {
                let first = self.reader.status().first_new_id;
                self.rows = page
                    .rows
                    .into_iter()
                    .take(LIMIT)
                    .filter_map(Point::from)
                    .map(|mut p| {
                        p.prior = first.is_none_or(|id| p.id < id);
                        p
                    })
                    .collect();
                self.rows.sort_by_key(|r| (r.ms, r.id));
                self.selected = self
                    .selected
                    .filter(|id| self.rows.iter().any(|r| r.id == *id));
                self.pinned = self
                    .pinned
                    .filter(|id| self.rows.iter().any(|r| r.id == *id));
            }
        }
    }

    fn inspect(&mut self, scale: Scale, inp: InputState, focus: bool, nudge: i32) -> usize {
        let last = self.rows.len() - 1;
        let find = |id: i64| self.rows.iter().position(|r| r.id == id);
        let idx = if focus {
            let i = self.pinned.or(self.selected).and_then(find).unwrap_or(last);
            Some(i.saturating_add_signed(nudge as isize).min(last))
        } else if AREA.contains(inp.mx, inp.my) {
            let mut best = f32::MAX;
            let mut pick = last;
            for (i, p) in self.rows.iter().enumerate() {
                let (x, y) = scale.at(*p);
                let dist = (x - inp.mx).abs() + 0.03 * (y - inp.my).abs();
                if dist <= best {
                    pick = i;
                    best = dist;
                }
            }
            Some(pick)
        } else {
            None
        };
        if inp.clicked
            && let Some(i) = idx
        {
            self.pinned = (self.pinned != Some(self.rows[i].id)).then_some(self.rows[i].id);
        } else if focus
            && self.pinned.is_some()
            && let Some(i) = idx
        {
            self.pinned = Some(self.rows[i].id);
        }
        let pick = self.pinned.and_then(find).or(idx);
        self.selected = pick.map(|i| self.rows[i].id);
        pick.unwrap_or(last)
    }
}

fn color(p: Paint, kind: Kind) -> u32 {
    let dark = theme::is_dark(p.bg);
    match kind {
        Kind::Direct => {
            if dark {
                0xff737f
            } else {
                0xb60031
            }
        }
        Kind::Derived => {
            if dark {
                0xb59dff
            } else {
                0x6233ab
            }
        }
        Kind::WithoutRequest => {
            if dark {
                0x61dfcc
            } else {
                0x006e62
            }
        }
        Kind::Interval => {
            if dark {
                0xffcd6b
            } else {
                0x965300
            }
        }
        Kind::Archive => {
            if dark {
                0x74beff
            } else {
                0x00569f
            }
        }
        Kind::Other => p.fg,
    }
}

fn marker(cv: &mut Canvas, x: f32, y: f32, kind: Kind, ink: u32, size: f32) {
    let r = size;
    match kind {
        Kind::WithoutRequest => cv.polyline(
            &[(x, y - r), (x + r, y), (x, y + r), (x - r, y), (x, y - r)],
            1.9,
            ink,
            false,
        ),
        Kind::Interval => cv.polyline(
            &[(x, y - r), (x + r, y + r), (x - r, y + r), (x, y - r)],
            1.8,
            ink,
            false,
        ),
        Kind::Archive => cv.ring(Rect::new(x - r, y - r, 2. * r, 2. * r), r, 1.8, ink),
        Kind::Derived => cv.ring(Rect::new(x - r, y - r, r * 2., r * 2.), 0.5, 1.8, ink),
        _ => cv.dot(x, y, r, ink),
    }
}
fn local_axis(ms: i64, both: bool) -> String {
    let Some(s) = local_time(ms) else {
        return "Unknown time".into();
    };
    if both {
        s.get(..20).unwrap_or(&s).into()
    } else {
        s.get(12..20).unwrap_or(&s).into()
    }
}

impl UiState {
    pub(crate) fn history_chart_active(&self) -> bool {
        self.expanded && self.page == Page::Pulse
    }

    pub(super) fn archive_plot(&self, snap: &AppSnapshot) -> bool {
        self.page == Page::Pulse
            && self.expanded
            && !self.timeline.rows.is_empty()
            && (snap.watch.link.connected().is_some()
                || self.connection.phase == connection::Phase::Idle)
            && !(self.timeline.failed && self.settings.watch.live_hr && snap.hr.live)
    }

    pub(super) fn history_plot(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        use crate::watch::LiveHrRelease;
        let online = snap.watch.link.connected();
        let live =
            self.settings.watch.live_hr && snap.hr.live && snap.hr.bpm > 0 && online.is_some_and(|w| !w.live_wrist_paused);
        let Some(&latest) = self.timeline.rows.last() else {
            return UiAction::None;
        };
        let value = if live { snap.hr.bpm } else { latest.bpm }.to_string();
        cv.text(B, 65., 33., 83., p.fg, &value);
        let unit = 43. + cv.measure(B, 65., &value);
        cv.text(B, 18., unit, 117., p.muted, "BPM");
        let lang = self.settings.language;
        let headline = crate::i18n::tr(
            lang,
            if live {
                "Live reading"
            } else {
                "Last saved reading"
            },
        );
        cv.text(B, 16., 253., 94., p.fg, headline);
        let when = local_time(latest.ms).unwrap_or_else(|| "Time unavailable".into());
        let sub = if live {
            snap.hr.age_seconds.map_or_else(
                || crate::i18n::tr(lang, "Live on this PC").into(),
                |age| crate::i18n::received_ago(lang, age),
            )
        } else {
            format!(
                "{} · {when}",
                crate::i18n::tr(
                    lang,
                    if latest.measured {
                        "Measured"
                    } else {
                        "Received"
                    }
                )
            )
        };
        cv.text(R, 13., 253., 124., p.muted, &sub);
        let scale = Scale::new(&self.timeline.rows);
        cv.register(AREA);
        let idx = self.timeline.inspect(
            scale,
            inp,
            self.focus.focused(AREA),
            i32::from(self.focus.nudge),
        );
        let selected = self.timeline.rows[idx];
        cv.text(
            B,
            14.,
            34.,
            168.,
            p.fg,
            &crate::i18n::local_history_count(lang, self.timeline.rows.len()),
        );
        for (x, k, label) in [
            (280., Kind::Direct, "Live HR"),
            (388., Kind::Derived, "From RR"),
            (502., Kind::WithoutRequest, "No request"),
            (641., Kind::Interval, "Interval"),
            (756., Kind::Archive, "Watch history"),
        ] {
            marker(cv, x, 175., k, color(p, k), 4.);
            cv.text(R, 13., x + 14., 168., p.fg, crate::i18n::tr(lang, label));
        }
        for i in 0..5 {
            let v = scale.low + scale.step * i;
            let y = scale.y(v);
            cv.fill(Rect::new(AREA.x, y, AREA.w, 1.), p.fg, 27);
            cv.text(R, 12., 904., y - 6., p.muted, &v.to_string());
        }
        for r in self.timeline.rows.windows(2) {
            if r[1].joins(r[0]) {
                let (x1, y1) = scale.at(r[0]);
                let (x2, y2) = scale.at(r[1]);
                cv.line(x1, y1, x2, y2, 2.1, color(p, r[1].kind));
            }
        }
        for r in &self.timeline.rows {
            let (x, y) = scale.at(*r);
            marker(
                cv,
                x,
                y,
                r.kind,
                color(p, r.kind),
                if r.kind == Kind::Direct { 2.25 } else { 3. },
            );
        }
        let (x, y) = scale.at(selected);
        cv.fill(Rect::new(x - 0.5, AREA.y, 1.0, AREA.h), p.fg, 85);
        if self.timeline.selected.is_some() || self.timeline.pinned.is_some() {
            let loupe_title = format!("{} BPM", selected.bpm);
            let when_short = local_axis(selected.ms, false);
            let src_line = crate::i18n::tr(lang, selected.source);
            let lines = [
                (when_short.as_str(), p.muted),
                (src_line, color(p, selected.kind)),
            ];
            cv.inner.origin_x = cv.origin;
            liquid_glass_win::ui::draw_loupe(
                &mut cv.inner,
                p.lg,
                x,
                y,
                if self.timeline.pinned.is_some() { 24.0 } else { 20.0 },
                &loupe_title,
                &lines,
                AREA,
            );
        } else {
            cv.ring(
                Rect::new(x - 7.0, y - 7.0, 14.0, 14.0),
                7.0,
                1.7,
                color(p, selected.kind),
            );
        }
        let from = local_axis(scale.from, true);
        cv.text(R, 12.5, AREA.x, 452., p.muted, &from);
        if scale.to != scale.from {
            let to = local_axis(scale.to, true);
            cv.text(
                R,
                12.5,
                AREA.x + AREA.w - cv.measure(R, 12.5, &to),
                452.,
                p.muted,
                &to,
            );
        }
        let tag = crate::i18n::tr(
            lang,
            if self.timeline.pinned.is_some() {
                "Pinned"
            } else if self.timeline.selected.is_some() {
                "Selected"
            } else {
                "Last saved reading"
            },
        );
        cv.text(
            B,
            15.,
            34.,
            484.,
            p.fg,
            &format!("{tag} · {} bpm", selected.bpm),
        );
        let when = local_time(selected.ms).unwrap_or_else(|| "Time unavailable".into());
        let note = format!(
            "{} · {when} · {}",
            crate::i18n::tr(
                lang,
                if selected.measured {
                    "Measured"
                } else {
                    "Received"
                }
            ),
            if selected.prior {
                format!("{} · Earlier run", crate::i18n::tr(lang, selected.source))
            } else {
                crate::i18n::tr(lang, selected.source).to_owned()
            }
        );
        cv.text_clip(
            R,
            13.,
            Rect::new(29., 503., 675., 25.),
            p.muted,
            &note,
            false,
        );
        if draw_btn(
            cv,
            p,
            Rect::new(747., 485., 180., 36.),
            crate::i18n::tr(lang, "View history"),
            false,
            false,
            inp,
        ) {
            self.history.open_bpm();
            self.go(Page::History);
            return UiAction::None;
        }
        cv.fill(Rect::new(34., 538., 892., 1.), p.fg, 30);
        if live {
            return self.live_summary(cv, p, snap);
        }
        let (label, desc) = if let Some(state) = self.interval.status(snap) {
            state
        } else {
            match online {
                None => ("Offline", "These readings are saved on this PC."),
                Some(w) if self.settings.watch.live_hr && w.live_wrist_paused => super::pulse_intervals::pause_copy(w),
                Some(w) if !self.settings.watch.live_hr => match w.live_hr_release {
                    LiveHrRelease::Stopping => {
                        ("Stopping live HR", "Asking the watch to end the stream.")
                    }
                    LiveHrRelease::Acknowledged => (
                        "Live HR off",
                        "The watch acknowledged Stop. Other features can still use the sensor.",
                    ),
                    LiveHrRelease::Unverified => (
                        "Stop not confirmed",
                        "The watch did not confirm the end of the stream.",
                    ),
                    LiveHrRelease::Idle if w.live_hr_needs_reconnect => (
                        "Stream status unknown",
                        "A fresh connection will not request live HR.",
                    ),
                    LiveHrRelease::Idle if w.bg_hr_active => {
                        ("Stopping live HR", "Waiting to end the stream.")
                    }
                    _ => (
                        "Live HR off",
                        "No live requests from Pulse. Incoming readings stay in local history.",
                    ),
                },
                _ => (
                    "Waiting for a new reading",
                    "Saved values are not current measurements.",
                ),
            }
        };
        cv.text(B, 18., 34., 565., p.fg, crate::i18n::tr(lang, label));
        cv.text_clip(
            R,
            14.,
            Rect::new(29., 589., 608., 32.),
            p.muted,
            crate::i18n::tr(lang, desc),
            false,
        );
        if let Some(w) = online {
            let paused = self.settings.watch.live_hr && w.live_wrist_paused;
            let retry = (!self.settings.watch.live_hr || paused)
                && matches!(w.transfer, TransferState::Idle)
                && (w.live_hr_release == LiveHrRelease::Unverified
                    || (w.live_hr_release == LiveHrRelease::Idle && w.live_hr_needs_reconnect));
            if retry
                && draw_btn(
                    cv,
                    p,
                    Rect::new(661., 572., 266., 41.),
                    crate::i18n::tr(lang, if paused { "Reconnect" } else { "Reconnect without live HR" }),
                    true,
                    false,
                    inp,
                )
            {
                return UiAction::Watch(WatchCmd::Connect);
            }
            if paused && !retry {
                return self.resume_button(cv,p,snap,inp,Rect::new(723.,572.,204.,41.));
            }
            if !retry
                && draw_btn(
                    cv,
                    p,
                    Rect::new(723., 572., 204., 41.),
                    crate::i18n::tr(lang, "Watch details"),
                    false,
                    false,
                    inp,
                )
            {
                self.go(Page::Device);
            }
        } else if draw_btn(
            cv,
            p,
            Rect::new(723., 572., 204., 41.),
            self.connection.phase.primary(),
            true,
            false,
            inp,
        ) {
            return self.connection_primary();
        }
        UiAction::None
    }
}
#[cfg(test)]
impl Timeline {
    pub(crate) fn fixture(&mut self) {
        use crate::history::{Page, Status};
        let samples: Vec<_> = (0..60)
            .rev()
            .map(|i| {
                let (source, tail) = match i {
                    14..=20 => ("Watch history", 0),
                    48..=54 => (crate::history::PERIODIC, 80_000),
                    0..=23 => ("Live HR", 0),
                    24..=37 => ("From RR", 0),
                    38..=43 => (UNSOLICITED, 45_000),
                    _ => ("Live HR", 80_000),
                };
                let pulse = (72. + 6. * (i as f64 / 4.2).sin() + 2.8 * (i as f64 / 1.53).cos())
                    .round() as i64;
                Row {
                    id: i + 1,
                    link_group: if i <= 45 { 1 } else { 2 },
                    received_ms: 1_787_473_542_523 + i * 5000 + tail,
                    measured_ms: (source == "Watch history")
                        .then_some(1_787_473_542_523 + i * 5000 + tail - 100),
                    metric: Metric::Bpm,
                    value: pulse,
                    source,
                    quality: None,
                }
            })
            .collect();
        self.reader.set_fixture(
            Ok(Page {
                rows: samples,
                ..Page::default()
            }),
            Status {
                saved: 312,
                first_new_id: Some(1),
                running: true,
                ..Status::default()
            },
        );
        self.saved = None;
        self.issued = None;
    }
    pub(crate) fn probe(&self) -> (usize, Option<i64>) {
        (self.rows.len(), self.pinned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_timeline_keeps_real_spacing_and_no_false_continuity() {
        let mut t = Timeline::default();
        t.fixture();
        t.update(Instant::now());
        assert_eq!(t.rows.len(), 60);
        let s = Scale::new(&t.rows);
        assert!(t.rows[1].joins(t.rows[0]));
        assert!(!t.rows[24].joins(t.rows[23]));
        assert!(!t.rows[38].joins(t.rows[37]));
        assert!(!t.rows[39].joins(t.rows[38]));
        assert!(!t.rows[44].joins(t.rows[43]));
        assert!(t.rows[45].joins(t.rows[44]));
        assert!(t.rows[14].measured && t.rows[14].kind == Kind::Archive);
        assert!(t.rows[48].kind == Kind::Interval);
        assert!(!t.rows[49].joins(t.rows[48]));
        assert!(!t.rows[46].joins(t.rows[45]));
        assert!(
            !Point {
                prior: true,
                ..t.rows[1]
            }
            .joins(t.rows[0])
        );
        let first = t.rows[0];
        let x = |i: usize| s.x(t.rows[i].ms);
        assert!((x(38) - x(37)) > 9.9 * (x(1) - x(0)));
        assert!(
            !Point {
                ms: first.ms + 41_000,
                ..first
            }
            .joins(first)
        );
        assert!(
            !Point {
                measured: true,
                ..t.rows[1]
            }
            .joins(first)
        );
        let bad = Row {
            id: 0,
            link_group: 1,
            received_ms: 0,
            measured_ms: None,
            metric: Metric::Bpm,
            value: 0,
            source: "Live HR",
            quality: None,
        };
        assert!(Point::from(bad.clone()).is_none());
        assert!(
            Point::from(Row {
                metric: Metric::RestingHr,
                value: 69,
                ..bad
            })
            .is_none()
        );
        assert!(Scale::new(&t.rows[0..1]).x(first.ms).is_finite());
    }
}
