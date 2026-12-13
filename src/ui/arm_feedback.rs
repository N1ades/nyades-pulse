//! One action, one reading. The highlighted display edge is instruction,
// not a claim that the uncalibrated sensor can identify the labelled edge.
use super::*;
use crate::arm::RestGate;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Signal {
    Offline,
    Ended,
    Stopping,
    Waiting,
    Stale,
    Starting,
    Active,
    Reanchor,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Feedback {
    pub signal: Signal,
    pub tilt: Option<f64>,
    pub code: &'static str,
    pub arrow: bool,
    pub action: &'static str,
    pub first: &'static str,
    pub second: &'static str,
    pub note: &'static str,
}
impl Wizard {
    pub(super) fn feedback(&self, now: Instant) -> Feedback {
        use RestGate::*;
        let (step, cue, _) = self.cue();
        let data = self.progress();
        // poll() precedes sync(). A packet accepted by the latter can be
        // newer than the input timestamp. Use that same monotonic domain.
        let now = self.tick_at.map_or(now, |t| t.max(now));
        let active = self.stage == Stage::Capturing;
        let signal = match self.stage {
            Stage::Capturing if !self.capture.as_ref().is_some_and(|c| c.fresh(now)) => {
                Signal::Stale
            }
            Stage::Capturing if cue == Cue::Retry => Signal::Reanchor,
            Stage::Capturing if cue == Cue::Prepare => Signal::Starting,
            Stage::Capturing => Signal::Active,
            Stage::Starting | Stage::Connecting | Stage::Waiting => Signal::Waiting,
            Stage::Closing => Signal::Stopping,
            Stage::Failed | Stage::Cancelled => Signal::Ended,
            _ => Signal::Offline,
        };
        let tilt = if signal == Signal::Active {
            data.tilt
                .filter(|t| t.is_finite() && (0.0..=180.).contains(t))
        } else {
            None
        };
        let reset = if step == 2 {
            "Face the watch toward you"
        } else {
            "Return to face up"
        };
        let reset_pose = if step == 2 {
            "Keep 12 at the top and the screen upright."
        } else {
            "Hold the screen flat, facing the ceiling."
        };
        let reset_hint = "This step restarts when the watch is still.";
        let (code, action, first, second, note) = if signal == Signal::Stale {
            (
                "D0",
                "Wait for fresh data",
                "There is no current tilt reading.",
                "Do not move to the next step.",
                "If the paired stream is lost, Pulse requests Stop.",
            )
        } else if self.stage == Stage::Closing {
            (
                "",
                "Keep Pulse open",
                "The tilt display is off.",
                "Both sensors must stop before any result.",
                "",
            )
        } else if self.stage == Stage::Cancelled || self.stage == Stage::Failed {
            (
                "",
                "Session ended",
                "No live reading or calibration is active.",
                "Your saved profiles have not changed.",
                "",
            )
        } else if !active {
            (
                "",
                "Start face up",
                "Rest your forearm with the screen facing up.",
                "The top edge is next to the strap above 12.",
                "",
            )
        } else {
            match (cue, data.issue) {
                (Cue::Prepare, why) => {
                    let (code, note) = match (why, data.gate) {
                        (Some(Issue::Position), _) if step == 2 => (
                            "P3",
                            "Start upright this time, not face up. Keep 12 at the top.",
                        ),
                        (Some(Issue::Position), _) => (
                            "P2",
                            "Match the face-up position you used for the first move.",
                        ),
                        (Some(Issue::Still), Gravity) => (
                            "P4",
                            "The watch is shifting. Support your forearm on a steady surface.",
                        ),
                        (Some(Issue::Still), _) => (
                            "P5",
                            "The tilt is still changing. Hold this starting position.",
                        ),
                        _ => (
                            "P1",
                            "Pulse needs a still starting position before it can measure a turn.",
                        ),
                    };
                    let (action, first, second) = match step {
                        2 => (
                            "Face the watch toward you",
                            "Hold it upright, with 12 at the top.",
                            "Steps 1 and 2 accepted. This checks both.",
                        ),
                        1 => (
                            "Return to face up",
                            "Step 1 accepted. Rest the screen face up.",
                            "Next comes the right edge, beside 3.",
                        ),
                        _ => (
                            "Rest your forearm",
                            "Keep the watch face up, like a tray.",
                            "Wait for the cue to lift the top edge.",
                        ),
                    };
                    (code, action, first, second, note)
                }
                (Cue::Still, _) if data.gate == Rotation => (
                    "M0",
                    "Tilt instead of spinning",
                    "The angle has barely changed.",
                    "Raise the highlighted edge if comfortable.",
                    "The gyroscope senses motion, but the display is still at its starting tilt.",
                ),
                (Cue::Turn, _) if self.capture.as_ref().is_some_and(Capture::pause_cue) => (
                    "M3",
                    "Pause when comfortable",
                    "Hold the watch here without turning back.",
                    "Pulse will check the motion once it settles.",
                    "The angle is an estimate, not a target. A still pose ends the turn.",
                ),
                (Cue::Still, _) | (Cue::Turn, _) | (Cue::Hold, Some(Issue::Short)) => {
                    let (act, first, second) = match step {
                        2 => (
                            "Turn the right edge up",
                            "Keep the screen facing you.",
                            "Turn it like a steering wheel so 3 rises.",
                        ),
                        1 => (
                            "Lift the right edge",
                            "Raise the side beside 3 higher than 9.",
                            "Move your forearm, not just your wrist.",
                        ),
                        _ => (
                            "Lift the top edge",
                            "Lift the strap just above 12 o’clock.",
                            "Tilt your forearm. Keep your wrist straight.",
                        ),
                    };
                    if cue == Cue::Hold {
                        (
                            "H6",
                            "Follow the arrow when ready",
                            first,
                            second,
                            "The tilt is small. Move farther only if comfortable, then pause.",
                        )
                    } else if cue == Cue::Still {
                        (
                            "M1",
                            act,
                            first,
                            second,
                            "Move slowly, as if holding a full cup. Pause where comfortable.",
                        )
                    } else {
                        (
                            "M2",
                            act,
                            first,
                            second,
                            "Pause where comfortable. The tilt reading is not a target.",
                        )
                    }
                }
                (Cue::Hold, _) => {
                    let (code, note) = match data.gate {
                        Window => (
                            "H0",
                            "Pulse needs a short, uninterrupted still pose to check this move.",
                        ),
                        Tilt => (
                            "H1",
                            "The tilt is still changing. Let the watch settle in this position.",
                        ),
                        Gravity => (
                            "H2",
                            "The watch is shaking or accelerating. Support your forearm.",
                        ),
                        Rotation => (
                            "H3",
                            "The gyroscope still senses a turn. Keep your forearm still.",
                        ),
                        Noise => (
                            "H4",
                            "The gyroscope picked up spikes. Pulse needs a clean reading.",
                        ),
                        Zero => (
                            "H5",
                            "The resting rate changed. A second still reading will check it.",
                        ),
                        Drift => (
                            "H7",
                            "The reading at rest has changed. Pulse is checking it again.",
                        ),
                        Pause => ("H6", "The watch is partway through this move."),
                    };
                    (
                        code,
                        "Hold this position",
                        "Keep your forearm still without turning back.",
                        "Pulse checks whether this move is usable.",
                        note,
                    )
                }
                (Cue::Retry, why) => {
                    let (code, note) = match (why, data.gate) {
                        (Some(Issue::Batch), _) => (
                            "B02",
                            "One sensor batch was shorter. Only this move needs repeating.",
                        ),
                        (Some(Issue::Bias), Drift | Zero) => (
                            "R7",
                            "The readings at rest changed. Only this step needs repeating.",
                        ),
                        (Some(Issue::Bias), Rotation) => (
                            "R3",
                            "The watch kept reporting rotation at rest. Repeat just this move.",
                        ),
                        (Some(Issue::Bias), Noise) => {
                            ("R4", "Repeated gyro spikes made this move unreliable.")
                        }
                        (Some(Issue::Bias), _) => (
                            "R1",
                            "The start was not steady enough. Rest your arm before moving.",
                        ),
                        (Some(Issue::Axis), _) if step == 1 => (
                            "R2",
                            "The axes were too similar. This time use the right edge beside 3.",
                        ),
                        (Some(Issue::Axis), _) => (
                            "R2",
                            "That turn did not follow one axis. Follow the highlighted edge.",
                        ),
                        (Some(Issue::Long), _) => (
                            "R5",
                            "The watch turned too far to verify. Use a smaller motion next time.",
                        ),
                        (Some(Issue::TooFast), _) => (
                            "R6",
                            "A quick flick is hard to measure. Try one slow, smooth movement.",
                        ),
                        (Some(Issue::NoMotion), _) => {
                            ("R8", "The two sensors did not agree that the watch turned.")
                        }
                        (Some(Issue::Bend), _) => (
                            "R9",
                            "The turn changed direction. Try one smooth sweep without twisting.",
                        ),
                        (Some(Issue::Control | Issue::Tilt), _) => (
                            "R10",
                            "The readings did not agree. Use a slower, steadier motion.",
                        ),
                        _ => ("R11", "The end of the move was not stable enough to use."),
                    };
                    (code, reset, reset_pose, reset_hint, note)
                }
            }
        };
        Feedback {
            signal,
            tilt,
            code,
            arrow: signal == Signal::Active
                && (cue == Cue::Still
                    || (cue == Cue::Turn
                        && !self.capture.as_ref().is_some_and(Capture::pause_cue))
                    || (cue == Cue::Hold && data.issue == Some(Issue::Short))),
            action,
            first,
            second,
            note,
        }
    }
}
pub(super) fn draw_guide(cv: &mut Canvas, p: Paint, step: usize, feedback: Feedback, tone: u32) {
    let area = Rect::new(32., 224., 896., 244.);
    cv.surface(area, p.panel, p.line);
    let muted = theme::legible(p.muted, &[p.panel]);
    let ink = theme::legible(tone, &[p.panel]);
    let active = matches!(
        feedback.signal,
        Signal::Starting | Signal::Active | Signal::Reanchor
    );
    let eyebrow = if active {
        match step {
            2 => "CHECK   /   SCREEN UPRIGHT",
            1 => "SECOND AXIS   /   RIGHT EDGE",
            _ => "FIRST AXIS   /   TOP EDGE",
        }
    } else if feedback.signal == Signal::Waiting {
        "CONNECTING"
    } else if feedback.signal == Signal::Stale {
        "NO CURRENT SAMPLE"
    } else {
        "WRIST GUIDE"
    };
    if matches!(
        feedback.signal,
        Signal::Stale | Signal::Ended | Signal::Stopping
    ) {
        cv.ring(Rect::new(90., 291., 90., 110.), 21., 2., p.line);
        cv.line(120., 346., 150., 346., 2., muted);
    } else {
        dial(
            cv,
            p,
            step,
            feedback.signal == Signal::Active,
            feedback.arrow,
        );
    }
    cv.text(B, 13., 236., 269., ink, eyebrow);
    cv.text_clip(
        B,
        25.,
        Rect::new(231., 292., 387., 44.),
        p.fg,
        feedback.action,
        false,
    );
    cv.text_clip(
        R,
        16.,
        Rect::new(231., 347., 387., 29.),
        p.fg,
        feedback.first,
        false,
    );
    cv.text_clip(
        R,
        16.,
        Rect::new(231., 373., 387., 29.),
        p.fg,
        feedback.second,
        false,
    );
    cv.line(628., 247., 628., 445., 1., p.line);
    live(cv, p, feedback);
}
// A static *instruction*, explicitly separate from the measured quantity.
// Strap at 12 and 6. The third move turns in-plane, not around the wrist.
fn dial(cv: &mut Canvas, p: Paint, step: usize, turn: bool, arrow: bool) {
    let x = 131.;
    let y = 346.;
    let ink = theme::legible(p.accent, &[p.panel]);
    let face = theme::blend(p.panel, p.fg, 0.045);
    let line = theme::blend(p.panel, p.fg, 0.61);
    let strap = theme::blend(p.panel, p.fg, 0.15);
    cv.rounded(Rect::new(x - 28., y - 91., 56., 182.), 12., strap, 255);
    let r = Rect::new(x - 49., y - 58., 98., 116.);
    cv.rounded(r, 22., face, 255);
    cv.ring(r, 22., 2., line);
    cv.rounded(Rect::new(x + 50., y - 21., 5., 16.), 2., line, 255);
    for (dx, dy, label) in [
        (0., -37., "12"),
        (31., 0., "3"),
        (0., 37., "6"),
        (-31., 0., "9"),
    ] {
        let hi = if step == 0 || (!turn && step == 2) {
            label == "12"
        } else {
            label == "3"
        };
        cv.text_clip(
            B,
            if hi { 20. } else { 14. },
            Rect::new(x + dx - 18., y + dy - 14., 36., 28.),
            if hi { ink } else { p.muted },
            label,
            true,
        );
    }
    cv.line(x, y, x - 13., y - 11., 2., line);
    cv.line(x, y, x + 14., y - 14., 1.8, line);
    cv.dot(x, y, 3.8, ink);
    if step == 0 || (!turn && step == 2) {
        cv.rounded(Rect::new(x - 27., y - 60., 54., 5.), 2.5, ink, 255);
    } else {
        cv.rounded(Rect::new(x + 46., y - 31., 5., 62.), 2.5, ink, 255);
    }
    if !arrow {
        return;
    }
    let (a, b) = if step == 0 {
        (x - 67., y + 15.)
    } else {
        (x + 68., y + 15.)
    };
    if step == 2 {
        let at = |i: usize| {
            let t = 1.25 * i as f32 / 32.;
            (x + 72. * t.cos(), y - 84. * t.sin())
        };
        for i in 0..32 {
            let (a, b) = at(i);
            let (c, d) = at(i + 1);
            cv.line(a, b, c, d, 3., ink);
        }
        let (e, f) = at(32);
        cv.line(e, f, e + 12., f - 5., 3., ink);
        cv.line(e, f, e + 5., f + 12., 3., ink);
    } else {
        cv.line(a, b, a, b - 62., 3., ink);
        for sign in [-1., 1.] {
            cv.line(a, b - 62., a + sign * 9., b - 52., 3., ink);
        }
    }
}
// Neutral protractor, not a percent ring. No filled sector, target mark,
// fabricated orientation, time interpolation or synthetic easing.
fn live(cv: &mut Canvas, p: Paint, v: Feedback) {
    let x = 778.;
    let y = 370.;
    let muted = theme::legible(p.muted, &[p.panel]);
    let ink = theme::legible(p.accent, &[p.panel]);
    let (title, footer) = match v.signal {
        Signal::Stale => ("No live data", "Reading unavailable"),
        Signal::Offline | Signal::Ended => ("Tilt from start", "No active measurement"),
        Signal::Stopping => ("Tilt from start", "Stopping both sensors"),
        Signal::Waiting => ("Tilt from start", "Waiting for sensor data"),
        Signal::Reanchor => ("Tilt from start", "Waiting for a new start"),
        Signal::Starting => ("Tilt from start", "Starting pose not set"),
        Signal::Active if v.tilt.is_none() => ("No clear tilt", "No direction detected"),
        Signal::Active => ("Live tilt", "Estimated from the start"),
    };
    cv.text_clip(B, 16., Rect::new(637., 240., 282., 32.), p.fg, title, true);
    let at = |d: f32, r: f32| {
        let t = d.to_radians();
        (x - r * t.cos(), y - r * t.sin())
    };
    let strip = theme::blend(p.panel, p.fg, 0.24);
    for i in 0..72 {
        let (a, b) = at(i as f32 * 2.5, 87.);
        let (c, d) = at((i + 1) as f32 * 2.5, 87.);
        cv.line(a, b, c, d, 1.5, strip);
    }
    for i in 0..=12 {
        let (a, b) = at(i as f32 * 15., 87.);
        let (c, d) = at(i as f32 * 15., if i % 3 == 0 { 78. } else { 83. });
        cv.line(a, b, c, d, 1.5, strip);
    }
    let val = if let Some(d) = v.tilt {
        let (a, b) = at(d as f32, 85.);
        cv.line(x, y, x - 86., y, 1.3, strip);
        cv.line(x, y, a, b, 3.3, ink);
        cv.dot(x, y, 5., ink);
        cv.dot(a, b, 6., ink);
        format!("≈{d:.0}°")
    } else {
        "—".to_string()
    };
    cv.text_clip(
        B,
        27.,
        Rect::new(638., 378., 280., 36.),
        if v.tilt.is_some() { ink } else { muted },
        &val,
        true,
    );
    cv.text_clip(
        R,
        14.,
        Rect::new(636., 418., 284., 27.),
        muted,
        footer,
        true,
    );
}
