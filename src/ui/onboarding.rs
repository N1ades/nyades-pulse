//! Clean 3-step first-run onboarding modal (`Overlay::Onboarding(step)`).
//!
//! Automatically opens once on fresh installs (`settings.ini` absent -> `onboarding_done = false`)
//! and can be reopened anytime from Options -> Setup wizard. Never opens during `--audit` or study runs.

use super::*;
use crate::config::{DeviceMode, OscFlags};
use crate::i18n::{Lang, tr};

impl UiState {
    #[allow(clippy::too_many_lines)]
    pub(super) fn draw_onboarding(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        step: u8,
        inp: InputState,
    ) -> UiAction {
        let lang = self.settings.language;
        let card = Rect::new(40., 112., 660., 476.);
        // Soft dim scrim behind the glass card across the full window (sidebar + workspace)
        cv.fill(Rect::new(-RAIL, 0., OUTER_W, LOGICAL_H), 0x0000_0000, 128);
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.in_popup = true;
            cv.cut_ink(card);
        }
        cv.rounded(Rect::new(card.x - 2., card.y + 4., card.w + 4., card.h + 4.), 26., 0, 44);
        cv.rounded(card, 24., p.panel, 255);
        cv.ring(card, 24., 1.2, p.edge);

        let x = card.x + 30.;
        let w = card.w - 60.;

        // Header + step dots
        let step_idx = step.min(2);
        let step_tag = format!("{} {} / 3", tr(lang, "Step"), step_idx + 1);
        cv.text(Font::Semibold, 12.5, x, card.y + 22., p.accent, &step_tag);
        for i in 0..3u8 {
            let dx = card.x + card.w - 78. + f32::from(i) * 18.;
            let col = if i == step_idx {
                p.accent
            } else if i < step_idx {
                p.ok
            } else {
                p.line
            };
            cv.dot(dx, card.y + 29., if i == step_idx { 4.5 } else { 3.2 }, col);
        }

        let (title, subtitle) = match step_idx {
            0 => (
                tr(lang, "Welcome to Nyades Pulse"),
                tr(lang, "Pick your language and Liquid Glass look — changes preview live."),
            ),
            1 => (
                tr(lang, "Choose your heart-rate source"),
                tr(lang, "Works with Huawei Watches over Bluetooth Classic and standard BLE 0x180D monitors."),
            ),
            _ => (
                tr(lang, "Tailor your workspace"),
                tr(lang, "Toggle the features you want ready on day one — everything stays changeable later."),
            ),
        };
        cv.text_clip(Font::Semibold, 24., Rect::new(x, card.y + 44., w, 32.), p.fg, title, false);
        cv.text_clip(Font::Regular, 13.5, Rect::new(x, card.y + 78., w, 22.), p.muted, subtitle, false);
        cv.fill(Rect::new(x, card.y + 110., w, 1.), p.line, 255);

        let mut action = UiAction::None;
        let body_y = card.y + 126.;

