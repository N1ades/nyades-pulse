//! Clean SteamVR forearm / elbow virtual tracker workspace.
//!
//! Tracking runs in the background inside `Runtime` so it stays active when
//! VRChat has focus or Nyades Pulse is minimized to the system tray.
use super::*;
use crate::config::TrackerArm;
use Font::{Regular as R, Semibold as B};

#[derive(Default)]
pub(crate) struct Panel {
    pub(super) last_cal_seq: u64,
}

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

fn estimate_caption(pct: u8) -> String {
    let label = match pct {
        0..=15 => "Watch priority",
        16..=45 => "Watch + IK",
        46..=79 => "Balanced",
        _ => "Strong IK",
    };
    format!("{pct}% · {label}")
}

fn smoothing_caption(pct: u8) -> String {
    let label = match pct {
        0..=10 => "Raw",
        11..=45 => "Responsive",
        46..=79 => "Smooth",
        _ => "Heavy",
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
        parts.push(if t.watch_imu_aligned && t.watch_gyro_active {
            "D3 6DoF"
        } else if t.watch_imu_aligned {
            "Watch D3"
        } else {
            "D3 syncing"
        });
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
        let lang = self.settings.language;
        let mut action = UiAction::None;
        let t = &snap.tracker;
        let cfg = &mut self.settings.tracker;
        let live = t.publishing_left || t.publishing_right;

        // ── 1. Hero status & primary toggle ────────────────────────────────
        cv.surface(Rect::new(32., 112., 896., 92.), p.panel, p.line);
        let (headline, detail, dot_color) = if !cfg.enabled {
            (
                crate::i18n::tr(lang, "Tracker off"),
                "Enable to spawn a virtual tracker between your wrist and elbow in SteamVR.",
                p.muted,
            )
        } else if !t.driver_installed {
            (
                crate::i18n::tr(lang, "SteamVR driver not installed"),
                "Click Install driver below, then restart SteamVR once.",
                p.warn,
            )
        } else if t.steamvr_connected && !t.driver_active {
            (
                crate::i18n::tr(lang, "Restart SteamVR to activate"),
                "Driver is installed. Restart SteamVR once so the virtual tracker loads.",
                p.warn,
            )
        } else if !t.steamvr_connected {
            (
                crate::i18n::tr(lang, "Waiting for SteamVR"),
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
            (crate::i18n::tr(lang, "Tracking live in SteamVR"), detail, p.ok)
        } else {
            (
                crate::i18n::tr(lang, "Waiting for headset & controller"),
                "Wake your headset and the selected hand controller so SteamVR tracks them.",
                p.warn,
            )
        };

        cv.dot(60., 145., 5., dot_color);
        cv.text(B, 20., 78., 132., p.fg, headline);
        cv.text_clip(
            R,
            14.,
            Rect::new(78., 160., 615., 30.),
            p.muted,
            detail,
            false,
        );

        let toggle_btn = Rect::new(714., 136., 186., 44.);
        if cfg.enabled {
            if draw_btn(cv, p, toggle_btn, crate::i18n::tr(lang, "Stop tracker"), false, true, inp) {
                cfg.enabled = false;
            }
        } else if draw_btn(cv, p, toggle_btn, crate::i18n::tr(lang, "Enable tracker"), true, false, inp) {
            cfg.enabled = true;
        }

        // ── 2. Placement & tracking settings ───────────────────────────────
        cv.surface(Rect::new(32., 220., 896., 282.), p.panel, p.line);

        // Row 1: Arm selector
        cv.text(B, 15., 58., 243., p.fg, "Tracked arm");
        let arm_labels = [
            crate::i18n::tr(lang, "Left"),
            crate::i18n::tr(lang, "Right"),
            crate::i18n::tr(lang, "Both"),
        ];
        if let Some(choice) = liquid::segment(
            cv,
            p,
            Rect::new(560., 234., 340., 34.),
            &arm_labels,
            cfg.arm.index(),
            inp,
        ) {
            cfg.arm = TrackerArm::from_index(choice);
        }

        cv.line(58., 280., 900., 280., 1., p.line);

        // Row 2: Wrist <-> Elbow slider
        cv.text(B, 15., 58., 292., p.fg, "Tracker position");
        let pos_label = position_caption(cfg.position_pct);
        let pos_w = cv.measure(B, 14., &pos_label);
        cv.text(
            B,
            14.,
            (900. - pos_w).max(260.),
            292.,
            theme::legible(p.accent, &[p.panel]),
            &pos_label,
        );

        let rail = Rect::new(58., 316., 842., 24.);
        cv.register(rail);
        let track_y = rail.y + 9.;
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

        cv.text(R, 12., 58., 344., p.muted, "Wrist (0%)");
        let mid_btn = Rect::new(mid_x - 54., 340., 108., 22.);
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
        cv.text(R, 12., 900. - elbow_w, 344., p.muted, "Elbow (100%)");

        cv.line(58., 368., 900., 368., 1., p.line);

        // Row 3: Smoothing & Estimate sliders side by side
        let accent_legible = theme::legible(p.accent, &[p.panel]);
        for (id, title, caption, rail_rect, value) in [
            (
                "tracker_smooth",
                "Smoothing",
                smoothing_caption(cfg.smoothing_pct),
                Rect::new(58., 404., 398., 24.),
                &mut cfg.smoothing_pct,
            ),
            (
                "tracker_estimate",
                "Estimate",
                estimate_caption(cfg.estimate_pct),
                Rect::new(502., 404., 398., 24.),
                &mut cfg.estimate_pct,
            ),
        ] {
            cv.text(B, 14.5, rail_rect.x, 380., p.fg, title);
            let cap_w = cv.measure(B, 13.5, &caption);
            cv.text(
                B,
                13.5,
                (rail_rect.x + rail_rect.w - cap_w).max(rail_rect.x + 110.),
                380.,
                accent_legible,
                &caption,
            );
            cv.register(rail_rect);
            let ty = rail_rect.y + 9.;
            cv.rounded(Rect::new(rail_rect.x, ty, rail_rect.w, 6.), 3., p.edge, 90);
            let f = f32::from((*value).min(100)) / 100.;
            let fw = (rail_rect.w * f).max(6.);
            cv.rounded(Rect::new(rail_rect.x, ty, fw, 6.), 3., p.accent, 235);
            let kx = rail_rect.x + rail_rect.w * f;
            cv.dot(kx, ty + 3., 8.5, p.fg);
            cv.dot(kx, ty + 3., 5.5, p.accent);
            if inp.pressed && rail_rect.contains(inp.mx, inp.my) {
                self.drag_slider = Some(id);
            }
            if self.drag_slider == Some(id) && inp.down {
                *value = (((inp.mx - rail_rect.x) / rail_rect.w).clamp(0., 1.) * 100.).round() as u8;
            }
            if self.focus.focused(rail_rect) && self.focus.nudge != 0 {
                let next = i16::from(*value) + i16::from(self.focus.nudge) * 5;
                *value = next.clamp(0, 100) as u8;
            }
        }

        cv.line(58., 440., 900., 440., 1., p.line);

        // Row 4: Watch D3 IMU toggle + optional Zero + 1-click T-pose + Arm scale stepper
        if liquid::toggle(
            cv,
            p,
            Rect::new(58., 454., 242., 34.),
            "Use Watch D3 sensor",
            cfg.use_watch_imu,
            inp,
        ) {
            cfg.use_watch_imu = !cfg.use_watch_imu;
        }
        if cfg.use_watch_imu && t.watch_imu_active {
            if draw_btn(cv, p, Rect::new(312., 455., 104., 32.), crate::i18n::tr(lang, "Zero watch"), false, false, inp) {
                action = UiAction::ZeroTrackerWatch;
            }
        } else if cfg.use_watch_imu && snap.watch.link.connected().is_none() {
            cv.text(R, 12.5, 312., 463., p.muted, crate::i18n::tr(lang, "Offline"));
        }
        if t.steamvr_connected {
            let tpose_label = match t.tpose_countdown {
                Some(n) if n > 0 => format!("T-pose ({n}s)..."),
                Some(_) => "Capturing...".into(),
                None => "Calibrate T-pose".into(),
            };
            if draw_btn(
                cv,
                p,
                Rect::new(428., 455., 148., 32.),
                &tpose_label,
                t.tpose_countdown.is_some(),
                false,
                inp,
            ) && t.tpose_countdown.is_none()
            {
                action = UiAction::CalibrateTrackerTpose;
            }
        }

        cv.text(B, 14., 626., 463., p.fg, "Arm scale");
        let minus = Rect::new(724., 455., 36., 32.);
        let plus = Rect::new(864., 455., 36., 32.);
        if draw_btn(cv, p, minus, "-", false, false, inp) {
            cfg.arm_scale_pct = cfg.arm_scale_pct.saturating_sub(5).clamp(80, 120);
        }
        cv.text_clip(
            B,
            14.,
            Rect::new(762., 455., 100., 32.),
            p.fg,
            &format!("{}%", cfg.arm_scale_pct),
            true,
        );
        if draw_btn(cv, p, plus, "+", false, false, inp) {
            cfg.arm_scale_pct = (cfg.arm_scale_pct + 5).clamp(80, 120);
        }

        // ── 3. Wrist gestures (Watch D3 IMU → VRChat OSC / media / recalibrate) ──
        let g = &mut self.settings.gesture;
        cv.surface(Rect::new(32., 512., 896., 60.), p.panel, p.line);
        if liquid::toggle(
            cv,
            p,
            Rect::new(52., 525., 184., 34.),
            crate::i18n::tr(lang, "Wrist gestures"),
            g.enabled,
            inp,
        ) {
            g.enabled = !g.enabled;
        }
        let twist_lbl = format!(
            "{}: {}",
            crate::i18n::tr(lang, "Twist"),
            crate::i18n::tr(lang, g.twist_action.label())
        );
        if draw_btn(cv, p, Rect::new(252., 526., 234., 32.), &twist_lbl, false, false, inp) {
            g.twist_action = g.twist_action.next();
        }
        let shake_lbl = format!(
            "{}: {}",
            crate::i18n::tr(lang, "Shake"),
            crate::i18n::tr(lang, g.shake_action.label())
        );
        if draw_btn(cv, p, Rect::new(498., 526., 234., 32.), &shake_lbl, false, false, inp) {
            g.shake_action = g.shake_action.next();
        }
        let gest_hint = t
            .last_gesture
            .as_deref()
            .unwrap_or(if g.enabled { "Ready" } else { "Off" });
        cv.text_clip(
            R,
            12.5,
            Rect::new(744., 530., 168., 24.),
            if t.last_gesture.is_some() { p.ok } else { p.muted },
            gest_hint,
            false,
        );

        // ── 4. SteamVR & input readiness ───────────────────────────────────
        cv.surface(Rect::new(32., 582., 896., 70.), p.panel, p.line);

        // Col 1: SteamVR
        cv.text(R, 12.5, 58., 592., p.muted, "SteamVR");
        cv.dot(64., 626., 4.5, if t.steamvr_connected { p.ok } else { p.muted });
        cv.text(
            B,
            15.,
            78.,
            617.,
            p.fg,
            if t.steamvr_connected {
                "Connected"
            } else if cfg.enabled {
                "Not running"
            } else {
                "Standby"
            },
        );

        cv.line(316., 594., 316., 640., 1., p.line);

        // Col 2: Virtual driver
        cv.text(R, 12.5, 342., 592., p.muted, "Virtual driver");
        let (drv_color, drv_text) = if t.driver_v2_qpc {
            (p.ok, "Active · QPC")
        } else if t.driver_active {
            (p.ok, "Active")
        } else if t.driver_installed {
            (p.warn, "Restart SteamVR")
        } else {
            (p.warn, "Not installed")
        };
        cv.dot(348., 626., 4.5, drv_color);
        cv.text(B, 15., 362., 617., p.fg, drv_text);
        if !t.driver_installed {
            if draw_btn(cv, p, Rect::new(492., 606., 116., 32.), crate::i18n::tr(lang, "Install driver"), true, false, inp) {
                action = UiAction::InstallVrDriver;
            }
        }

        cv.line(626., 594., 626., 640., 1., p.line);

        // Col 3: Active inputs
        cv.text(R, 12.5, 652., 592., p.muted, "Active inputs");
        let inputs = active_inputs_summary(t);
        cv.text_clip(
            B,
            14.5,
            Rect::new(652., 613., 256., 30.),
            p.fg,
            &inputs,
            false,
        );

        action
    }
}
