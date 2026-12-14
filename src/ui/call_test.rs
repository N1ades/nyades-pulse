//! Manual call-pattern test only. The worker owns timing, transport and
//! acknowledgements. Never dispatch a test when opening or editing this sheet.
use super::*;

const BODY: Rect = Rect::new(220., 145., 570., 410.);
const CLOSE: Rect = Rect::new(678., 163., 88., 34.);
const STOP: Rect = Rect::new(496., 491., 118., 40.);
const START: Rect = Rect::new(626., 491., 140., 40.);

pub(super) fn cancel_hit(inp: InputState) -> bool {
    !BODY.contains(inp.mx, inp.my)
        || CLOSE.contains(inp.mx, inp.my)
        || STOP.contains(inp.mx, inp.my)
}

/// A press while disconnected, during cooldown, or on another session
/// must not become a valid Start just because the release is on the button.
fn start_hit(
    press: &mut Option<u64>,
    target: Option<u64>,
    inp: InputState,
    keyboard: bool,
) -> bool {
    let over = START.contains(inp.mx, inp.my);
    if inp.pressed {
        *press = target.filter(|_| over);
    } else if *press != target {
        *press = None;
    }
    let hit = over && inp.clicked && target.is_some() && (keyboard || *press == target);
    if !inp.down || inp.clicked {
        *press = None;
    }
    hit
}

/// Explain a completed or interrupted test, not a future timer.
fn result_hint(status: &str) -> Option<&'static str> {
    if status.ends_with("No further pulses.") {
        Some("Pulse could not match every reply to a specific step.")
    } else if status.contains("not verified") {
        Some("Still ringing? Press Stop. If quiet, reconnect.")
    } else {
        None
    }
}

fn stop_session(snap: &AppSnapshot, queued: bool) -> Option<u64> {
    // A transfer can block a new test, never a Stop for the current one.
    snap.watch
        .link
        .connected()
        .filter(|w| queued || w.call_id.is_some())
        .map(|w| w.layout_session)
}

impl UiState {
    pub(super) fn dismiss_call(&mut self, _snap: &AppSnapshot) -> UiAction {
        self.call_press = None;
        self.overlay = Overlay::None;
        self.focus.cancel();
        if matches!(
            self.active_edit,
            Some(EditField::CallOn | EditField::CallGap | EditField::CallCount)
        ) {
            self.active_edit = None;
            self.edit_buf.clear();
            self.focus.selected = false;
        }
        // The window observes the overlay transition, including clicks on Close,
        // and cancels the queued/active driver. A manual retry requires Stop.
        UiAction::None
    }

    fn call_fields(&mut self, cv: &mut Canvas, p: Paint, inp: InputState, locked: bool) {
        let c = &self.settings.call;
        let fields = [
            (
                244.,
                EditField::CallOn,
                c.on_ms,
                "On time (ms)",
                "Greater than 0",
            ),
            (
                422.,
                EditField::CallGap,
                c.gap_ms,
                "Gap (ms)",
                "0 = no extra delay",
            ),
            (
                600.,
                EditField::CallCount,
                c.repeats,
                "Total pulses",
                "1 to 65,536 (16-bit ID)",
            ),
        ];
        for (x, field, value, label, hint) in fields {
            cv.text(Font::Semibold, 14., x, 249., p.fg, label);
            let area = Rect::new(x, 272., 166., 36.);
            if locked {
                cv.rounded(area, 9., p.raised, 255);
                cv.text(
                    Font::Regular,
                    14.,
                    x + 10.,
                    282.,
                    p.muted,
                    &value.to_string(),
                );
            } else {
                self.input(cv, p, field, area, &value.to_string(), "", inp);
            }
            cv.text(Font::Regular, 13., x, 315., p.muted, hint);
        }
    }

