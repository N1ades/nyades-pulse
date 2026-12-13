//! Manual, focused calibration only. This code only consumes local motion
//! pairs. A positive fit never constructs a pose, tracker, or network writer.
use super::*;
use crate::arm::profile::{Side, TowardHand, Wear};
use crate::{
    arm::{Capture, Issue, Phase as Cue, Progress, Report},
    watch::arm_api::{ArmPhase, ArmRequest, StopDetail},
};
use Font::{Regular as R, Semibold as B};

pub(super) const OPEN: Rect = Rect::new(694., 606., 234., 38.);
const BACK: Rect = Rect::new(32., 606., 168., 38.);
const SAVE: Rect = Rect::new(706., 606., 194., 38.);
const START: Rect = Rect::new(706., 522., 194., 50.);
const RETRY: Rect = Rect::new(716., 606., 184., 38.);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    #[default]
    Ready,
    Connecting,
    Starting,
    Waiting,
    Capturing,
    Closing,
    Complete,
    Failed,
    Cancelled,
    Unverified,
}
#[derive(Default)]
pub(crate) struct Wizard {
    pub(super) open: bool,
    // Only the explicit viewer button may request a hand-off. These keys
    // are local session/stream generations, never a device address.
    switching: Option<(u64, u64)>,
    entry_press: Option<(u64, u64)>,
    press: Option<u64>,
    step_press: Option<(u64, usize)>,
    pending: Option<u64>,
    reader: Option<ArmRequest>,
    capture: Option<Capture>,
    stage: Stage,
    problem: Option<&'static str>,
    stop_detail: Option<StopDetail>,
    stop_source: Option<&'static str>,
    pending_report: Option<Report>,
    timing: crate::arm::Timing,
    export: Export,
    owner: u64,
    owner_link: u64,
}
impl Wizard {
    pub(super) fn dirty(&self) -> bool {
        self.reader.is_some() || self.pending.is_some()
    }
    fn target(&self, snap: &AppSnapshot) -> Result<u64, &'static str> {
        if self.dirty() {
            return Err("Closing the previous session.");
        }
        let w = snap.watch.link.contact_target()?;
        if self.stage == Stage::Unverified {
            return Err("Check the watch and reconnect before starting another sensor stream.");
        }
        if w.motion_link == 0 || !w.motion.can_start() {
            return Err("The sensors are busy or not verified. Check the connection.");
        }
        Ok(w.layout_session)
    }
    fn headline(&self) -> &'static str {
        match self.stage {
            Stage::Ready => "Ready to calibrate",
            Stage::Connecting => "Checking motion sensors",
            Stage::Starting => "Starting both sensors",
            Stage::Waiting => "Waiting for paired samples",

            Stage::Capturing => {
                let (_, phase, _) = self.cue();
                let info = self.progress();
                match (phase, info.issue) {
                    (Cue::Prepare, Some(Issue::Still)) => "Steady the starting pose",
                    (Cue::Prepare, Some(Issue::Position)) => "Match the starting pose",
                    (Cue::Prepare, _) => "Set the starting position",
                    (Cue::Still, _) => "Ready to turn",
                    (Cue::Turn, Some(Issue::Axis)) => "Check the direction",
                    (Cue::Turn, Some(Issue::NoMotion)) => "No clear turn yet",
                    (Cue::Turn, _) => "Turn in one smooth arc",
                    (Cue::Hold, Some(Issue::Short)) => "Paused partway",
                    (Cue::Hold, _) => "Pause while it settles",
                    (Cue::Retry, Some(Issue::NoMotion)) => "No clear rotation",
                    (Cue::Retry, Some(Issue::Long)) => "Use a gentler arc",
                    (Cue::Retry, Some(Issue::Short)) => "Try a broader motion",
                    (Cue::Retry, Some(Issue::TooFast)) => "Turn was too fast",
                    (Cue::Retry, Some(Issue::Bend)) => "Direction changed",
                    (Cue::Retry, Some(Issue::Axis)) => "Check the rotation axis",
                    (Cue::Retry, Some(Issue::Tilt)) => "Try a steadier turn",
                    (Cue::Retry, Some(Issue::Control)) => "Try a slower sweep",
                    (Cue::Retry, Some(Issue::Bias)) => "Unsteady start",
                    (Cue::Retry, _) => "Unsteady finish",
                }
            }
            Stage::Closing => "Stopping both sensors",
            Stage::Complete if self.pending_report.is_some_and(|r| !r.has_case_axes()) => {
                "Sensor fit only"
            }
            Stage::Complete => "Three turns checked",
            Stage::Failed => "Calibration incomplete",
            Stage::Cancelled => "Calibration cancelled",
            Stage::Unverified => "Stop not verified",
        }
    }

    fn progress(&self) -> Progress {
        self.capture
            .as_ref()
            .map_or_else(Default::default, Capture::progress)
    }
    fn guide_line(&self) -> String {
        let (step, stage, _) = self.cue();
        let info = self.progress();

        let start = if step == 2 { "12 on top" } else { "face up" };
        match (stage, info.issue) {
            (Cue::Prepare, _) if step == 2 => {
                "Face the screen toward you, upright with 12 at the top. Pause.".into()
            }
            (Cue::Prepare, _) if step == 1 => {
                "Bring the screen back to face up. Pause until Ready.".into()
            }
            (Cue::Prepare, _) => {
                "Rest your forearm with the screen facing up. Wait for Ready.".into()
            }
            (Cue::Still, _) if step == 2 => {
                "Keep the screen facing you. Turn the 3 side upward, then pause.".into()
            }
            (Cue::Still, _) if step == 1 => {
                "This time lift the 3 side with your whole arm. Pause where comfortable.".into()
            }
            (Cue::Still, _) => {
                "Lift the 12 side in a broad, easy tilt. Pause where comfortable.".into()
            }
            (Cue::Turn, _) if step == 2 => {
                "Keep the screen facing you. Pause at a comfortable point.".into()
            }
            (Cue::Turn, _) => {
                "Pause anywhere comfortable. No need to hit a mark or turn back.".into()
            }
            (Cue::Hold, Some(Issue::Short)) => {
                "Pause if you need to. Follow the arrow when you're ready.".into()
            }
            (Cue::Hold, _) => "Rest your arm here while Pulse checks the movement.".into(),
            (Cue::Retry, Some(Issue::Short)) => {
                format!("Return to {start} and pause. Try a wider sweep if comfortable.")
            }
            (Cue::Retry, Some(Issue::Long)) => {
                format!("Return to {start} and pause. Stop earlier in the next sweep.")
            }
            (Cue::Retry, Some(Issue::TooFast)) => {
                format!("Return to {start} and pause. Use a slow, smooth movement.")
            }
            (Cue::Retry, Some(Issue::Bias | Issue::NoMotion)) => {
                format!("Return to {start} and rest your forearm. Wait for Ready.")
            }
            (Cue::Retry, Some(Issue::Control | Issue::Tilt)) => {
                format!("Return to {start} and pause. Try a slower sweep, like holding a full cup.")
            }
            (Cue::Retry, Some(Issue::Axis)) if step == 2 => {
                "Set 12 on top again. Keep the screen facing you as you rotate it.".into()
            }
            (Cue::Retry, Some(Issue::Axis)) if step == 1 => {
                "Return to face up and pause. Lift the 3 side this time, not the 12.".into()
            }
            (Cue::Retry, Some(Issue::Bend | Issue::Axis)) => {
                format!("Return to {start} and pause. Move one way without twisting.")
            }
            (Cue::Retry, _) => format!("Return to {start} and pause. Keep still at both ends."),
        }
    }
    fn cue(&self) -> (usize, Cue, u64) {
        self.capture
            .as_ref()
            .map_or((0, Cue::Prepare, 3000), Capture::cue)
    }
    fn end(&mut self, phase: Stage, problem: Option<&'static str>) {
        self.export = Default::default();
        self.pending = None;
        self.step_press = None;
        self.reader = None;
        self.capture = None;
        self.press = None;
        if phase != Stage::Complete {
            self.pending_report = None;
        }
        self.stage = phase;
        self.problem = problem;
    }
    pub(super) fn note_stop(&mut self, reason: &'static str) {
        if self.reader.is_some() && self.stage != Stage::Closing {
            self.stop_source.get_or_insert(reason);
        }
    }
    pub(super) fn cancel(&mut self) {
        self.note_stop("The viewer closed or was interrupted.");
        self.export.armed = false;
        self.switching = None;
        self.entry_press = None;
        self.step_press = None;
        self.press = None;
        if self.pending.take().is_some() {
            self.stage = Stage::Cancelled;
        }
        if let Some(r) = &self.reader {
            r.stop();
            self.pending_report = None;
            if self.stage != Stage::Closing {
                self.problem = None;
            }
            self.stage = Stage::Closing;
        }
        self.capture = None;
    }
    pub(crate) fn tick(&mut self, now: Instant, session: Option<u64>) {
        if self.owner != 0 && Some(self.owner) != session {
            if self.dirty() {
                // A failed terminal read and a disconnect may be delivered
                // together. Retain the old owner's inert diagnosis, never
                // its reader, a pending fit or its authority to Start.
                let terminal = self
                    .reader
                    .as_ref()
                    .map(|r| r.view(now))
                    .filter(|v| v.session == self.owner && v.phase == ArmPhase::Unverified);
                self.note_stop("The connection changed.");
                self.cancel();
                self.stop_detail = terminal.map(|v| v.stop_detail);
                let why = self
                    .stop_detail
                    .map(|d| d.cause())
                    .unwrap_or("Connection changed. Check the watch before starting again.");
                self.end(Stage::Unverified, Some(why));
            } else if self.stage == Stage::Complete {
                self.end(Stage::Ready, None);
            }
            // Never forget the unverified generation on a transient offline
            // snapshot: a stale ready frame for that same owner is still unsafe.
            if self.stage != Stage::Unverified {
                self.owner = 0;
            }
            self.timing = Default::default();
            return;
        }
        let Some(r) = self.reader.as_ref() else {
            return;
        };
        r.mark_foreground(now);
        let v = r.view(now);
        if v.session != self.owner {
            self.end(
                Stage::Unverified,
                Some("The sensor session changed. Check the watch."),
            );
            return;
        }
        match v.phase {
            ArmPhase::Unavailable => {
                if self.stage == Stage::Closing && self.problem.is_none() {
                    self.end(Stage::Cancelled, None);
                } else {
                    self.end(Stage::Failed, Some(v.note));
                }
            }
            ArmPhase::Unverified => {
                self.stop_detail = Some(v.stop_detail);
                self.end(Stage::Unverified, Some(v.stop_detail.cause()));
            }
            ArmPhase::Stopped => {
                if self.pending_report.is_some()
                    && v.clean_stop
                    && self.problem.is_none()
                    && v.stop_ack == [true, true]
                    && v.start_ack == [true, true]
                {
                    self.end(Stage::Complete, None);
                } else if let Some(e) = self.problem {
                    self.end(Stage::Failed, Some(e));
                } else if self.pending_report.is_some() {
                    self.end(
                        Stage::Failed,
                        Some(if v.note.is_empty() {
                            "The stream changed before Stop."
                        } else {
                            v.note
                        }),
                    );
                } else if self.stage == Stage::Closing {
                    self.end(Stage::Cancelled, None);
                } else {
                    self.end(Stage::Failed, Some(v.note));
                }
            }
            ArmPhase::Stopping | ArmPhase::Tail => {
                if self.stage != Stage::Closing {
                    self.problem = Some(
                        if v.note.is_empty() || v.note == "Closing the current sensor request." {
                            "The sensor session ended before all three turns were checked."
                        } else {
                            v.note
                        },
                    );
                }
                self.capture = None;
                self.stage = Stage::Closing;
            }
            ArmPhase::Queued | ArmPhase::Catalogue => self.stage = Stage::Connecting,
            ArmPhase::Starting => self.stage = Stage::Starting,
            ArmPhase::Waiting => self.stage = Stage::Waiting,
            ArmPhase::Streaming => {
                let Some(trial) = self.capture.as_mut() else {
                    r.stop();
                    return;
                };
                let rows = r.drain(now);
                self.stage = Stage::Capturing;
                let result = if v.gaps != 0 || v.start_ack != [true, true] {
                    Err("The paired stream had a gap. Start a new calibration.")
                } else {
                    trial.ingest(now, &rows)
                };
                self.timing = trial.timing();
                match result {
                    Ok(None) => return,
                    Ok(Some(report)) => {
                        self.stop_source = Some("The three turns ended.");
                        self.pending_report = Some(report);
                    }
                    Err(message) => {
                        self.stop_source = Some(message);
                        self.problem = Some(message);
                    }
                }
                self.capture = None;
                r.stop();
                self.stage = Stage::Closing;
            }
        }
    }
    fn instruction(&self, ready: Result<u64, &'static str>) -> String {
        match self.stage {
            Stage::Ready => ready
                .err()
                .unwrap_or("Start face up. Wait for Ready, make one easy tilt, then pause.")
                .into(),
            Stage::Connecting => "Reading this watch's sensor list. Keep the app in focus.".into(),
            Stage::Starting => {
                "Waiting for the accelerometer and gyroscope to confirm Start.".into()
            }
            Stage::Waiting => "Keep the watch face up and wait for Ready.".into(),
            Stage::Capturing => self.guide_line(),
            Stage::Closing => "Checking both Stop replies before showing a result.".into(),
            Stage::Complete if self.pending_report.is_some_and(|r| !r.has_case_axes()) => {
                "Both stops confirmed. Case orientation unknown. No wrist tracking.".into()
            }
            Stage::Complete => format!(
                "Largest fit error: {:.2}°. Both stops confirmed. No tracking output.",
                self.pending_report.map_or(0., |r| r.max_error)
            ),
            Stage::Failed | Stage::Unverified => self
                .problem
                .unwrap_or("The sensors stopped. No result was kept.")
                .into(),
            Stage::Cancelled => "No result was kept. Starting again requires a new action.".into(),
        }
    }
    pub(super) fn switching(&self) -> bool {
        self.switching.is_some()
    }
    fn show(&mut self) {
        self.timing = Default::default();
        self.open = true;
        self.press = None;
        self.entry_press = None;
        if !matches!(self.stage, Stage::Unverified | Stage::Complete) {
            self.end(Stage::Ready, None);
        }
    }

    pub(super) fn fresh_connection(&mut self, snap: &AppSnapshot) {
        use crate::watch::contact_gate::ContactDevice;
        if self.stage != Stage::Unverified || self.dirty() {
            return;
        }
        if snap.watch.link.connected().is_some_and(|w| {
            w.layout_session != 0
                && w.layout_session != self.owner
                && w.motion_link > self.owner_link
                && w.contact_device == ContactDevice::CurrentD3
        }) {
            // A new connection does not confirm the previous Stop. Remove
            // the stale warning only. No stream is started and no fit survives.
            self.end(Stage::Ready, None);
            self.owner = 0;
            self.stop_detail = None;
            self.owner_link = 0;
            self.stop_source = None;
        }
    }

    pub(super) fn sync_viewer(&mut self, snap: &AppSnapshot, closed: bool) {
        use crate::watch::acc_api::Phase;
        let Some((session, serial)) = self.switching else {
            return;
        };
        let Some(w) = snap
            .watch
            .link
            .connected()
            .filter(|w| w.layout_session == session && w.motion.serial == serial)
        else {
            self.switching = None;
            return;
        };
        // Lease completion and final snapshot publication are separate.
        // Live -> Stopping -> Tail -> Stopped is the only success path from
        // a running viewer. Tail (ACK) alone does not pass its quiet window.
        match w.motion.phase {
            Phase::Live | Phase::Stopping | Phase::Tail => {}
            Phase::Stopped if !closed => {}
            Phase::Stopped => {
                self.switching = None;
                self.show();
            }
            _ => self.switching = None,
        }
    }

    pub(super) fn entry(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        inp: InputState,
        keyboard: bool,
        snap: &AppSnapshot,
        viewer: Option<&crate::watch::acc_api::Request>,
    ) {
        use crate::watch::acc_api::Phase;
        let watch = snap.watch.link.connected();
        let launch = if self.dirty() || self.switching() {
            None
        } else if let Some(req) = viewer {
            watch
                .filter(|w| {
                    w.layout_session == req.session
                        && w.motion.serial == req.serial
                        && w.motion.phase == Phase::Live
                        && w.motion.axes.is_some()
                        && !req.cancelled()
                })
                .map(|_| (req.session, req.serial))
        } else {
            watch
                .is_none_or(|w| !w.motion.active())
                .then_some((watch.map_or(0, |w| w.layout_session), 0))
        };
        if inp.pressed {
            self.entry_press = launch.filter(|_| OPEN.contains(inp.mx, inp.my));
        } else if self.entry_press != launch {
            self.entry_press = None;
        }
        let hit = keyboard || self.entry_press == launch;
        if !inp.down || inp.clicked {
            self.entry_press = None;
        }
        let Some(token) = launch else {
            liquid::muted_button(
                cv,
                p,
                OPEN,
                if self.switching() {
                    "Stopping accelerometer"
                } else {
                    "Wrist calibration"
                },
            );
            return;
        };
        if draw_btn(cv, p, OPEN, "Wrist calibration", false, false, inp) && hit {
            if let Some(req) = viewer {
                self.switching = Some(token);
                req.cancel();
            } else {
                self.show();
            }
        }
    }
    fn draw(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
        keyboard: bool,
        key_save: bool,
        key_retry: bool,
    ) -> UiAction {
        use Stage::*;
        let ready = self.target(snap);
        let state_color = match self.stage {
            Capturing if self.cue().1 == Cue::Retry => p.warn,
            Capturing if self.cue().1 == Cue::Still => p.ok,
            Complete => p.ok,
            Failed | Unverified => p.warn,
            _ => p.accent,
        };
        cv.surface(Rect::new(32., 113., 896., 96.), p.panel, p.line);
        cv.text(B, 21., 58., 129., p.fg, "Wrist calibration");
        let caption = match self.stage {
            Complete => {
                "Both Stop replies were verified. Saving is optional. No raw samples, identifiers or pose are included."
            }
            Unverified => {
                "Check the watch. Go to Connection and reconnect before any new test. No result was saved."
            }
            _ => {
                "Move slowly, as if holding a full cup. Pause where comfortable. No exact angle needed."
            }
        };
        cv.text(R, 14., 58., 166., p.muted, caption);
        draw_status_pill(
            cv,
            p,
            Rect::new(703., 130., 196., 26.),
            p.accent,
            "Local check only",
        );

        let (step, cue, ms) = self.cue();
        let progress = self.progress();
        let running = self.stage == Capturing;
        let verified = self.pending_report.filter(|_| {
            self.stage == Complete
                && self.owner != 0
                && !self.dirty()
                && snap
                    .watch
                    .link
                    .connected()
                    .is_some_and(|w| w.layout_session == self.owner)
        });
        if let Some(report) = verified {
            self.export.draw(cv, p, inp, key_save, report);
        } else if self.stage == Unverified {
            draw_stop_result(cv, p, self.stop_detail);
        } else {
            for (i, (heading, source, dest)) in [
                ("Lift the 12 side", "Face up", "Raise 12"),
                ("Lift the 3 side", "Face up", "Raise 3"),
                ("Rotate the face", "12 at top", "Turn 3 upward"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 32. + i as f32 * 304.;
                let tile = Rect::new(x, 224., 288., 244.);
                let active = running && i == step;
                let done = self.stage == Complete || running && i < step;
                let color = if active && matches!(cue, Cue::Retry | Cue::Still) {
                    state_color
                } else if done {
                    p.ok
                } else if active {
                    p.accent
                } else {
                    p.muted
                };
                cv.surface(tile, p.panel, p.line);
                if active {
                    cv.ring(tile, 18., 2., color);
                }
                cv.dot(x + 32., 256., 14., theme::blend(p.panel, color, 0.22));
                cv.text_clip(
                    B,
                    14.,
                    Rect::new(x + 15., 240., 34., 32.),
                    color,
                    &(i + 1).to_string(),
                    true,
                );
                cv.text(B, 17., x + 58., 244., p.fg, heading);
                let take_start = active && matches!(cue, Cue::Prepare | Cue::Retry);
                let take_end = active && !take_start;
                miniature(cv, p, x + 72., 334., if i == 2 { 1 } else { 0 }, take_start);
                miniature(cv, p, x + 216., 334., 3 + i as u8, take_end);
                cv.line(x + 129., 334., x + 159., 334., 2., color);
                for a in [-1., 1.] {
                    cv.line(x + 151., 334. + a * 7., x + 159., 334., 2., color);
                }
                for (dx, text, highlight) in [(0., source, take_start), (144., dest, take_end)] {
                    cv.text_clip(
                        B,
                        14.,
                        Rect::new(x + dx + 4., 382., 136., 30.),
                        if highlight { p.accent } else { p.fg },
                        text,
                        true,
                    );
                }
                cv.line(x + 20., 417., x + 268., 417., 1., p.line);

                let note =
                    if done {
                        progress.done.get(i).copied().flatten().map_or_else(
                            || "Recorded".to_string(),
                            |d| format!("Observed  ≈{d:.0}°"),
                        )
                    } else if active {
                        match cue {
                            Cue::Prepare => "Hold the starting pose",
                            Cue::Still => "Steady · move when ready",
                            Cue::Turn => "One smooth arc",
                            Cue::Hold if progress.issue == Some(Issue::Short) => "Pause recorded",
                            Cue::Hold => "Checking the pause",
                            Cue::Retry => "Return and pause to try again",
                        }
                        .into()
                    } else if i == 2 {
                        "Independent check".into()
                    } else {
                        "Pause where comfortable".into()
                    };
                cv.text_clip(
                    R,
                    13.,
                    Rect::new(x + 6., 423., 276., 32.),
                    color,
                    &note,
                    true,
                );
            }
        }
        cv.surface(Rect::new(32., 485., 896., 110.), p.panel, p.line);
        cv.dot(62., 519., 4., state_color);
        cv.text(
            B,
            20.,
            78.,
            504.,
            p.fg,
            if self.stage == Ready && ready.is_err() {
                "Calibration unavailable"
            } else {
                self.headline()
            },
        );

        if running {
            // This is a phase indicator, not a target angle or a timer.
            let prefix = match cue {
                Cue::Retry => "Return to start",
                Cue::Still => "Start steady",
                Cue::Turn => "In motion",
                Cue::Hold if progress.issue == Some(Issue::Short) => "Paused",
                Cue::Hold => "Checking rest",
                Cue::Prepare => "Settle",
            };
            cv.text_clip(
                B,
                16.,
                Rect::new(423., 500., 257., 37.),
                state_color,
                &format!("{} of 3   ·   {prefix}", step + 1),
                true,
            );
            let active = match cue {
                Cue::Still | Cue::Turn => 1,
                Cue::Hold => 2,
                _ => 0,
            };
            for i in 0..3 {
                let (ink, a) = if i == active {
                    (state_color, 220)
                } else if i < active {
                    (p.ok, 160)
                } else {
                    (p.edge, 115)
                };
                cv.rounded(Rect::new(59. + i as f32 * 206., 574., 197., 5.), 2., ink, a);
            }
        }
        cv.text_clip(
            R,
            14.,
            Rect::new(53., 537., 637., 32.),
            p.muted,
            &self.instruction(ready),
            false,
        );
        if draw_btn(cv, p, BACK, "Back to viewer", false, false, inp) {
            self.note_stop("You returned to the viewer.");
            self.cancel();
            self.open = false;
            self.timing = Default::default();
            return UiAction::None;
        }
        if verified.is_some() { /* footer belongs to Export */
        } else if self.stage == Unverified {
            let context = self
                .stop_detail
                .map(|d| d.trigger)
                .filter(|s| !s.is_empty() && *s != "Requested stop.")
                .or(self.stop_source)
                .unwrap_or("Sensor session interrupted.");
            cv.text_clip(
                R,
                14.,
                Rect::new(213., 606., 710., 38.),
                p.muted,
                context,
                false,
            );
        } else if running {
            let label = if ms <= 10_000 {
                format!(
                    "Stopping in {} s without a step or manual reset.",
                    ms.div_ceil(1000)
                )
            } else {
                "Stay in Pulse. Stops after 60 s without a step or reset.".to_string()
            };
            cv.text_clip(
                R,
                14.,
                Rect::new(213., 606., 496., 38.),
                if ms <= 10_000 { p.warn } else { p.muted },
                &label,
                false,
            );
            let token = Some((self.owner, step));
            if inp.pressed {
                self.step_press = token.filter(|_| RETRY.contains(inp.mx, inp.my));
            } else if self.step_press != token {
                self.step_press = None;
            }
            let was_down = self.step_press == token;
            if !inp.down || inp.clicked {
                self.step_press = None;
            }
            let label = format!("Reset step {}", step + 1);
            if draw_btn(cv, p, RETRY, &label, cue == Cue::Retry, false, inp)
                && (key_retry || was_down)
                && let Some(reader) = &self.reader
                && reader.view(inp.now).session == self.owner
                && let Some(c) = self.capture.as_mut()
            {
                c.retry(step);
            }
        } else if self.stage == Failed && self.timing.batches != 0 {
            for (i, line) in self.timing.lines().iter().enumerate() {
                cv.text_clip(
                    R,
                    13.,
                    Rect::new(215., 601. + 23. * i as f32, 715., 23.),
                    p.muted,
                    line,
                    false,
                );
            }
        } else {
            cv.text(
                R,
                14.,
                228.,
                617.,
                p.muted,
                "No VR output or recording. Leaving this page or switching apps requests Stop.",
            );
        }
        let target = ready.ok();
        if inp.pressed {
            self.press = target.filter(|_| START.contains(inp.mx, inp.my));
        } else if self.press != target {
            self.press = None;
        }
        let hit = target.is_some() && (keyboard || self.press == target);
        if !inp.down || inp.clicked {
            self.press = None;
        }
        if self.stage == Closing {
            liquid::muted_button(cv, p, START, "Stopping");
        } else if self.dirty() {
            if draw_btn(cv, p, START, "Stop", false, true, inp) {
                self.note_stop("You selected Stop.");
                self.cancel();
            }
        } else if let Some(session) = target {
            if draw_btn(
                cv,
                p,
                START,
                if self.stage == Complete {
                    "Run again"
                } else {
                    "Start calibration"
                },
                self.stage != Complete,
                false,
                inp,
            ) && hit
            {
                self.export = Default::default();
                self.press = None;
                self.pending = Some(session);
                self.stop_detail = None;
                self.stop_source = None;
                self.owner = session;
                self.owner_link = snap.watch.link.connected().map_or(0, |w| w.motion_link);
                self.pending_report = None;
                self.problem = None;
                self.stage = Connecting;
                self.timing = Default::default();
                return UiAction::CalibrateArm(session);
            }
        } else {
            liquid::muted_button(cv, p, START, "Start calibration");
        }
        UiAction::None
    }
}

