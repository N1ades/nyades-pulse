//! The avatar owns selection. Changing the view or inspecting a receiver
//! never enables it, changes the watch policy or sends a notification.
mod figure;
use super::liquid::{muted_button, segment, toggle};
use super::*;
use crate::contact::{Trigger, simulate};
use Font::{Regular as R, Semibold as B};

const MAP_WIDTH: f32 = 388.;
const DIVIDER: f32 = 34. + MAP_WIDTH + 30.;
const SETTINGS_X: f32 = DIVIDER + 30.;
const SETTINGS_WIDTH: f32 = 950. - SETTINGS_X;
const ACTION_WIDTH: f32 = (SETTINGS_WIDTH - 14.) * 0.5;
pub(super) const ALERT_SWITCH: Rect = Rect::new(SETTINGS_X, 385., SETTINGS_WIDTH, 34.);
pub(super) const ZONE_SWITCH: Rect = Rect::new(822., 76., 128., 34.);
pub(super) const SIM: Rect = Rect::new(SETTINGS_X, 274., ACTION_WIDTH, 36.);
pub(super) const TEST: Rect = Rect::new(950. - ACTION_WIDTH, 274., ACTION_WIDTH, 36.);
const VIEW: Rect = Rect::new(34. + MAP_WIDTH - 166., 76., 166., 34.);

#[derive(Default)]
pub(super) struct BodyMap {
    back: bool,
    figure: figure::Figure,
    pub(super) ripple: Option<Instant>,
}

#[derive(Clone, Copy)]
struct ZoneButton {
    zone: usize,
    rect: Rect,
}

impl ZoneButton {
    fn layout(back: bool) -> [Self; 7] {
        // Keep the grid fixed when turning the asymmetric avatar around.
        let button = |zone, offset: f32, y: f32| Self {
            zone,
            rect: Rect::new(figure::CENTER + offset - 59., y - 18., 118., 36.),
        };
        let (hands, feet) = if back {
            ([4, 5], [6, 7])
        } else {
            ([5, 4], [7, 6])
        };
        [
            button(0, 0., 160.),
            button(if back { 2 } else { 1 }, 0., 232.),
            button(3, 0., 304.),
            button(hands[0], -124., 352.),
            button(hands[1], 124., 352.),
            button(feet[0], -68., 568.),
            button(feet[1], 68., 568.),
        ]
    }

    fn paint(
        self,
        cv: &mut Canvas,
        p: Paint,
        selected: bool,
        enabled: bool,
        live: bool,
        inp: InputState,
    ) -> bool {
        let Self { zone, rect } = self;
        let name = BODY_ZONES[zone].0;
        #[cfg(feature = "rust-glass-ui")]
        if cv.split && cv.glass[4] < 0.36 {
            cv.cut_ink(rect);
        }
        let clicked = draw_btn(cv, p, rect, name, selected, false, inp);
        if enabled {
            // Draw the mark in the leading padding. No symbol font or
            // separate hit target, and the name stays centred.
            let x = rect.x + (rect.w - cv.measure(B, 14., name)) * 0.25 + 2.;
            let y = rect.y + rect.h * 0.5;
            let ink = if !selected {
                p.accent
            } else if cv.origin > 0. && cv.glass[4] < 0.36 {
                p.fg
            } else {
                p.on_accent
            };
            cv.polyline(
                &[(x - 4.5, y), (x - 1.4, y + 3.2), (x + 4.8, y - 3.4)],
                2.,
                ink,
                false,
            );
        }
        if live {
            let rim = rect.inflate(2.5);
            cv.ring(rim, rim.h * 0.5, 1.8, p.ok);
        }
        clicked
    }
}

impl UiState {
    fn select_zone(&mut self, zone: usize) {
        if self.touch_zone != zone {
            self.touch_zone = zone;
            self.touch_demo = None;
            self.test_capture = None;
        }
    }

