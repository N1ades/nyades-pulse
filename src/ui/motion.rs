//! Clean SteamVR forearm / elbow virtual tracker workspace.
//!
//! Tracking runs in the background inside `Runtime` so it stays active when
//! VRChat has focus or Nyades Pulse is minimized to the system tray.
use super::*;
use crate::config::TrackerArm;
use Font::{Regular as R, Semibold as B};

#[derive(Default)]
pub(crate) struct Panel;

impl Panel {
    pub(super) fn sync(&mut self, _snap: &AppSnapshot) {}
    pub(crate) fn dirty(&self) -> bool {
        false
    }
}

fn position_caption(pct: u8) -> String {
    let label = match pct {
        0..=10 => "Wrist",
        11..=39 => "Near wrist",
        40..=60 => "Midpoint",
        61..=89 => "Near elbow",
        _ => "Elbow",
    };
    format!("{pct}% · {label}")
}

fn active_inputs_summary(t: &crate::runtime::TrackerSnapshot) -> String {
    let mut parts = Vec::with_capacity(4);
    if t.has_head {
        parts.push("Head");
    }
    if t.has_left_ctrl && t.has_right_ctrl {
        parts.push("L + R ctrl");
    } else if t.has_left_ctrl {
        parts.push("Left ctrl");
    } else if t.has_right_ctrl {
        parts.push("Right ctrl");
    }
    if t.has_waist {
        parts.push("Waist");
    }
    if t.watch_imu_active {
        parts.push(if t.watch_imu_aligned { "Watch D3" } else { "D3 syncing" });
    }
    if parts.is_empty() {
        "—".into()
    } else {
        parts.join(" · ")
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
        let mut action = UiAction::None;
        let t = &snap.tracker;
        let cfg = &mut self.settings.tracker;
        let live = t.publishing_left || t.publishing_right;

        // ── 1. Hero status & primary toggle ────────────────────────────────
        cv.surface(Rect::new(32., 114., 896., 104.), p.panel, p.line);
        let (headline, detail, dot_color) = if !cfg.enabled {
            (
                "Tracker off",
                "Enable to spawn a virtual tracker between your wrist and elbow in SteamVR.",
                p.muted,
            )
        } else if !t.driver_installed {
            (
                "SteamVR driver not installed",
                "Click Install driver below, then restart SteamVR once.",
                p.warn,
            )
        } else if t.steamvr_connected && !t.driver_active {
            (
                "Restart SteamVR to activate",
                "Driver is installed. Restart SteamVR once so the virtual tracker loads.",
                p.warn,
            )
        } else if !t.steamvr_connected {
            (
                "Waiting for SteamVR",
                "Start SteamVR and VRChat — tracking connects automatically in the background.",
                p.warn,
            )
        } else if live {
            let detail = match (t.publishing_left, t.publishing_right, t.watch_imu_active) {
                (true, true, true) => "Left & Right active in SteamVR (with Watch D3). Ready for VRChat FBT calibration.",
                (true, true, false) => "Left & Right active in SteamVR. Ready for VRChat FBT calibration.",
                (true, false, true) => "Left tracker active in SteamVR (with Watch D3). Ready for VRChat FBT calibration.",
                (false, true, true) => "Right tracker active in SteamVR (with Watch D3). Ready for VRChat FBT calibration.",
                (true, false, false) => "Left tracker active in SteamVR. Ready for VRChat FBT calibration.",
                (false, true, false) => "Right tracker active in SteamVR. Ready for VRChat FBT calibration.",
                _ => "Tracker active in SteamVR.",
            };
            ("Tracking live in SteamVR", detail, p.ok)
        } else {
            (
                "Waiting for headset & controller",
                "Wake your headset and the selected hand controller so SteamVR tracks them.",
                p.warn,
            )
        };

        cv.dot(60., 151., 5., dot_color);
        cv.text(B, 20., 78., 138., p.fg, headline);
        cv.text_clip(
            R,
            14.,
            Rect::new(78., 166., 615., 32.),
            p.muted,
            detail,
            false,
        );

        let toggle_btn = Rect::new(714., 143., 186., 44.);
        if cfg.enabled {
            if draw_btn(cv, p, toggle_btn, "Stop tracker", false, true, inp) {
                cfg.enabled = false;
            }
        } else if draw_btn(cv, p, toggle_btn, "Enable tracker", true, false, inp) {
            cfg.enabled = true;
        }

        // ── 2. Placement & tracking settings ───────────────────────────────
        cv.surface(Rect::new(32., 236., 896., 246.), p.panel, p.line);

        // Row 1: Arm selector
        cv.text(B, 15., 58., 266., p.fg, "Tracked arm");
        if let Some(choice) = liquid::segment(
            cv,
            p,
            Rect::new(560., 256., 340., 36.),
            &["Left", "Right", "Both"],
            cfg.arm.index(),
            inp,
        ) {
            cfg.arm = TrackerArm::from_index(choice);
        }

        cv.line(58., 308., 900., 308., 1., p.line);

        // Row 2: Wrist <-> Elbow slider
        cv.text(B, 15., 58., 323., p.fg, "Tracker position");
        let pos_label = position_caption(cfg.position_pct);
        let pos_w = cv.measure(B, 14., &pos_label);
        cv.text(
            B,
            14.,
            (900. - pos_w).max(260.),
            323.,
            theme::legible(p.accent, &[p.panel]),
            &pos_label,
        );

        let rail = Rect::new(58., 349., 842., 26.);
        cv.register(rail);
        let track_y = rail.y + 10.;
        cv.rounded(Rect::new(rail.x, track_y, rail.w, 6.), 3., p.edge, 90);
        let frac = f32::from(cfg.position_pct.min(100)) / 100.;
        let fill_w = (rail.w * frac).max(6.);
        cv.rounded(Rect::new(rail.x, track_y, fill_w, 6.), 3., p.accent, 235);
        // Subtle center midpoint tick at 50%
        let mid_x = rail.x + rail.w * 0.5;
        cv.line(mid_x, track_y - 3., mid_x, track_y + 9., 1.2, p.muted);
        let knob_x = rail.x + rail.w * frac;
        cv.dot(knob_x, track_y + 3., 9., p.fg);
        cv.dot(knob_x, track_y + 3., 6., p.accent);

        if inp.pressed && rail.contains(inp.mx, inp.my) {
            self.drag_slider = Some("tracker_pos");
        }
        if self.drag_slider == Some("tracker_pos") && inp.down {
            let pct = (((inp.mx - rail.x) / rail.w).clamp(0., 1.) * 100.).round() as u8;
            cfg.position_pct = pct;
        }
        if self.focus.focused(rail) && self.focus.nudge != 0 {
            let next = i16::from(cfg.position_pct) + i16::from(self.focus.nudge) * 5;
            cfg.position_pct = next.clamp(0, 100) as u8;
        }

        cv.text(R, 12., 58., 378., p.muted, "Wrist (0%)");
        let mid_btn = Rect::new(mid_x - 54., 374., 108., 22.);
        cv.register(mid_btn);
        let mid_hover = mid_btn.contains(inp.mx, inp.my);
        cv.text_clip(
            if mid_hover { B } else { R },
            12.,
            mid_btn,
            if mid_hover { p.fg } else { p.muted },
            "Midpoint (50%)",
            true,
        );
        if mid_hover && inp.clicked {
            cfg.position_pct = 50;
        }
        let elbow_w = cv.measure(R, 12., "Elbow (100%)");
        cv.text(R, 12., 900. - elbow_w, 378., p.muted, "Elbow (100%)");

        cv.line(58., 408., 900., 408., 1., p.line);

        // Row 3: Watch D3 IMU toggle + optional Zero + Arm scale stepper
        if liquid::toggle(
            cv,
            p,
            Rect::new(58., 425., 265., 34.),
            "Use Watch D3 sensor",
            cfg.use_watch_imu,
            inp,
        ) {
            cfg.use_watch_imu = !cfg.use_watch_imu;
        }
        if cfg.use_watch_imu && t.watch_imu_active {
            if draw_btn(cv, p, Rect::new(340., 426., 112., 32.), "Zero watch", false, false, inp) {
                action = UiAction::ZeroTrackerWatch;
            }
        } else if cfg.use_watch_imu && snap.watch.link.connected().is_none() {
            cv.text(R, 13., 342., 434., p.muted, "Watch offline · using VR IK");
        }

        cv.text(B, 14., 626., 434., p.fg, "Arm scale");
        let minus = Rect::new(724., 426., 36., 32.);
        let plus = Rect::new(864., 426., 36., 32.);
        if draw_btn(cv, p, minus, "-", false, false, inp) {
            cfg.arm_scale_pct = cfg.arm_scale_pct.saturating_sub(5).clamp(80, 120);
        }
        cv.text_clip(
            B,
            14.,
            Rect::new(762., 426., 100., 32.),
            p.fg,
            &format!("{}%", cfg.arm_scale_pct),
            true,
        );
        if draw_btn(cv, p, plus, "+", false, false, inp) {
            cfg.arm_scale_pct = (cfg.arm_scale_pct + 5).clamp(80, 120);
        }

        // ── 3. SteamVR & input readiness ───────────────────────────────────
        cv.surface(Rect::new(32., 500., 896., 112.), p.panel, p.line);

        // Col 1: SteamVR
        cv.text(R, 13., 58., 518., p.muted, "SteamVR");
        cv.dot(64., 560., 4.5, if t.steamvr_connected { p.ok } else { p.muted });
        cv.text(
            B,
            16.,
            78.,
            550.,
            p.fg,
            if t.steamvr_connected {
                "Connected"
            } else if cfg.enabled {
                "Not running"
            } else {
                "Standby"
            },
        );

        cv.line(316., 520., 316., 592., 1., p.line);

        // Col 2: Virtual driver
        cv.text(R, 13., 342., 518., p.muted, "Virtual driver");
        let (drv_color, drv_text) = if t.driver_active {
            (p.ok, "Active")
        } else if t.driver_installed {
            (p.warn, "Restart SteamVR")
        } else {
            (p.warn, "Not installed")
        };
        cv.dot(348., 560., 4.5, drv_color);
        cv.text(B, 16., 362., 550., p.fg, drv_text);
        if !t.driver_installed {
            if draw_btn(cv, p, Rect::new(492., 543., 116., 32.), "Install driver", true, false, inp) {
                action = UiAction::InstallVrDriver;
            }
        }

        cv.line(626., 520., 626., 592., 1., p.line);

        // Col 3: Active inputs
        cv.text(R, 13., 652., 518., p.muted, "Active inputs");
        let inputs = active_inputs_summary(t);
        cv.text_clip(
            B,
            15.,
            Rect::new(652., 544., 256., 34.),
            p.fg,
            &inputs,
            false,
        );

        // Footer hint
        cv.text(
            R,
            13.5,
            36.,
            628.,
            p.muted,
            "Stays active in VRChat and the system tray. Open VRChat FBT Calibration to lock your avatar to the tracker.",
        );

        action
    }
}
