//! Foreground-only motion inspection. A UI-owned lease closes the stream even
//! when the worker command queue is busy or this page goes away unexpectedly.
use super::*;
use crate::watch::acc_api::{Phase, Request, View};
use Font::{Regular as R, Semibold as B};

const BUTTON: Rect = Rect::new(720., 139., 178., 42.);

#[derive(Default)]
pub(crate) struct Panel {
    #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
    pub(crate) wizard: super::arm_screen::Wizard,
    #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
    pub(crate) auto: super::auto_elbow::Auto,
    request: Option<Request>,
    press: Option<u64>,
    lost: bool,
    rejected: bool,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Panel {
    pub(super) fn sync(&mut self, snap: &AppSnapshot) {
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.wizard.tick(
            Instant::now(),
            snap.watch.link.connected().map(|w| w.layout_session),
        );
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.wizard.fresh_connection(snap);
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.auto.sync(snap);
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.wizard
            .sync_viewer(snap, self.request.as_ref().is_none_or(Request::done));
        let Some(r) = &self.request else {
            return;
        };
        let watch = snap.watch.link.connected();
        if watch.is_none_or(|w| w.layout_session != r.session) {
            self.cancel();
            self.request = None;
            self.lost = true;
        } else if r.done() {
            self.rejected = watch.is_none_or(|w| w.motion.serial != r.serial);
            self.request = None;
        }
    }
    pub(super) fn cancel(&mut self) {
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.wizard.cancel();
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        self.auto.cancel();
        if let Some(req) = &self.request {
            req.cancel();
        }
        self.press = None;
    }
    pub(crate) fn dirty(&self) -> bool {
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        if self.wizard.dirty() || self.auto.dirty() {
            return true;
        }
        self.request.as_ref().is_some_and(Request::done)
    }
    fn hit(&mut self, target: Option<u64>, inp: InputState, keyboard: bool) -> bool {
        let over = BUTTON.contains(inp.mx, inp.my);
        if inp.pressed {
            self.press = target.filter(|_| over);
        } else if self.press != target {
            self.press = None;
        }
        let hit = over && target.is_some() && inp.clicked && (keyboard || self.press == target);
        if !inp.down || inp.clicked {
            self.press = None;
        }
        hit
    }
    fn status(
        &self,
        v: View,
        linked: bool,
        blocked: Option<&'static str>,
        p: Paint,
    ) -> (&'static str, &'static str, u32) {
        use Phase::*;
        if self.lost {
            return (
                "Connection changed",
                "The previous stream ended locally. Stop on the watch was not verified.",
                p.warn,
            );
        }
        if !linked {
            return (
                "Watch offline",
                "Connect your Watch D3 to read motion.",
                p.muted,
            );
        }
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        if self.wizard.switching() {
            return (
                "Stopping accelerometer",
                "Calibration opens after Stop is confirmed. It will not start automatically.",
                p.warn,
            );
        }
        if self.rejected && v.can_start() {
            return (
                "Not started",
                "The watch was busy or the request was cancelled. Select Start to try again.",
                p.warn,
            );
        }
        if let Some(r) = &self.request {
            if r.cancelled() && !matches!(v.phase, Stopping | Tail | Unverified) {
                return (
                    "Stopping",
                    "Waiting for the current request to close.",
                    p.warn,
                );
            }
            if r.serial != v.serial {
                return ("Preparing", "Waiting for the watch connection.", p.muted);
            }
        }
        if let Some(note) = blocked
            && v.can_start()
        {
            return ("Watch busy", note, p.warn);
        }
        match v.phase {
            Unavailable => (
                "Not available",
                "This connection has not confirmed motion support.",
                p.muted,
            ),
            Ready => (
                "Ready",
                "Start reads the watch's current sensor list before opening a stream.",
                p.fg,
            ),
            Catalogue => (
                "Checking sensors",
                "Looking for an accelerometer on the connected watch.",
                p.fg,
            ),
            Starting => ("Starting", "Waiting for the watch to confirm Start.", p.fg),
            Live if v.axes.is_none() => (
                "Waiting for data",
                "Start acknowledged. Waiting for the first complete sample.",
                p.fg,
            ),
            Live => (
                "Receiving",
                "Showing the latest sample. The rate is measured on this PC.",
                p.ok,
            ),
            Stopping => ("Stopping", "Waiting for the watch to confirm Stop.", p.warn),
            Tail => (
                "Stop acknowledged",
                "Checking that no further samples arrive.",
                p.fg,
            ),
            Stopped => ("Stopped", v.note, p.fg),
            Blocked => ("Stream unavailable", v.note, p.warn),
            Unverified => ("Stop not verified", v.note, p.err),
        }
    }
}
impl UiState {
    pub(super) fn page_motion(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        if self.motion.auto.open {
            return self.page_auto_elbow(cv, p, snap, inp);
        }
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        if self.motion.wizard.open {
            return self.page_calibration(cv, p, snap, inp);
        }
        let w = snap.watch.link.connected();
        let v = w.map_or(View::default(), |w| w.motion);
        let target = snap.watch.link.contact_target();
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        let target = target.and_then(|w| {
            if self.motion.auto.blocks() {
                Err("Check D3 sensor status before starting.")
            } else {
                Ok(w)
            }
        });
        let can_start = target
            .ok()
            .filter(|_| v.can_start() && self.motion.request.is_none())
            .map(|w| w.layout_session);
        let cancelable = self.motion.request.as_ref().is_some_and(|r| !r.cancelled())
            && !matches!(v.phase, Phase::Stopping | Phase::Tail);
        let current = self
            .motion
            .request
            .as_ref()
            .is_some_and(|r| r.serial == v.serial && !r.cancelled());
        let (title, details, ink) = self.motion.status(v, w.is_some(), target.err(), p);
        cv.surface(Rect::new(32., 113., 896., 96.), p.panel, p.line);
        cv.dot(63., 147., 4., ink);
        cv.text(B, 20., 80., 134., p.fg, title);
        cv.text_clip(
            R,
            14.,
            Rect::new(75., 161., 624., 32.),
            p.muted,
            details,
            false,
        );
        let mut action = UiAction::None;
        let hit = self.motion.hit(can_start, inp, self.focus.focused(BUTTON));
        if cancelable {
            if draw_btn(cv, p, BUTTON, "Stop", false, true, inp) {
                self.cancel_motion();
            }
        } else if let Some(session) = can_start {
            if draw_btn(cv, p, BUTTON, "Start", true, false, inp) && hit {
                let r = Request::new(session);
                self.motion.lost = false;
                self.motion.rejected = false;
                self.motion.request = Some(r.clone());
                action = UiAction::Watch(WatchCmd::StartMotion(r));
            }
        } else {
            liquid::muted_button(
                cv,
                p,
                BUTTON,
                if v.active() || self.motion.request.is_some() {
                    "Stopping"
                } else {
                    "Start"
                },
            );
        }

        // Signed values on a shared power-of-two display scale. Neither
        // physical units nor a hardware sample frequency are inferred.
        let axes = v.axes.filter(|_| current && v.phase == Phase::Live);
        let span = axes
            .map_or(1, |a| {
                a.into_iter()
                    .map(i16::unsigned_abs)
                    .max()
                    .unwrap_or(1)
                    .max(1) as u32
            })
            .next_power_of_two();
        cv.surface(Rect::new(32., 227., 896., 258.), p.panel, p.line);
        #[cfg(all(feature="vr-dashboard",not(feature="study")))]
        let show_example = cfg!(dashboard_native) && axes.is_none() && !v.active()
            && self.motion.request.is_none() && !self.motion.auto.blocks()
            && !self.motion.wizard.dirty() && !self.motion.wizard.switching()
            && !matches!(v.phase, Phase::Unverified | Phase::Blocked) && !self.motion.lost;
        #[cfg(not(all(feature="vr-dashboard",not(feature="study"))))]
        let show_example = false;
        #[cfg(all(feature="vr-dashboard",not(feature="study")))]
        if show_example {
            cv.text(B,21.,64.,286.,p.fg,"See the elbow in 3D");
            cv.text(R,15.,64.,332.,p.fg,"One controller position, two possible elbows.");
            cv.text(R,15.,64.,363.,p.muted,"No watch, SteamVR or wrist calibration needed for the example.");
            cv.text(R,14.,64.,412.,p.muted,"For a live preview, choose Auto Elbow below. No pose is sent to the game.");
            self.motion.auto.example_entry(cv,p,inp,self.focus.focused(super::auto_elbow::EXAMPLE_ENTRY));
        }
        if !show_example {
        cv.text(B, 16., 56., 249., p.fg, "Axis");
        cv.text_clip(
            B,
            16.,
            Rect::new(708., 238., 186., 42.),
            p.fg,
            "Raw counts",
            true,
        );
        cv.text(R, 14., 397., 251., p.muted, "0");
        if axes.is_some() {
            cv.text(R, 14., 120., 251., p.muted, &format!("-{span}"));
            cv.text(R, 14., 644., 251., p.muted, &format!("+{span}"));
        }
        cv.line(401., 277., 401., 461., 1., p.edge);
        for (i, (axis, color)) in [("X", p.accent), ("Y", p.ok), ("Z", p.warn)]
            .into_iter()
            .enumerate()
        {
            let y = 307. + i as f32 * 61.;
            let color = if cv.accessibility.high_contrast {
                p.fg
            } else {
                color
            };
            cv.text(B, 20., 65., y - 13., p.fg, axis);
            cv.rounded(Rect::new(121., y - 5., 560., 10.), 5., p.edge, 52);
            let mut value = "—".to_owned();
            if let Some(raw) = axes {
                let offset = 280. * f32::from(raw[i]) / span as f32;
                if offset.abs() > 1. {
                    cv.line(401., y, 401. + offset, y, 5., color);
                }
                cv.dot(401. + offset, y, 6., color);
                value = raw[i].to_string();
            }
            cv.text_clip(
                B,
                26.,
                Rect::new(708., y - 24., 186., 48.),
                p.fg,
                &value,
                true,
            );
        }
        }
        cv.surface(Rect::new(32., 503., 896., 94.), p.panel, p.line);
        let rate = v
            .rate_tenths
            .filter(|_| axes.is_some())
            .map_or_else(|| "—".into(), |n| format!("{}.{:01}", n / 10, n % 10));
        let total = if v.count == 0
            || self.motion.lost
            || self
                .motion
                .request
                .as_ref()
                .is_some_and(|r| r.serial != v.serial)
        {
            "—".into()
        } else {
            v.count.to_string()
        };
        for (x, value, label) in [
            (58., rate, "Samples per second on this PC"),
            (508., total, "Samples received"),
        ] {
            cv.text(B, 24., x, 517., p.fg, &value);
            cv.text(R, 14., x, 554., p.muted, label);
        }
        cv.line(479., 521., 479., 578., 1., p.line);
        let hint = if cfg!(all(feature = "arm-calibration", not(feature = "study")))
            && v.phase == Phase::Live
            && current
        {
            "Stop the viewer first for Auto Elbow."
        } else if matches!(v.phase, Phase::Unverified | Phase::Blocked) || self.motion.lost {
            "Check the watch and reconnect before starting another sensor stream."
        } else {
            "Leaving this page or switching apps stops the preview."
        };
        #[cfg(all(feature = "arm-calibration", not(feature = "study")))]
        {
            cv.text_clip(
                R,
                14.,
                Rect::new(32., 608., 448., 32.),
                p.muted,
                hint,
                false,
            );
            let busy = self.motion.request.is_some()
                || self.motion.wizard.dirty()
                || self.motion.wizard.switching()
                || v.active();
            self.motion.auto.entry(
                cv,
                p,
                inp,
                self.focus.focused(super::auto_elbow::OPEN),
                busy,
            );
            if self.motion.auto.blocks() {
                liquid::muted_button(cv, p, super::arm_screen::OPEN, "Wrist calibration");
            } else {
                self.motion.wizard.entry(
                    cv,
                    p,
                    inp,
                    self.focus.focused(super::arm_screen::OPEN),
                    snap,
                    self.motion.request.as_ref(),
                );
            }
        }
        #[cfg(not(all(feature = "arm-calibration", not(feature = "study"))))]
        cv.text(R, 14., 36., 617., p.muted, hint);
        action
    }
}