    fn zone_map(&mut self, cv: &mut Canvas, p: Paint, snap: &AppSnapshot, inp: InputState) {
        let n = self
            .settings
            .contact
            .zones
            .iter()
            .filter(|z| z.enabled)
            .count();
        let lang = self.settings.language;
        cv.text(B, 17., 34., 81., p.fg, crate::i18n::tr(lang, "Avatar"));
        cv.text(
            R,
            13.,
            34.,
            106.,
            p.muted,
            &crate::i18n::zones_enabled(lang, n),
        );
        let views = [
            crate::i18n::tr(lang, "Front"),
            if lang == crate::i18n::Lang::En {
                "Back"
            } else {
                crate::i18n::tr(lang, "Back side")
            },
        ];
        if let Some(view) = segment(
            cv,
            p,
            VIEW,
            &views,
            usize::from(self.touch_map.back),
            inp,
        ) && (view == 1) != self.touch_map.back
        {
            self.touch_map.back = view == 1;
            self.select_zone(if self.touch_map.back { 2 } else { 1 });
        }
        let back = self.touch_map.back;
        self.touch_map.figure.draw(cv, p, back);
        let buttons = ZoneButton::layout(back);
        if let Some(start) = self.touch_map.ripple {
            let t = inp.now.saturating_duration_since(start).as_secs_f32() / 0.6;
            if p.still || self.touch_demo.is_none() || t >= 1. {
                self.touch_map.ripple = None;
            } else if let Some(button) = buttons.iter().find(|b| b.zone == self.touch_zone) {
                let rim = button.rect.inflate(2. + 8. * t * (2. - t));
                cv.ring_alpha(rim, rim.h * 0.5, 1.8, p.accent, (220. * (1. - t)) as u8);
            }
        }
        for button in buttons {
            let enabled = self.settings.contact.zones[button.zone].enabled;
            let live = enabled
                && snap.feedback.observed.is_some_and(|(zone, value, at)| {
                    zone == button.zone
                        && value > 0. && value * 100. >= f32::from(self.settings.contact.threshold_pct)
                        && inp.now.saturating_duration_since(at) < Duration::from_secs(8)
                });
            if button.paint(cv, p, button.zone == self.touch_zone, enabled, live, inp) {
                self.select_zone(button.zone);
            }
        }
        cv.fill(Rect::new(34., 603., MAP_WIDTH, 1.), p.fg, 28);
        cv.text(B, 14., 34., 620., p.fg, crate::i18n::tr(lang, "Input port"));
        self.input(
            cv,
            p,
            EditField::ContactPort,
            Rect::new(112., 611., 70., 32.),
            &self.settings.contact.port.to_string(),
            "9001",
            inp,
        );
        cv.text(
            R,
            13.,
            196.,
            621.,
            p.muted,
            "Match VRChat’s local OSC output port.",
        );
    }

