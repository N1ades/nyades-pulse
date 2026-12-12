//! One list controls the event sources. The right-edge inspector edits and tests
//! the selected address. The watch policy never changes with selection.
use super::liquid::{muted_button, segment, toggle};
use super::*;
use crate::contact::{Trigger, simulate};
use Font::{Regular as R, Semibold as B};
pub(super) const ALERT_SWITCH: Rect = Rect::new(330., 399., 171., 34.);
pub(super) const SIM: Rect = Rect::new(570., 377., 151., 34.);
pub(super) const TEST: Rect = Rect::new(570., 518., 151., 34.);
pub(super) const ROW_TOP: f32 = 115.;
pub(super) const ROW_STEP: f32 = 32.;
impl UiState {
    pub(super) fn page_contacts(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        _: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let x = 34.;
        let width = 467.;
        let n = self
            .settings
            .contact
            .zones
            .iter()
            .filter(|z| z.enabled)
            .count();
        let body = super::liquid::rail_paint(p);
        cv.text(B, 17., x, 81., body.fg, "Touch zones");
        cv.text(
            R,
            13.,
            x + 120.,
            84.,
            body.muted,
            &format!("{n} of 8 enabled"),
        );
        cv.text(R, 13., 340., 84., body.fg, "Input port");
        self.input(
            cv,
            p,
            EditField::ContactPort,
            Rect::new(415., 75., 86., 30.),
            &self.settings.contact.port.to_string(),
            "9001",
            inp,
        );
        for (i, (name, _)) in BODY_ZONES.iter().enumerate() {
            let row = Rect::new(24., ROW_TOP + ROW_STEP * i as f32, 487., 30.);
            let pick = Rect::new(row.x, row.y, 441. - row.x, row.h);
            let sw = Rect::new(441., row.y, 60., row.h);
            cv.register(pick);
            let selected = i == self.touch_zone;
            let hover = pick.contains(inp.mx, inp.my);
            if hover && !selected {
                cv.rounded(row, 8., p.fg, 13);
            }
            if selected && !self.expanded {
                cv.rounded(row, 8., p.accent, 255);
            }
            let fg = if selected { p.on_accent } else { body.fg };
            let cy = row.y + 15.;
            cv.text(if selected { B } else { R }, 14., x + 8., cy - 7., fg, name);
            let zone = &mut self.settings.contact.zones[i];
            if selected {
                cv.polyline(
                    &[(406., cy - 4.), (410., cy), (406., cy + 4.)],
                    1.5,
                    fg,
                    false,
                );
            }
            let change = toggle(cv, p, sw, "", zone.enabled, inp);
            if change {
                zone.enabled = !zone.enabled;
            }
            if change || (hover && inp.clicked && !selected) {
                self.touch_zone = i;
                self.touch_demo = None;
                self.test_capture = None;
            }
        }
        cv.fill(Rect::new(x, 388., width, 1.), p.fg, 32);
        cv.text(B, 17., x, 407., body.fg, "All enabled zones");
        let active = self.settings.contact.active;
        if toggle(cv, p, ALERT_SWITCH, "Watch alerts", active, inp) {
            self.settings.contact.active = !active;
        }
        cv.text(
            R,
            13.,
            x,
            437.,
            body.muted,
            "When should the watch notify you?",
        );
        let choices = [Trigger::Touch, Trigger::Release, Trigger::Both];
        let selected = choices
            .iter()
            .position(|v| *v == self.settings.contact.trigger)
            .unwrap_or_default();
        if let Some(n) = segment(
            cv,
            p,
            Rect::new(x, 463., width, 33.),
            &["On touch", "On release", "Both"],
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
                "Threshold (%)",
                EditField::ContactThreshold,
                cfg.threshold_pct.to_string(),
                "25–90",
            ),
            (
                "Min. hold (ms)",
                EditField::ContactHold,
                cfg.hold_ms.to_string(),
                "0–2000",
            ),
            (
                "Cooldown (ms)",
                EditField::ContactCooldown,
                cfg.cooldown_ms.to_string(),
                "1000–15000",
            ),
        ];
        for (n, (label, field, value, hint)) in fields.into_iter().enumerate() {
            let xx = x + n as f32 * (w + 16.);
            cv.text(Font::Regular, 13.5, xx, 516., p.muted, label);
            self.input(cv, p, field, Rect::new(xx, 538., w, 32.), &value, hint, inp);
        }