fn draw_stop_result(cv: &mut Canvas, p: Paint, report: Option<StopDetail>) {
    for (i, name) in ["Accelerometer", "Gyroscope"].into_iter().enumerate() {
        let x = 32. + 454. * i as f32;
        cv.surface(Rect::new(x, 224., 442., 244.), p.panel, p.line);
        cv.text(B, 18., x + 24., 244., p.fg, name);
        let Some(detail) = report else {
            cv.text(
                R,
                15.,
                x + 24.,
                304.,
                p.muted,
                "No reply information on this connection.",
            );
            continue;
        };
        let lane = detail.sensors[i];
        let status = if !lane.required {
            "Start was not sent".to_string()
        } else if !lane.tried {
            "Stop was not sent".into()
        } else if !lane.written {
            "Stop write not confirmed".into()
        } else if let Some(c) = lane.code {
            format!("Stop reply: {c} in {} ms", lane.elapsed_ms)
        } else if detail.timed_out {
            format!("Not verified by {} ms", lane.elapsed_ms)
        } else {
            "Stop sent. Reply unknown.".into()
        };
        cv.text_clip(
            B,
            16.,
            Rect::new(x + 19., 278., 400., 30.),
            if lane.code == Some(200) { p.fg } else { p.warn },
            &status,
            false,
        );
        cv.line(x + 24., 320., x + 418., 320., 1., p.line);
        if !lane.required {
            continue;
        }
        let after = if lane.after_ack > 0 {
            format!("{}  (last +{} ms)", lane.after_ack, lane.last_after_ms)
        } else {
            "0".to_string()
        };
        for (row, (key, value)) in [
            ("Batches while stopping", lane.before_ack.to_string()),
            ("After this sensor replied OK", after),
            ("After both replied OK", lane.in_tail.to_string()),
            (
                "Duplicate Stop / late Start",
                format!("{} / {}", lane.duplicates, lane.late_starts),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 335. + 30. * row as f32;
            cv.text(R, 14., x + 24., y, p.muted, key);
            let ink = if (row == 1 && lane.after_ack != 0)
                || (row == 2 && lane.in_tail != 0)
                || (row == 3 && lane.duplicates != 0)
            {
                p.warn
            } else {
                p.fg
            };
            cv.text_clip(
                B,
                14.,
                Rect::new(x + 249., y - 3., 175., 24.),
                ink,
                &value,
                false,
            );
        }
    }
}

#[derive(Default)]
struct Export {
    side: Option<Side>,
    edge: Option<TowardHand>,
    saved: Option<String>,
    error: Option<&'static str>,
    armed: bool,
}
impl Export {
    fn wear(&self) -> Result<Option<Wear>, &'static str> {
        match (self.side, self.edge) {
            (Some(side), Some(toward_hand)) => Ok(Some(Wear { side, toward_hand })),
            (None, None) => Ok(None),
            (None, _) => Err("Choose your wrist or clear the selected edge."),
            (_, None) => Err("Choose the edge closest to your fingers or clear your wrist."),
        }
    }
    fn draw(&mut self, cv: &mut Canvas, p: Paint, inp: InputState, keyboard: bool, report: Report) {
        cv.surface(Rect::new(32., 224., 378., 244.), p.panel, p.line);
        cv.text(B, 18., 56., 244., p.fg, "Fit errors");
        for (i, label) in [
            "1   Raise the 12 edge",
            "2   Raise the 3 edge",
            "3   Independent check",
        ]
        .iter()
        .enumerate()
        {
            let y = 287. + i as f32 * 41.;
            cv.text(R, 15., 56., y, p.fg, label);
            cv.text(
                B,
                15.,
                301.,
                y,
                p.accent,
                &format!("{:.2}°", report.errors_deg()[i]),
            );
        }
        cv.line(54., 410., 388., 410., 1., p.line);
        cv.text(
            R,
            14.,
            56.,
            427.,
            p.muted,
            if report.has_case_axes() {
                "Case axes estimated"
            } else {
                "Case axes not established"
            },
        );
        cv.surface(Rect::new(426., 224., 502., 244.), p.panel, p.line);

        let have_case = report.has_case_axes();
        let locked = self.saved.is_some();
        if !have_case {
            self.side = None;
            self.edge = None;
            cv.text(B, 18., 450., 244., p.fg, "Sensor calibration only");
            for (i, line) in [
                "The third movement agreed with the two sensor axes.",
                "It did not confirm the watch face orientation.",
                "A saved profile will not include a wrist or strap position.",
                "It cannot provide a tracking pose.",
            ]
            .into_iter()
            .enumerate()
            {
                cv.text_clip(
                    R,
                    15.,
                    Rect::new(445., 280. + i as f32 * 36., 457., 31.),
                    p.muted,
                    line,
                    false,
                );
            }
        } else {
            cv.text(B, 18., 450., 244., p.fg, "How you wear the watch");
            cv.text(
                R,
                14.,
                450.,
                279.,
                p.muted,
                "Optional. Select both fields or leave both blank.",
            );
            cv.text(R, 15., 450., 328., p.fg, "Wrist");
            cv.text(R, 15., 450., 389., p.fg, "Edge nearest");
            cv.text(R, 15., 450., 409., p.fg, "your fingers");
            let mut option = |r: Rect, label: &str, selected: bool| {
                if locked {
                    if selected {
                        cv.text_clip(B, 15., r, p.accent, label, true);
                    }
                    false
                } else {
                    draw_btn(cv, p, r, label, selected, false, inp)
                }
            };
            for (i, (side, label)) in [(Side::Left, "Left"), (Side::Right, "Right")]
                .into_iter()
                .enumerate()
            {
                let selected = self.side == Some(side);
                if option(
                    Rect::new(568. + i as f32 * 170., 317., 160., 42.),
                    label,
                    selected,
                ) {
                    self.side = (!selected).then_some(side);
                    self.error = None;
                }
            }
            for (i, (toward, label)) in [
                (TowardHand::Twelve, "12"),
                (TowardHand::Three, "3"),
                (TowardHand::Six, "6"),
                (TowardHand::Nine, "9"),
            ]
            .into_iter()
            .enumerate()
            {
                let selected = self.edge == Some(toward);
                if option(
                    Rect::new(568. + i as f32 * 85., 387., 75., 42.),
                    label,
                    selected,
                ) {
                    self.edge = (!selected).then_some(toward);
                    self.error = None;
                }
            }
            if locked && self.side.is_none() {
                for y in [317., 387.] {
                    cv.text_clip(
                        R,
                        15.,
                        Rect::new(568., y, 330., 42.),
                        p.muted,
                        "Not specified",
                        true,
                    );
                }
            }
        }
        if inp.pressed {
            self.armed = SAVE.contains(inp.mx, inp.my);
        }
        let hit = self.armed || keyboard;
        if !inp.down || inp.clicked {
            self.armed = false;
        }
        let wear = self.wear();
        if locked || wear.is_err() {
            liquid::muted_button(
                cv,
                p,
                SAVE,
                if locked {
                    "Saved"
                } else if have_case {
                    "Save profile"
                } else {
                    "Save sensor fit"
                },
            );
        } else if draw_btn(
            cv,
            p,
            SAVE,
            if have_case {
                "Save profile"
            } else {
                "Save sensor fit"
            },
            true,
            false,
            inp,
        ) && hit
            && let Ok(wear) = wear
        {
            match report.save(wear) {
                Ok(name) => {
                    self.saved = Some(name);
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(name) = &self.saved {
            cv.text_clip(
                B,
                14.,
                Rect::new(220., 600., 472., 24.),
                p.ok,
                &format!("Saved {name}"),
                false,
            );
            cv.text_clip(
                R,
                13.,
                Rect::new(220., 623., 472., 23.),
                p.muted,
                r"%LOCALAPPDATA%\NyadesPulse",
                false,
            );
        } else if let Some(reason) = self.error.or_else(|| wear.err()) {
            cv.text_clip(
                R,
                14.,
                Rect::new(220., 606., 470., 38.),
                p.warn,
                reason,
                false,
            );
        } else {
            cv.text_clip(
                R,
                14.,
                Rect::new(220., 606., 470., 38.),
                p.muted,
                "Export locally. No automatic import or tracking.",
                false,
            );
        }
    }
}
// Poses are illustrative, not acceptance targets. Use sloped edges and
// a partial in-plane rotation rather than a second rigid upright endpoint.
fn miniature(cv: &mut Canvas, p: Paint, x: f32, y: f32, pose: u8, emphasis: bool) {
    let ink = if emphasis { p.accent } else { p.muted };
    let dark = theme::blend(p.panel, p.fg, 0.065);
    if pose == 0 {
        cv.rounded(Rect::new(x - 43., y + 6., 86., 9.), 4., ink, 155);
        cv.rounded(Rect::new(x - 29., y - 4., 58., 21.), 6., dark, 255);
        cv.ring(Rect::new(x - 29., y - 4., 58., 21.), 6., 1.6, ink);
        cv.line(x - 25., y - 4., x + 25., y - 4., 3., p.accent);
        cv.line(x, y - 12., x, y - 33., 1.6, p.accent);
        for d in [-5., 5.] {
            cv.line(x, y - 33., x + d, y - 28., 1.6, p.accent);
        }
        return;
    }
    if pose >= 3 {
        tilt_example(cv, p, x, y, pose, ink);
        return;
    }
    let (w, h) = if pose == 1 { (50., 62.) } else { (62., 50.) };
    let strap = if pose == 1 {
        Rect::new(x - 15., y - 42., 30., 84.)
    } else {
        Rect::new(x - 42., y - 15., 84., 30.)
    };
    cv.rounded(strap, 5., ink, 116);
    let face = Rect::new(x - w * 0.5, y - h * 0.5, w, h);
    cv.rounded(face, 10., dark, 255);
    cv.ring(face, 10., 1.8, ink);
    cv.text_clip(
        B,
        14.,
        Rect::new(x - 19., y - h * 0.5, 38., 23.),
        p.accent,
        if pose == 1 { "12" } else { "3" },
        true,
    );
    cv.dot(x, y + 5., 2.8, p.fg);
    cv.line(x, y + 5., x, y - 4., 1.6, p.fg);
    cv.line(x, y + 5., x + 7., y + 10., 1.6, p.fg);
}
fn tilt_example(cv: &mut Canvas, p: Paint, x: f32, y: f32, pose: u8, ink: u32) {
    // The label follows the lifted edge. Step three keeps the screen
    // normal fixed and rotates the case counter-clockwise in its plane.
    let (angle, w, h, squash, skew): (f32, f32, f32, f32, f32) = match pose {
        3 => (0., 26., 31., 0.74, -0.28),
        4 => (0., 32., 26., 0.78, 0.3),
        _ => (-1.08, 25., 31., 1., 0.),
    };
    let (s, c) = angle.sin_cos();
    let at = |a: f32, b: f32| (x + c * a - s * b + skew * b, y + s * a + c * b * squash);
    let point = |i: usize| {
        let k = i % 24;
        let (u, v) = match k / 6 {
            0 => (1., -1.),
            1 => (1., 1.),
            2 => (-1., 1.),
            _ => (-1., -1.),
        };
        let t = (k / 6) as f32 * std::f32::consts::FRAC_PI_2 - std::f32::consts::FRAC_PI_2
            + (k % 6) as f32 * std::f32::consts::FRAC_PI_2 / 5.;
        at(u * (w - 8.) + 8. * t.cos(), v * (h - 8.) + 8. * t.sin())
    };
    let mut line =
        |a: (f32, f32), b: (f32, f32), width: f32, col| cv.line(a.0, a.1, b.0, b.1, width, col);
    for sign in [-1., 1.] {
        for ofs in -11..=11 {
            let f = ofs as f32;
            let (a, b) = if pose == 4 {
                (at(w * sign, f), at((w + 9.) * sign, f))
            } else {
                (at(f, h * sign), at(f, (h + 10.) * sign))
            };
            line(a, b, 1.3, theme::blend(p.panel, ink, 0.12));
        }
    }
    for i in 0..24 {
        line(point(i), point(i + 1), 1.6, ink);
    }
    let (l, r, m) = if pose == 5 {
        (at(w, -h + 8.), at(w, h - 8.), at(w - 11., 0.))
    } else {
        (at(-w + 8., -h), at(w - 8., -h), at(0., -h + 13.))
    };
    line(l, r, 2.7, p.accent);
    line(at(0., 4.), at(0., -4.), 1.6, ink);
    line(at(0., 4.), at(7., 10.), 1.6, ink);
    cv.dot(x, y + 3., 2.8, ink);
    cv.text_clip(
        B,
        13.,
        Rect::new(m.0 - 17., m.1 - 9.5, 34., 19.),
        p.accent,
        if pose == 3 { "12" } else { "3" },
        true,
    );
}

impl UiState {
    pub(crate) fn arm_ready_for(&self, session: u64) -> bool {
        let w = &self.motion.wizard;
        self.page == Page::Motion
            && self.overlay == Overlay::None
            && w.open
            && w.pending == Some(session)
    }
    pub(crate) fn attach_arm(&mut self, session: u64, result: Result<ArmRequest, &'static str>) {
        if !self.arm_ready_for(session) {
            return;
        }
        let w = &mut self.motion.wizard;
        w.pending = None;
        match result {
            Err(message) => w.end(Stage::Failed, Some(message)),
            Ok(r) => {
                let view = r.view(Instant::now());
                if view.session != session {
                    w.end(Stage::Failed, Some("The watch changed."));
                    return;
                }
                w.capture = Some(Capture::new((view.session, view.stream)));
                w.reader = Some(r);
                w.stage = Stage::Connecting;
            }
        }
    }
    #[cfg(test)]
    pub(crate) fn arm_export_state(&self) -> Option<&'static str> {
        self.motion.wizard.export.error
    }
    #[cfg(test)]
    pub(crate) fn arm_stop_source(&self) -> Option<&'static str> {
        self.motion.wizard.stop_source
    }
    #[cfg(test)]
    pub(crate) fn arm_stop_cause(&self) -> Option<&'static str> {
        self.motion.wizard.problem
    }
    #[cfg(test)]
    pub(crate) fn arm_status(&self) -> &'static str {
        if self.motion.wizard.open {
            self.motion.wizard.headline()
        } else {
            "Viewer"
        }
    }
    pub(super) fn page_calibration(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let keyboard = self.focus.focused(START);
        let key_retry = self.focus.focused(RETRY);
        // A foreground island only for this reader. The compositor scales
        // all of the glass plane by the user's background opacity, so draw
        // cards *and* captions together in the ink plane. Restore the exact
        // split/alpha before focus, overlays or another page can be drawn.
        #[cfg(feature = "rust-glass-ui")]
        let previous_split = std::mem::replace(&mut cv.split, false);
        let previous_alpha = std::mem::replace(&mut cv.glass[4], 1.);
        cv.rounded(Rect::new(16., 101., 928., 558.), 24., p.bg, 255);
        let action = self.motion.wizard.draw(
            cv,
            p,
            snap,
            inp,
            keyboard,
            self.focus.focused(SAVE),
            key_retry,
        );
        cv.glass[4] = previous_alpha;
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.split = previous_split;
        }
        action
    }
}
