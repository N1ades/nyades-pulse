//! Interval timing controls requests, never the watch's hardware rate.
//! No schedule is armed by opening a page, selecting a preset or restarting.
use super::*;
use crate::watch::{LiveHrRelease, PERIODIC_INTERVALS, PeriodicHr};
use Font::{Regular as R, Semibold as B};

const START: Rect = Rect::new(700., 478., 188., 43.);
const SWITCH: Rect = Rect::new(525., 78., 160., 38.);

#[derive(Debug)]
pub(super) struct Panel {
    pub(super) open: bool,
    pub(super) value: u64,
    minutes: bool,
    pub(super) press: Option<(u64, u64)>,
    pending: Option<(u64, u64)>,
    resume_press: Option<(u64, u64)>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            value: 5,
            minutes: true,
            press: None,
            pending: None,
            resume_press: None,
        }
    }
}
fn duration(seconds: u64) -> String {
    if seconds.is_multiple_of(60) && seconds > 0 {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    }
}
fn state(snap: &AppSnapshot) -> PeriodicHr {
    snap.watch
        .link
        .connected()
        .map_or(PeriodicHr::Off, |w| w.periodic_hr)
}
impl Panel {
    pub(super) fn parse(&self, raw: &str) -> Option<u64> {
        let trimmed = raw.trim();
        if !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.seconds(trimmed.parse::<u64>().ok()?)
    }
    fn seconds(&self, v: u64) -> Option<u64> {
        let duration = v.checked_mul(if self.minutes { 60 } else { 1 })?;
        crate::watch::valid_interval(duration).then_some(duration)
    }
    fn draft(&self) -> Option<u64> {
        self.seconds(self.value)
    }
    // These are units for the typed value, not a duration converter.
    // Always retain the exact digits. Switching "37 sec" to "37 min"
    // cannot round a fraction to zero or start a measurement.
    fn switch_unit(&mut self, to_minutes: bool) {
        self.minutes = to_minutes;
    }
    pub(super) fn leave(&mut self) {
        self.resume_press = None;
        self.open = false;
        self.press = None;
    }
    pub(super) fn sync(&mut self, snap: &AppSnapshot) {
        if self.resume_press != resume_key(snap) {
            self.resume_press = None;
        }
        let session = snap.watch.link.connected().map(|w| w.layout_session);
        if self.press.is_some_and(|(key, _)| Some(key) != session) {
            self.press = None;
        }
        if self.pending.is_some_and(|(key, seq)| {
            Some(key) != session
                || state(snap) != PeriodicHr::Off
                || (seq != snap.notice_seq
                    && (snap.notice.starts_with("Interval unavailable")
                        || snap.notice.starts_with("This timer interval is too large")))
        }) {
            self.pending = None;
        }
    }
    fn running(&self, snap: &AppSnapshot) -> bool {
        self.pending.is_some() || !matches!(state(snap), PeriodicHr::Off | PeriodicHr::Paused)
    }
    pub(super) fn sidebar(&self, snap: &AppSnapshot) -> Option<&'static str> {
        Some(match state(snap) {
            PeriodicHr::Paused => "Check stream",
            PeriodicHr::Stopping => "Stopping",
            PeriodicHr::Sleeping if snap.watch.link.connected().is_some_and(|w| w.off_wrist) => {
                "Off wrist"
            }
            PeriodicHr::Off if self.pending.is_none() => return None,
            _ => "Interval HR",
        })
    }
    pub(super) fn status(&self, snap: &AppSnapshot) -> Option<(&'static str, &'static str)> {
        use PeriodicHr::*;
        Some(match state(snap) {
            Off if self.pending.is_some() => (
                "Interval queued",
                "Waiting for the current watch connection to be ready.",
            ),
            Off => return None,
            Starting => (
                "Starting a reading",
                "Waiting for the watch to confirm the request.",
            ),
            Waiting => (
                "Waiting for one reading",
                "Pulse will request Stop after one fresh reading or a 15-second timeout.",
            ),
            Stopping => (
                "Stopping the stream",
                "Waiting for the watch to confirm Stop. No overlapping requests.",
            ),
            Sleeping if snap.watch.link.connected().is_some_and(|w| w.off_wrist) => (
                "Interval paused off wrist",
                "Readings resume on schedule after your watch reports it is back on.",
            ),
            Sleeping => (
                "Waiting for the next reading",
                "Pulse waits for the selected interval and an available watch.",
            ),
            Paused => (
                "Interval paused",
                "The last request is unconfirmed. Reconnect before trying again.",
            ),
        })
    }
    fn start_hit(&mut self, target: Option<(u64, u64)>, inp: InputState, keyboard: bool) -> bool {
        let over = START.contains(inp.mx, inp.my);
        if inp.pressed {
            self.press = target.filter(|_| over);
        } else if self.press != target {
            self.press = None;
        }
        let result = target.is_some() && over && inp.clicked && (keyboard || self.press == target);
        if !inp.down || inp.clicked {
            self.press = None;
        }
        result
    }
}
fn resume_key(snap: &AppSnapshot) -> Option<(u64, u64)> {
    let w = snap.watch.link.contact_target().ok()?;
    (w.live_wrist_paused
        && !w.off_wrist
        && !w.bg_hr_active
        && !w.live_hr_needs_reconnect
        && w.periodic_hr == PeriodicHr::Off
        && matches!(
            w.live_hr_release,
            LiveHrRelease::Idle | LiveHrRelease::Acknowledged
        ))
    .then_some((w.layout_session, w.wrist_epoch))
}