    pub(super) fn page_contacts(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        _: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        self.zone_map(cv, p, snap, inp);
        let body = super::liquid::rail_paint(p);
        let x = SETTINGS_X;
        let width = SETTINGS_WIDTH;
        let right = x + width;
        let i = self.touch_zone;
        let name = BODY_ZONES[i].0;
        cv.fill(Rect::new(DIVIDER, 70., 1., 580.), p.fg, 34);
        cv.text(B, 22., x, 81., p.fg, name);
        let lang = self.settings.language;
        let zone = &mut self.settings.contact.zones[i];
        if toggle(cv, p, ZONE_SWITCH, crate::i18n::tr(lang, "Enable zone"), zone.enabled, inp) {
            zone.enabled = !zone.enabled;
            self.touch_demo = None;
            self.test_capture = None;
        }
        let zone = zone.clone();
        cv.text(B, 13., x, 117., body.fg, crate::i18n::tr(lang, "VRChat Contact Receiver"));
        let haptic_lbl = format!(
            "{}: {}",
            crate::i18n::tr(lang, "Haptic"),
            crate::i18n::tr(lang, zone.haptic.label())
        );
        if draw_btn(
            cv,
            p,
            Rect::new(right - 190., 111., 190., 24.),
            &haptic_lbl,
            false,
            false,
            inp,
        ) {
            self.settings.contact.zones[i].haptic = zone.haptic.next();
            self.touch_demo = None;
        }
        self.input(
            cv,
            p,
            EditField::ContactAddress(i),
            Rect::new(x, 140., width, 34.),
            &zone.address,
            "/avatar/parameters/…",
            inp,
        );
        cv.text(R, 13., x, 193., body.fg, crate::i18n::tr(lang, "Input level"));
        let limit = format!("Threshold {}%", self.settings.contact.threshold_pct);
        cv.text(
            R,
            13.,
            right - cv.measure(R, 13., &limit),
            193.,
            p.muted,
            &limit,
        );
        let recent = snap.feedback.observed.filter(|(z, _, at)| {
            *z == i && inp.now.saturating_duration_since(*at) < Duration::from_secs(8)
        });
        let level = recent.map_or(0., |(_, level, _)| level.clamp(0., 1.));
        let meter = Rect::new(x, 218., width, 6.);
        cv.rounded(meter, 3., theme::blend(p.panel, p.fg, 0.26), 255);
        cv.rounded(
            Rect::new(x, meter.y, level * meter.w, 6.),
            3.,
            p.accent,
            255,
        );
        let threshold = x + f32::from(self.settings.contact.threshold_pct) * width / 100.;
        cv.rounded(
            Rect::new(threshold - 1., meter.y - 3., 2., 12.),
            1.,
            p.fg,
            255,
        );
        let (caption, color) = match snap.feedback.status {
            ContactStatus::Conflict => (
                "Input and output ports must be different.".to_owned(),
                p.err,
            ),
            ContactStatus::Echo => (
                "This path is used by an output. Change the receiver.".into(),
                p.err,
            ),
            ContactStatus::PortUnavailable => (
                "Input port in use. Choose another local port.".into(),
                p.err,
            ),
            ContactStatus::NoZones => ("Switch on the zones you want to use.".into(), p.muted),
            _ if !zone.enabled => ("Enable this zone to receive touches.".into(), p.muted),
            _ if recent.is_some() => (format!("Last input  {:.0}%", level * 100.), p.fg),
            ContactStatus::WatchOffline => (
                match snap.watch.link.contact_target() {
                    Ok(_) => "Checking watch readiness.".into(),
                    Err(reason) => format!("{reason}."),
                },
                p.warn,
            ),
            ContactStatus::Disabled => {
                ("Turn on watch alerts to listen.".into(), p.muted)
            }
            ContactStatus::Listening => (
                if cfg!(feature = "study") {
                    "Simulated receiver. No UDP listener."
                } else {
                    "Waiting for a release, then a new touch."
                }
                .into(),
                p.ok,
            ),
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x, 230., width, 27.),
            color,
            &caption,
            false,
        );