        match step_idx {
            0 => {
                // Step 1: Language + Theme
                cv.text(Font::Semibold, 13.5, x, body_y, p.fg, tr(lang, "Language"));
                let lw = (w - 32.) / 5.;
                for (i, choice) in Lang::ALL.into_iter().enumerate() {
                    let lr = Rect::new(x + (i as f32) * (lw + 8.), body_y + 26., lw, 38.);
                    if liquid::selection(cv, p, lr, choice.native_name(), self.settings.language == choice, inp) {
                        self.settings.language = choice;
                    }
                }

                cv.text(Font::Semibold, 13.5, x, body_y + 84., p.fg, tr(lang, "Appearance"));
                let presets = crate::theme::PRESETS;
                let tw = (w - 16.) / 3.;
                for (i, preset) in presets.iter().enumerate() {
                    let col = (i % 3) as f32;
                    let row = (i / 3) as f32;
                    let tr_r = Rect::new(x + col * (tw + 8.), body_y + 110. + row * 48., tw, 40.);
                    let active = self.settings.theme.index as usize == i;
                    let name = crate::theme::NAMES.get(i).copied().unwrap_or("Theme");
                    if liquid::selection(cv, p, tr_r, tr(lang, name), active, inp) {
                        self.settings.theme.index = i as u8;
                    }
                    // Tiny color swatch preview dots on the right of each theme pill
                    cv.dot(tr_r.x + tr_r.w - 30., tr_r.y + 20., 5., preset[0]);
                    cv.dot(tr_r.x + tr_r.w - 16., tr_r.y + 20., 5., preset[3]);
                }

                cv.text_clip(
                    Font::Regular,
                    12.5,
                    Rect::new(x, body_y + 220., w, 36.),
                    p.muted,
                    tr(lang, "Tip: You can fine-tune Glass opacity, blur, Hue Shift, and Custom colors anytime from Appearance."),
                    false,
                );
            }
            1 => {
                // Step 2: Huawei Watch vs BLE Heart Rate 0x180D + BT Health
                let cw = (w - 14.) * 0.5;
                let card_h = 162.;
                for (i, (mode, heading, badge, desc1, desc2)) in [
                    (
                        DeviceMode::HuaweiWatch,
                        tr(lang, "Huawei Watch"),
                        "D3 · GT · Fit · Band",
                        tr(lang, "Direct Bluetooth Classic RFCOMM link"),
                        tr(lang, "Live HR/HRV, Touch Alerts, Studio, Gestures & Elbow Tracker"),
                    ),
                    (
                        DeviceMode::BleHeartRate,
                        tr(lang, "BLE Heart Rate (0x180D)"),
                        "Polar · Coospo · Garmin",
                        tr(lang, "Standard Bluetooth LE GATT monitor"),
                        tr(lang, "Live BPM & RR HRV for VRChat OSC, Chatbox 2.0 & Mini-Widget"),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let cr = Rect::new(x + (i as f32) * (cw + 14.), body_y + 6., cw, card_h);
                    let sel = self.settings.watch.device_mode == mode;
                    cv.register(cr);
                    let hov = cr.contains(inp.mx, inp.my);
                    let fill = if sel {
                        theme::blend(p.raised, p.accent, 0.18)
                    } else if hov {
                        theme::blend(p.raised, p.fg, 0.06)
                    } else {
                        p.raised
                    };
                    cv.rounded(cr, 16., fill, 255);
                    cv.ring(cr, 16., if sel { 1.8 } else { 1.0 }, if sel { p.accent } else { p.line });
                    cv.text_clip(Font::Semibold, 16., Rect::new(cr.x + 16., cr.y + 16., cr.w - 32., 24.), p.fg, heading, false);
                    cv.text_clip(Font::Semibold, 12., Rect::new(cr.x + 16., cr.y + 42., cr.w - 32., 18.), p.accent, badge, false);
                    cv.text_clip(Font::Regular, 12.5, Rect::new(cr.x + 16., cr.y + 72., cr.w - 32., 22.), p.fg, desc1, false);
                    cv.text_clip(Font::Regular, 12., Rect::new(cr.x + 16., cr.y + 98., cr.w - 32., 48.), p.muted, desc2, false);
                    if hov && inp.clicked {
                        self.settings.watch.device_mode = mode;
                    }
                }

                // Bluetooth Adapter Health check strip
                let bt_r = Rect::new(x, body_y + 186., w, 58.);
                cv.rounded(bt_r, 14., p.raised, 255);
                cv.ring(bt_r, 14., 1.0, p.line);
                let bt_ok = self.bt_health.optimal;
                let bt_col = if bt_ok { p.ok } else { p.warn };
                cv.dot(bt_r.x + 18., bt_r.y + 29., 4.5, bt_col);
                let bt_title = tr(lang, if bt_ok {
                    "BT Health: Optimal"
                } else if self.bt_health.adapters_power_saving > 0 {
                    "BT Power-Save Active"
                } else {
                    "BT Service Manual"
                });
                cv.text_clip(Font::Semibold, 13.5, Rect::new(bt_r.x + 32., bt_r.y + 10., bt_r.w - 170., 20.), p.fg, bt_title, false);
                cv.text_clip(
                    Font::Regular,
                    12.,
                    Rect::new(bt_r.x + 32., bt_r.y + 32., bt_r.w - 170., 18.),
                    p.muted,
                    tr(lang, if bt_ok {
                        "Windows Bluetooth power management looks healthy."
                    } else {
                        "Windows BT power-saving can drop watch connections."
                    }),
                    false,
                );
                if !bt_ok
                    && draw_btn(cv, p, Rect::new(bt_r.x + bt_r.w - 134., bt_r.y + 13., 122., 32.), tr(lang, "Fix BT (UAC)"), true, false, inp)
                {
                    action = UiAction::OptimizeBluetooth;
                }
            }
            _ => {
                // Step 3: Quick Focus Toggles
                let cw = (w - 14.) * 0.5;
                let ch = 92.;
                let vrc_on = self.settings.osc.flags.has(OscFlags::CHATBOX);
                let gest_on = self.settings.gesture.enabled;
                let start_on = self.startup;
                let mini_on = crate::mini_widget::is_open();

                let cards = [
                    (
                        tr(lang, "VRChat OSC & Chatbox 2.0"),
                        tr(lang, "Live BPM, HRV, HeartSpike & track chatbox"),
                        vrc_on,
                    ),
                    (
                        tr(lang, "Wrist gestures"),
                        tr(lang, "Double-twist / shake for mic mute or media"),
                        gest_on,
                    ),
                    (
                        tr(lang, "Start with Windows"),
                        tr(lang, "Launch quietly into the Windows system tray"),
                        start_on,
                    ),
                    (
                        tr(lang, "Mini-Widget"),
                        tr(lang, "Compact always-on-top Liquid Glass BPM capsule"),
                        mini_on,
                    ),
                ];

                for (i, (head, desc, on)) in cards.into_iter().enumerate() {
                    let col = (i % 2) as f32;
                    let row = (i / 2) as f32;
                    let cr = Rect::new(x + col * (cw + 14.), body_y + 10. + row * (ch + 14.), cw, ch);
                    cv.register(cr);
                    let hov = cr.contains(inp.mx, inp.my);
                    let fill = if on {
                        theme::blend(p.raised, p.accent, 0.16)
                    } else if hov {
                        theme::blend(p.raised, p.fg, 0.05)
                    } else {
                        p.raised
                    };
                    cv.rounded(cr, 14., fill, 255);
                    cv.ring(cr, 14., if on { 1.6 } else { 1.0 }, if on { p.accent } else { p.line });
                    cv.text_clip(Font::Semibold, 14., Rect::new(cr.x + 16., cr.y + 16., cr.w - 76., 22.), p.fg, head, false);
                    cv.text_clip(Font::Regular, 12., Rect::new(cr.x + 16., cr.y + 44., cr.w - 32., 34.), p.muted, desc, false);
                    let tag = tr(lang, if on { "On" } else { "Off" });
                    cv.text_clip(Font::Semibold, 12.5, Rect::new(cr.x + cr.w - 58., cr.y + 16., 44., 22.), if on { p.ok } else { p.muted }, tag, true);
                    if hov && inp.clicked {
                        match i {
                            0 => {
                                if vrc_on {
                                    self.settings.osc.flags.0 &= !OscFlags::CHATBOX;
                                } else {
                                    self.settings.osc.flags.0 |= OscFlags::CHATBOX | OscFlags::VRCOSC | OscFlags::NYADES;
                                }
                            }
                            1 => self.settings.gesture.enabled = !gest_on,
                            2 => action = UiAction::ToggleStartup,
                            _ => action = UiAction::ToggleMiniWidget,
                        }
                    }
                }
            }
        }

        // Footer controls
        let fy = card.y + card.h - 58.;
        cv.fill(Rect::new(x, fy - 14., w, 1.), p.line, 255);
        if draw_btn(cv, p, Rect::new(x, fy, 106., 38.), tr(lang, "Skip"), false, false, inp) {
            self.settings.onboarding_done = true;
            self.overlay = Overlay::None;
            return UiAction::Save;
        }
        if step_idx > 0
            && draw_btn(cv, p, Rect::new(card.x + card.w - 296., fy, 112., 38.), tr(lang, "Back"), false, false, inp)
        {
            self.overlay = Overlay::Onboarding(step_idx - 1);
            return UiAction::None;
        }
        let next_lbl = tr(lang, if step_idx < 2 { "Next →" } else { "Start using Pulse" });
        if draw_btn(cv, p, Rect::new(card.x + card.w - 174., fy, 144., 38.), next_lbl, true, false, inp) {
            if step_idx < 2 {
                self.overlay = Overlay::Onboarding(step_idx + 1);
                return UiAction::None;
            }
            self.settings.onboarding_done = true;
            self.overlay = Overlay::None;
            if self.settings.watch.device_mode == DeviceMode::BleHeartRate {
                self.go(Page::Device);
                return UiAction::Ble(crate::ble_hr::BleCmd::Scan);
            }
            return UiAction::Save;
        }

        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_wizard_advances_through_three_steps_and_completes() -> Result<(), String> {
        let mut cfg = Settings::default();
        cfg.onboarding_done = false;
        let mut ui = UiState::new(cfg, false);
        assert_eq!(ui.overlay, Overlay::Onboarding(0));

        let mut cv = Canvas::new()?;
        cv.begin(1220, 700, 1.0, 0);
        cv.origin = RAIL;
        let p = Paint::from(ui.settings.theme);
        let next_btn = InputState {
            mx: 40. + 660. - 100.,
            my: 112. + 476. - 40.,
            clicked: true,
            down: false,
            pressed: false,
            wheel: 0.,
            now: Instant::now(),
        };

        let _ = ui.draw_onboarding(&mut cv, p, 0, next_btn);
        assert_eq!(ui.overlay, Overlay::Onboarding(1));

        let _ = ui.draw_onboarding(&mut cv, p, 1, next_btn);
        assert_eq!(ui.overlay, Overlay::Onboarding(2));

        let act = ui.draw_onboarding(&mut cv, p, 2, next_btn);
        assert_eq!(ui.overlay, Overlay::None);
        assert!(ui.settings.onboarding_done);
        assert!(matches!(act, UiAction::Save));
        Ok(())
    }

    #[test]
    fn onboarding_skip_dismisses_and_saves() -> Result<(), String> {
        let mut cfg = Settings::default();
        cfg.onboarding_done = false;
        let mut ui = UiState::new(cfg, false);
        let mut cv = Canvas::new()?;
        cv.begin(1220, 700, 1.0, 0);
        cv.origin = RAIL;
        let p = Paint::from(ui.settings.theme);
        let skip_btn = InputState {
            mx: 40. + 70.,
            my: 112. + 476. - 40.,
            clicked: true,
            down: false,
            pressed: false,
            wheel: 0.,
            now: Instant::now(),
        };
        let act = ui.draw_onboarding(&mut cv, p, 0, skip_btn);
        assert_eq!(ui.overlay, Overlay::None);
        assert!(ui.settings.onboarding_done);
        assert!(matches!(act, UiAction::Save));
        Ok(())
    }
}