    fn call_error(&self) -> Option<&'static str> {
        if let Some(field @ (EditField::CallOn | EditField::CallGap | EditField::CallCount)) =
            self.active_edit
            && let Some(reason) = self.edit_error(field, &self.edit_buf)
        {
            return Some(reason);
        }
        let c = &self.settings.call;
        if c.on_ms == 0 {
            return Some("On time must be at least 1 ms.");
        }
        if !(1..=u32::from(u16::MAX) + 1).contains(&c.repeats) {
            return Some("Enter 1 to 65,536 pulses. Each needs its own 16-bit call ID.");
        }
        None
    }

    pub(super) fn call_test(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        if inp.clicked && !BODY.contains(inp.mx, inp.my) {
            return self.dismiss_call(snap);
        }
        cv.rounded(Rect::new(218., 148., 574., 412.), 23., 0, 33);
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.in_popup = true;
            cv.cut_ink(BODY);
        }
        cv.rounded(BODY, 21., p.panel, 255);
        cv.ring(
            BODY,
            21.,
            1.,
            if cv.accessibility.high_contrast {
                p.fg
            } else {
                p.edge
            },
        );

        cv.text(Font::Semibold, 20., 244., 168., p.fg, "Call pulse test");
        if draw_btn(cv, p, CLOSE, "Close", false, false, inp) {
            return self.dismiss_call(snap);
        }
        cv.text(
            Font::Regular,
            14.,
            244.,
            204.,
            p.fg,
            "The watch shows an incoming call. No phone call is made.",
        );
        cv.text(
            Font::Regular,
            13.,
            244.,
            225.,
            p.muted,
            "Pulse sends Stop automatically. These times control commands, not the motor.",
        );

        let stop = stop_session(snap, self.call_queued);
        let busy = self.call_queued || stop.is_some();
        self.call_fields(cv, p, inp, busy);
        let issue = self.call_error();
        let target = snap.watch.link.contact_target();
        let remaining = snap.feedback.cooldown_ms;
        let failed = matches!(self.notice, Notice::Err(_));
        let can_start = target
            .ok()
            .filter(|_| !busy && !failed && remaining == 0 && issue.is_none())
            .map(|w| w.layout_session);
        let active = snap
            .watch
            .link
            .connected()
            .is_some_and(|w| w.call_id.is_some());
        let status = snap.watch.link.connected().map_or("", |w| w.call_status);
        let trace = snap
            .watch
            .link
            .connected()
            .map_or_else(Default::default, |w| w.call_trace);
        let state = if self.call_queued && !active {
            "Start queued"
        } else if !status.is_empty() {
            status
        } else if active {
            "Test in progress"
        } else {
            "Ready"
        };
        let (headline, tone) = match target {
            Err(reason) if !busy => (reason, p.warn),
            _ if state.contains("unconfirmed") || state.contains("not verified") => (state, p.warn),
            _ => (state, p.fg),
        };
        cv.line(244., 346., 766., 346., 1., p.line);
        let line = |y| Rect::new(244., y, 522., 24.);
        cv.text_clip(Font::Semibold, 15., line(357.), tone, headline, false);

        let detail = if let Some(error) = issue {
            error.to_owned()
        } else if !self.call_queued
            && (active || (!failed && remaining == 0 && target.is_ok()))
            && let Some(hint) = result_hint(state)
        {
            hint.into()
        } else if busy {
            "Stop cancels all remaining pulses. Settings are locked during a test.".into()
        } else if failed {
            "Check the error below, then confirm a field with Enter to try again.".into()
        } else if remaining > 0 && target.is_ok() {
            format!("Watch alert cooldown: {remaining} ms remaining.")
        } else if cfg!(feature = "study") {
            "Simulation only. No watch commands are sent.".into()
        } else {
            "A pulse can repeat only after the watch confirms Stop.".into()
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            line(384.),
            if issue.is_some() { p.err } else { p.muted },
            &detail,
            false,
        );
        if trace.any() && issue.is_none() && (!self.call_queued || active) && (!failed || active) {
            // Diagnostics are categories and elapsed ms only. The dismiss
            // operation has no positive reply requirement and is never "OK".
            use crate::call::session_trace::ResultKind;
            for (i, (stage, obs)) in [
                ("Start", trace.start),
                ("End", trace.end),
                ("Idle", trace.idle),
                ("Dismiss", trace.dismiss),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(obs) = obs {
                    let x = 244. + (i % 2) as f32 * 261.;
                    let y = 410. + (i / 2) as f32 * 23.;
                    let color = match obs.result {
                        ResultKind::Matched | ResultKind::Sent => p.fg,
                        ResultKind::Ordered => p.muted,
                        _ => p.warn,
                    };
                    let description = format!("{stage}: {} · {} ms", obs.result.label(), obs.ms);
                    cv.text_clip(
                        Font::Regular,
                        13.,
                        Rect::new(x, y, 260., 22.),
                        color,
                        &description,
                        false,
                    );
                }
            }
        } else if let Notice::Err(error) = &self.notice {
            // Keep the worker's original notice and make room for a second
            // line of error text without moving or hiding the Stop button.
            let n = cv.fitting_bytes(Font::Regular, 13., error, 510., false);
            cv.text_clip(
                Font::Regular,
                13.,
                line(410.),
                p.err,
                error.get(..n).unwrap_or_default(),
                false,
            );
            cv.text_clip(
                Font::Regular,
                13.,
                line(431.),
                p.err,
                error.get(n..).unwrap_or_default().trim_start(),
                false,
            );
        } else if let Err(reason) = target {
            if busy && !active {
                cv.text_clip(Font::Regular, 13., line(410.), p.warn, reason, false);
            }
        } else if issue.is_none() {
            let c = &self.settings.call;
            let pulses = u64::from(c.repeats);
            // 16-bit pulse index and two u32 times fit comfortably in u64.
            let planned =
                pulses * u64::from(c.on_ms) + pulses.saturating_sub(1) * u64::from(c.gap_ms);
            let summary = format!("Planned time: {planned} ms, plus any delay awaiting replies.");
            cv.text_clip(Font::Regular, 13., line(410.), p.muted, &summary, false);
        }
        cv.line(244., 470., 766., 470., 1., p.line);
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(244., 491., 245., 40.),
            p.muted,
            "Close cancels pending pulses.",
            false,
        );
        if let Some(session) = stop {
            if draw_btn(cv, p, STOP, "Stop", false, true, inp) {
                self.call_press = None;
                return UiAction::StopCall(session);
            }
        } else {
            liquid::muted_button(cv, p, STOP, "Stop");
        }

        let pressed = start_hit(
            &mut self.call_press,
            can_start,
            inp,
            self.focus.focused(START),
        );
        if let Some(session) = can_start {
            if draw_btn(cv, p, START, "Start test", true, false, inp)
                && pressed
                && self.active_edit.is_none()
            {
                self.call_queued = true;
                return UiAction::StartCall(session);
            }
        } else {
            liquid::muted_button(cv, p, START, "Start test");
        }
        UiAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(mx: f32, my: f32, down: bool) -> InputState {
        InputState {
            mx,
            my,
            down,
            pressed: down,
            clicked: !down,
            wheel: 0.,
            now: Instant::now(),
        }
    }
    #[test]
    fn start_cannot_cross_cooldown_or_connection_boundary() {
        let mut press = None;
        let down = at(680., 508., true);
        let up = at(680., 508., false);
        for (old, new) in [
            (None, Some(91)),
            (Some(90), Some(91)),
            (Some(90), None),
            (None, None),
        ] {
            assert!(!start_hit(&mut press, old, down, false));
            assert!(!start_hit(&mut press, new, up, false));
        }
        assert!(!start_hit(&mut press, Some(91), down, false));
        assert!(start_hit(&mut press, Some(91), up, false));
        assert!(!start_hit(&mut press, Some(91), up, false));
        assert!(start_hit(&mut press, Some(91), up, true));
        assert!(!start_hit(&mut press, None, up, true));
    }

    #[test]
    fn stopped_pattern_explains_why_and_never_promises_a_follow_up() -> Result<(), &'static str> {
        let detail = result_hint("OK by order. No further pulses.").ok_or("reason")?;
        assert!(detail.contains("could not match"));
        assert!(!detail.contains("next pulse"));
        for headline in [
            "Stop not verified. Check your watch.",
            "Start and Stop not verified.",
        ] {
            let retry = result_hint(headline).ok_or("retry hint")?;
            assert!(retry.contains("Press Stop") && retry.contains("reconnect"));
            assert!(!retry.contains("Check your watch"));
        }
        assert_eq!(result_hint("Stop pending"), None);
        assert_eq!(result_hint("Stop acknowledged"), None);
        Ok(())
    }

    #[test]
    fn cancel_controls_do_not_depend_on_valid_input() {
        assert!(cancel_hit(at(10., 10., false)));
        assert!(cancel_hit(at(531., 510., false)));
        assert!(cancel_hit(at(710., 177., false)));
        assert!(!cancel_hit(at(692., 509., false)));
        assert!(!cancel_hit(at(300., 285., false)));
    }
}