        let sim = SIM;
        if draw_btn(cv, p, sim, crate::i18n::tr(lang, "Simulate touch"), false, false, inp) {
            let cfg = &self.settings.contact;
            let preview = simulate(cfg, i);
            self.touch_map.ripple = (preview.is_some() && !p.still).then_some(inp.now);
            self.touch_demo = Some(match preview {
                Some(title) => format!("{title}  ·  {} ms", cfg.hold_ms),
                None => "Check receiver address".into(),
            });
            self.set_info("Simulated locally. No watch notification or OSC packet was sent.");
        }
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, sim.y + 42., sim.w, 25.),
            p.muted,
            self.touch_demo.as_deref().unwrap_or("Local preview only"),
            true,
        );

        let test = TEST;
        let target = snap.watch.link.contact_target();
        let wait = if target.is_ok() { snap.feedback.cooldown_ms } else { 0 };
        let device = target.ok().filter(|_| wait == 0)
            .map(|w| (i, w.mac_str.clone(), w.layout_session));
        if inp.pressed || self.test_capture != device {
            self.test_capture = if inp.pressed && test.contains(inp.mx, inp.my) {
                device.clone()
            } else {
                None
            };
        }
        let label = if wait > 0 {
            if wait < 1000 {
                format!("Wait {wait} ms")
            } else if wait < 60_000 {
                format!("Wait {}.{} s", wait / 1000, (wait % 1000) / 100)
            } else if wait < 86_400_000 {
                format!("Wait {} min", wait.div_ceil(60_000))
            } else {
                format!("Wait {} d", wait.div_ceil(86_400_000))
            }
        } else {
            if cfg!(feature = "study") {
                "Preview D3 test"
            } else {
                "Send D3 test"
            }
            .into()
        };
        let allowed = device.is_some() && (self.focus.focused(test) || self.test_capture == device);
        let send = if device.is_some() {
            draw_btn(cv, p, test, &label, false, false, inp) && allowed
        } else {
            muted_button(cv, p, test, &label);
            false
        };
        if !inp.down {
            self.test_capture = None;
        }
        let help = match target {
            Err(_) if cfg!(feature = "study") => "Connect the demo D3",
            Err(reason) => reason,
            Ok(_) if cfg!(feature = "study") => "Simulated notification",
            Ok(_) if wait > 0 => "Watch alert cooldown",
            Ok(_) => "One notification · not a call",
        };

        cv.text_clip(
            R,
            13.,
            Rect::new(test.x, test.y + 42., test.w, 25.),
            p.muted,
            help,
            true,
        );
        if send && let Ok(watch) = target {
            return UiAction::TestTouch(i, watch.layout_session);
        }
        cv.fill(Rect::new(x, 371., width, 1.), p.fg, 32);
        cv.text(B, 17., x, 394., body.fg, crate::i18n::tr(lang, "Watch alerts"));
        let active = self.settings.contact.active;
        if toggle(cv, p, ALERT_SWITCH, "", active, inp) {
            self.settings.contact.active = !active;
        }
        cv.text(R, 13., x, 425., body.muted, crate::i18n::tr(lang, "Applies to all enabled zones."));
        let choices = [Trigger::Touch, Trigger::Release, Trigger::Both];
        let selected = choices
            .iter()
            .position(|v| *v == self.settings.contact.trigger)
            .unwrap_or_default();
        let trig_labels = [
            crate::i18n::tr(lang, "On touch"),
            crate::i18n::tr(lang, "On release"),
            crate::i18n::tr(lang, "Both"),
        ];
        if let Some(n) = segment(
            cv,
            p,
            Rect::new(x, 449., width, 33.),
            &trig_labels,
            selected,
            inp,
        ) {
            self.settings.contact.trigger = choices[n];
            self.touch_demo = None;
        }
        let w = (width - 32.) / 3.;
        let cfg = &self.settings.contact;
        let fields = [
            (
                crate::i18n::tr(lang, "Threshold (%)"),
                EditField::ContactThreshold,
                cfg.threshold_pct.to_string(),
                "0–100",
            ),
            (
                crate::i18n::tr(lang, "Min. hold (ms)"),
                EditField::ContactHold,
                cfg.hold_ms.to_string(),
                "0 = immediately",
            ),
            (
                crate::i18n::tr(lang, "Cooldown (ms)"),
                EditField::ContactCooldown,
                cfg.cooldown_ms.to_string(),
                "0 = no delay",
            ),
        ];
        for (n, (label, field, value, hint)) in fields.into_iter().enumerate() {
            let xx = x + n as f32 * (w + 16.);
            cv.text(Font::Regular, 13.5, xx, 500., p.muted, label);
            self.input(cv, p, field, Rect::new(xx, 522., w, 32.), &value, hint, inp);
        }

        cv.text(
            R,
            13.,
            x,
            569.,
            body.muted,
            "Cooldown 0 = no delay. A held touch won’t repeat.",
        );
        if draw_btn(cv,p,Rect::new(x,606.,186.,36.),crate::i18n::tr(lang, "Test call vibration"),false,false,inp) {
            self.open_call_sheet();
            return UiAction::None;
        }
        if draw_btn(
            cv,
            p,
            Rect::new(x + 196., 606., 158., 36.),
            crate::i18n::tr(lang, "VRCFury prefab"),
            false,
            false,
            inp,
        ) {
            return UiAction::ExportVrcFury;
        }
        if draw_btn(
            cv,
            p,
            Rect::new(right - 104., 606., 104., 36.),
            crate::i18n::tr(lang, "Save"),
            true,
            false,
            inp,
        ) {
            return UiAction::Save;
        }
        UiAction::None
    }
}