pub(super) fn pause_copy(w: &crate::watch::ConnectedWatch) -> (&'static str, &'static str) {
    match w.live_hr_release {
        LiveHrRelease::Unverified => (
            "Stream status unknown",
            "Stop not verified. Reconnect before resuming Live HR.",
        ),
        LiveHrRelease::Stopping => ("Pausing live HR", "Waiting for your watch to confirm Stop."),
        _ if w.bg_hr_active => (
            "Pausing live HR",
            "Finishing the current operation before Stop.",
        ),
        LiveHrRelease::Acknowledged if w.off_wrist => (
            "Watch off wrist",
            "Stop acknowledged. Put your watch back on to resume Live HR.",
        ),
        _ if w.off_wrist => (
            "Watch off wrist",
            "Live HR is paused. Put your watch back on to resume.",
        ),
        _ if w.wear == crate::watch::WearState::OnWrist => (
            "Live HR paused",
            "Your watch is back on. Resume when you are ready.",
        ),
        _ => (
            "Live HR paused",
            "Wear status unknown. Check your watch before resuming.",
        ),
    }
}

impl UiState {
    pub(super) fn resume_button(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
        rect: Rect,
    ) -> UiAction {
        let target = resume_key(snap);
        if inp.pressed {
            self.interval.resume_press = target.filter(|_| rect.contains(inp.mx, inp.my));
        }
        let pressed = self.interval.resume_press == target && target.is_some()
            || (self.focus.by_keyboard && self.focus.focused(rect));
        if inp.clicked || !inp.down {
            self.interval.resume_press = None;
        }
        if let Some((session, interruption)) = target {
            if draw_btn(cv, p, rect, "Resume live HR", true, false, inp) && pressed {
                return UiAction::Watch(WatchCmd::ResumeLive {
                    session,
                    interruption,
                });
            }
        } else if snap.watch.link.connected().is_some_and(|w| !w.off_wrist) {
            liquid::muted_button(cv, p, rect, "Resume live HR");
        }
        UiAction::None
    }

    pub(super) fn live_switch(
        &self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
        control: Rect,
    ) -> bool {
        let lang = self.settings.language;
        let enabled = self.settings.watch.live_hr;
        if let Some(w) = snap.watch.link.connected()
            && !enabled
            && w.off_wrist
        {
            liquid::muted_button(cv, p, control, crate::i18n::tr(lang, "Off wrist"));
            return false;
        }
        liquid::toggle(cv, p, control, crate::i18n::tr(lang, "Live HR from watch"), enabled, inp)
    }