        cv.text(
            R,
            13.,
            x,
            587.,
            body.muted,
            "A held touch doesn’t repeat. All zones and tests share one cooldown.",
        );
        cv.text(
            R,
            13.,
            x,
            614.,
            body.muted,
            "Local input only. Match the port to VRChat’s OSC output.",
        );
        // The inspector is anchored to the edge of the document. No card
        // inside a card and no glass between the field and the keyboard.
        let x = 570.;
        let width = 380.;
        let right = x + width;
        let i = self.touch_zone;
        let name = BODY_ZONES[i].0;
        let zone = self.settings.contact.zones[i].clone();
        cv.fill(Rect::new(539., 70., 1., 580.), p.fg, 34);
        cv.text(B, 21., x, 86., p.fg, name);
        let mode = if zone.enabled {
            "Receiver on"
        } else {
            "Receiver off"
        };
        let tag = right - cv.measure(R, 13., mode);
        cv.text(R, 13., tag, 91., body.muted, mode);
        cv.dot(
            tag - 10.,
            98.,
            3.5,
            if zone.enabled { p.ok } else { p.muted },
        );
        cv.text(B, 13., x, 132., body.fg, "VRChat Contact Receiver");
        self.input(
            cv,
            p,
            EditField::ContactAddress(i),
            Rect::new(x, 155., width, 34.),
            &zone.address,
            "/avatar/parameters/…",
            inp,
        );
        cv.text(R, 13., x, 225., body.fg, "Input level");
        cv.text_clip(
            R,
            13.,
            Rect::new(right - 140., 220., 140., 23.),
            body.muted,
            &format!("Threshold  {}%", self.settings.contact.threshold_pct),
            true,
        );
        let recent = snap.feedback.observed.filter(|(z, _, at)| {
            *z == i && inp.now.saturating_duration_since(*at) < Duration::from_secs(8)
        });
        let level = recent.map_or(0., |(_, level, _)| level.clamp(0., 1.));
        let meter = Rect::new(x, 256., width, 6.);
        cv.rounded(meter, 3., theme::blend(p.panel, p.fg, 0.53), 255);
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
            _ if !zone.enabled => (
                "This zone is off. You can still test it here.".into(),
                p.muted,
            ),
            _ if recent.is_some() => (
                format!(
                    "Last input: {:.0}%   ·   Touch at {}%",
                    level * 100.,
                    self.settings.contact.threshold_pct
                ),
                p.fg,
            ),
            ContactStatus::WatchOffline => (
                "Your watch is offline. Touch rules can still run.".into(),
                p.warn,
            ),
            ContactStatus::Disabled => {
                ("Turn on watch alerts or a rule to listen.".into(), p.muted)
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
            Rect::new(x, 271., width, 27.),
            color,
            &caption,
            false,
        );

        cv.fill(Rect::new(x, 315., width, 1.), p.fg, 29);
        cv.text(B, 16., x, 335., body.fg, "Local preview");
        let sim = SIM;
        if draw_btn(cv, p, sim, "Simulate touch", false, false, inp) {
            let cfg = &self.settings.contact;
            self.touch_demo = Some(match simulate(cfg, i) {
                Some(title) => format!("{name}  ·  {} ms  ·  {title}", cfg.hold_ms),
                None => "Check receiver address".into(),
            });
            self.set_info("Simulated locally. No watch notification or OSC packet was sent.");
        }
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, sim.y + 40., width, 25.),
            p.muted,
            self.touch_demo
                .as_deref()
                .unwrap_or("Tests the selected zone even when it’s off."),
            false,
        );

        cv.fill(Rect::new(x, 454., width, 1.), p.fg, 29);
        cv.text(
            B,
            16.,
            x,
            474.,
            body.fg,
            if cfg!(feature = "study") {
                "Demo watch"
            } else {
                "Watch notification"
            },
        );
        let test = TEST;
        let ready = snap
            .watch
            .link
            .connected()
            .filter(|c| c.ready_for_contact_alert());
        let wait = snap.feedback.cooldown_ms;
        let device = ready.filter(|_| wait == 0).map(|w| (i, w.mac_str.clone()));
        if inp.pressed || self.test_capture != device {
            self.test_capture = if inp.pressed && test.contains(inp.mx, inp.my) {
                device.clone()
            } else {
                None
            };
        }
        let label = if wait > 0 {
            format!("Wait {:.1} s", f32::from(wait) / 1000.)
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
        let help = if cfg!(feature = "study") {
            if ready.is_none() {
                "Connect the demo watch first."
            } else {
                "Simulated. No notification sent."
            }
        } else if ready.is_none() {
            "Connect an idle D3 for a real test."
        } else {
            "Sends one real watch notification."
        };

        cv.text_clip(
            R,
            13.,
            Rect::new(x, test.y + 39., width, 25.),
            body.muted,
            help,
            false,
        );
        if send {
            return UiAction::TestTouch(i);
        }
        let footer = if cfg!(feature = "study") {
            "For this simulation only."
        } else {
            "Uses your D3 notification settings."
        };
        cv.text(R, 13., x, 618., body.muted, footer);
        if draw_btn(
            cv,
            p,
            Rect::new(right - 104., 606., 104., 36.),
            "Save",
            true,
            false,
            inp,
        ) {
            return UiAction::Save;
        }
        UiAction::None
    }
}