    #[cfg(test)]
    pub(crate) fn interval_fixture(&mut self) {
        self.interval.open = true;
        self.interval.minutes = false;
        self.interval.value = 37;
    }
    pub(super) fn interval_toolbar(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
        control: Rect,
    ) -> Option<UiAction> {
        let lang = self.settings.language;
        let active = self.interval.running(snap);
        let paused = state(snap) == PeriodicHr::Paused;
        let label = crate::i18n::tr(
            lang,
            if self.interval.open {
                "Back"
            } else if paused {
                "Interval paused"
            } else if active {
                "Interval details"
            } else {
                "Interval…"
            },
        );
        // A second click on Stop must never land on Live HR as the UI
        // changes back to idle. The action at SWITCH is always a safe one.
        let disclosure = if active || paused {
            Rect::new(control.x + 1., control.y, control.w - 1., control.h)
        } else {
            SWITCH
        };
        if draw_btn(cv, p, disclosure, label, false, false, inp) {
            self.interval.open = !self.interval.open;
            self.interval.press = None;
            self.timeline.unpin();
            self.focus.cancel();
            return Some(UiAction::None);
        }
        if active {
            if draw_btn(cv, p, SWITCH, "Stop interval", false, true, inp) {
                return Some(self.stop_interval(snap));
            }
        } else if paused {
            if snap.watch.link.contact_target().is_ok() {
                if draw_btn(cv, p, SWITCH, "Reconnect", true, false, inp) {
                    self.interval.leave();
                    return Some(UiAction::Watch(WatchCmd::Connect));
                }
            } else {
                liquid::muted_button(cv, p, SWITCH, "Reconnect");
            }
        } else if self.live_switch(cv, p, snap, inp, control) {
            self.settings.watch.live_hr = !self.settings.watch.live_hr;
            self.pin_index = None;
            self.read_index = None;
            self.inspected.clear();
            self.interval.press = None;
            return Some(UiAction::None);
        }
        if self.interval.open {
            return Some(self.interval_body(cv, p, snap, inp));
        }
        if let Some((title, subtitle)) = self.interval.status(snap)
            && !self.archive_plot(snap)
        {
            cv.text(B, 30., 62., 266., p.fg, title);
            cv.text(R, 16., 62., 317., p.muted, subtitle);
            if let Some(w) = snap.watch.link.connected()
                && w.periodic_secs > 0
            {
                cv.text(
                    B,
                    17.,
                    62.,
                    379.,
                    p.fg,
                    &format!("Minimum interval: {}", duration(w.periodic_secs)),
                );
            }
            return Some(UiAction::None);
        }
        None
    }
    fn stop_interval(&mut self, snap: &AppSnapshot) -> UiAction {
        self.interval.pending = None;
        self.interval.press = None;
        snap.watch.link.connected().map_or(UiAction::None, |w| {
            UiAction::Watch(WatchCmd::StopPeriodic {
                session: w.layout_session,
            })
        })
    }
    fn interval_target(&self, snap: &AppSnapshot) -> Result<(u64, u64), &'static str> {
        if self.settings.watch.live_hr {
            return Err("Turn off Live HR above to allow separate readings.");
        }
        let Some(current) = snap.watch.link.connected() else {
            return Err("Connect your watch first.");
        };
        if self.call_queued {
            return Err("Finish the call test first.");
        }
        let watch = snap.watch.link.contact_target()?;
        if watch.off_wrist {
            return Err("Put your watch back on before starting an interval.");
        }
        if !watch.periodic_supported {
            return Err("This connection has not confirmed support for interval readings.");
        }
        if current.live_hr_needs_reconnect || watch.live_hr_release == LiveHrRelease::Unverified {
            return Err("The previous stream is unconfirmed. Reconnect first.");
        }
        if watch.bg_hr_active || watch.live_hr_release == LiveHrRelease::Stopping {
            return Err("Waiting for live HR to stop.");
        }
        if self.active_edit.is_some() {
            return Err("Press Enter to confirm the duration.");
        }
        if self.interval.pending.is_some() || watch.periodic_hr != PeriodicHr::Off {
            return Err("The previous request is still in progress.");
        }
        let seconds = self
            .interval
            .draft()
            .ok_or("Enter a positive whole number that fits the timer.")?;
        Ok((watch.layout_session, seconds))
    }
    fn interval_body(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let active = self.interval.running(snap);
        let paused = state(snap) == PeriodicHr::Paused;
        cv.text(B, 27., 34., 83., p.fg, "Interval readings");
        cv.text(
            R,
            15.,
            35.,
            130.,
            p.muted,
            "For this connection only. A restart or reconnect clears the schedule.",
        );
        cv.surface(Rect::new(34., 178., 896., 382.), p.panel, p.line);
        cv.text(B, 19., 73., 209., p.fg, "Minimum time between starts");
        cv.text(R,14.,73.,244.,p.muted,"This changes how often Pulse asks for a reading, not how fast the watch sensor samples.");
        if let Some((title, subtitle)) = self.interval.status(snap) {
            let seconds = snap.watch.link.connected().map_or(0, |w| w.periodic_secs);
            let d = if seconds > 0 {
                seconds
            } else {
                self.interval.draft().unwrap_or_default()
            };
            cv.text(B, 32., 73., 290., p.fg, &duration(d));
            cv.text(B, 20., 73., 379., if paused { p.err } else { p.fg }, title);
            cv.text(R, 15., 73., 416., p.muted, subtitle);
            if active {
                cv.text(
                    R,
                    14.,
                    73.,
                    490.,
                    p.muted,
                    "You can return to the chart without stopping the schedule.",
                );
            }
        } else {
            for (i, &duration) in PERIODIC_INTERVALS.iter().enumerate() {
                let r = Rect::new(73. + i as f32 * 206., 292., 196., 43.);
                if draw_btn(
                    cv,
                    p,
                    r,
                    &format!("{} min", duration / 60),
                    self.interval.draft() == Some(duration),
                    false,
                    inp,
                ) {
                    self.interval.value = duration / 60;
                    self.interval.minutes = true;
                    self.interval.press = None;
                }
            }
            self.input(
                cv,
                p,
                EditField::IntervalNumber,
                Rect::new(73., 372., 363., 42.),
                &self.interval.value.to_string(),
                "Whole number",
                inp,
            );
            for (i, label) in ["Seconds", "Minutes"].into_iter().enumerate() {
                let minutes = i == 1;
                let r = Rect::new(454. + i as f32 * 165., 372., 155., 42.);
                if draw_btn(
                    cv,
                    p,
                    r,
                    label,
                    self.interval.minutes == minutes,
                    false,
                    inp,
                ) {
                    self.interval.switch_unit(minutes);
                    self.interval.press = None;
                }
            }
            let target = self.interval_target(snap);
            let pressed = self
                .interval
                .start_hit(target.ok(), inp, self.focus.focused(START));
            let (reason, ink) = if let Some(error) = self
                .active_edit
                .and_then(|field| self.edit_error(field, &self.edit_buf))
            {
                (error.to_string(), p.err)
            } else {
                match target {
                    Ok((_, s)) => (
                        format!("Start now, then at least {} apart.", duration(s)),
                        p.fg,
                    ),
                    Err(message) => (message.to_string(), p.muted),
                }
            };
            cv.text_clip(B, 14., Rect::new(68., 477., 616., 42.), ink, &reason, false);
            if let Ok((session, interval_secs)) = target {
                if draw_btn(cv, p, START, "Start interval", true, false, inp) && pressed {
                    self.interval.pending = Some((session, snap.notice_seq));
                    return UiAction::Watch(WatchCmd::StartPeriodic {
                        session,
                        interval_secs,
                    });
                }
            } else {
                liquid::muted_button(cv, p, START, "Start interval");
            }
        }
        cv.text(R,14.,36.,589.,p.fg,"Each request ends after one fresh reading or 15 seconds. Pulse then asks the watch to stop.");
        cv.text(
            R,
            14.,
            36.,
            614.,
            p.muted,
            "A new request waits for Stop confirmation. Missed intervals do not queue up.",
        );
        UiAction::None
    }
}
