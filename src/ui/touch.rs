//! Touch settings belong to the receiver and watch independently.
//! The simulation below has no runtime, socket or watch handle.
use super::liquid::{muted_button, segment, toggle};
use super::*;
use crate::contact::{Trigger, simulate};

impl UiState {
    pub(super) fn page_contacts(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        r: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let list = Rect::new(r.x, r.y, 254., r.h);
        if p.solid {
            cv.rounded(list, 25., p.panel, 255);
        }
        let orig = p;
        let p = super::liquid::rail_paint(p);
        let x = list.x + 18.;
        let y = r.y;
        let n = self
            .settings
            .contact
            .zones
            .iter()
            .filter(|z| z.enabled)
            .count();
        cv.text(Font::Semibold, 19., x, y + 17., p.fg, "Touch zones");
        cv.text(
            Font::Regular,
            14.,
            list.x + 187.,
            y + 21.,
            p.muted,
            &format!("{n} of 8"),
        );
        for (i, (name, _)) in BODY_ZONES.iter().enumerate() {
            let item = Rect::new(list.x + 9., y + 55. + i as f32 * 46., list.w - 18., 42.);
            let pick = Rect::new(item.x, item.y, item.w - 60., item.h);
            let sw = Rect::new(item.x + item.w - 55., item.y, 47., item.h);
            cv.register(pick);
            let selected = i == self.touch_zone;
            let hover = pick.contains(inp.mx, inp.my);
            let fg = super::liquid::list_item(cv, p, item, selected, hover);
            cv.text_clip(
                Font::Semibold,
                15.,
                Rect::new(pick.x + 14., pick.y, pick.w - 16., pick.h),
                fg,
                name,
                false,
            );
            if hover && inp.clicked && !selected {
                self.touch_zone = i;
                self.touch_demo = None;
                self.test_capture = None;
            }
            let zone = &mut self.settings.contact.zones[i];
            if toggle(cv, p, sw, "", zone.enabled, inp) {
                zone.enabled = !zone.enabled;
                self.touch_zone = i;
                self.touch_demo = None;
                self.test_capture = None;
            }
        }
        let bottom = y + 433.;
        cv.fill(Rect::new(x, bottom, list.w - 36., 1.), p.line, 255);
        cv.text(Font::Semibold, 14., x, bottom + 23., p.fg, "Input port");
        self.input(
            cv,
            orig,
            EditField::ContactPort,
            Rect::new(list.x + 143., bottom + 13., 94., 37.),
            &self.settings.contact.port.to_string(),
            "9001",
            inp,
        );
        cv.text(
            Font::Regular,
            13.,
            x,
            bottom + 58.,
            p.muted,
            "Match VRChat’s OSC output.",
        );
        cv.text(
            Font::Regular,
            13.,
            x,
            bottom + 79.,
            p.muted,
            "Local only  ·  127.0.0.1",
        );

        let p = orig;
        let panel = Rect::new(list.x + list.w + 12., y, r.w - list.w - 12., r.h);
        cv.rounded(panel, 25., p.panel, 255);
        let x = panel.x + 23.;
        let width = panel.w - 46.;
        let right = x + width;
        let i = self.touch_zone;
        let name = BODY_ZONES[i].0;
        let zone = self.settings.contact.zones[i].clone();
        cv.text(Font::Semibold, 25., x, y + 15., p.fg, name);
        let badge = x + cv.measure(Font::Semibold, 25., name) + 16.;
        cv.dot(
            badge,
            y + 32.,
            3.5,
            if zone.enabled { p.ok } else { p.muted },
        );
        cv.text(
            Font::Regular,
            14.,
            badge + 11.,
            y + 23.,
            p.muted,
            if zone.enabled {
                "Receiver on"
            } else {
                "Receiver off"
            },
        );
        let active = self.settings.contact.active;
        if toggle(
            cv,
            p,
            Rect::new(right - 162.,y + if self.expanded{175.}else{13.},162.,38.),
            "Watch alerts",
            active,
            inp,
        ) {
            self.settings.contact.active = !active;
        }
        cv.text(
            Font::Regular,
            14.,
            x,
            y + 61.,
            p.muted,
            "Contact Receiver address in VRChat",
        );
        self.input(
            cv,
            p,
            EditField::ContactAddress(i),
            Rect::new(x, y + 84., width, 39.),
            &zone.address,
            "/avatar/parameters/…",
            inp,
        );
        let recent = snap.feedback.observed.filter(|(z, _, at)| {
            *z == i && inp.now.saturating_duration_since(*at) < Duration::from_secs(8)
        });
        let level = recent.map_or(0., |(_, level, _)| level.clamp(0., 1.));
        let meter = Rect::new(x, y + 140., 120., 6.);
        cv.rounded(meter, 3., p.raised, 255);
        cv.rounded(
            Rect::new(x, meter.y, level * meter.w, 6.),
            3.,
            p.accent,
            255,
        );
        let threshold = x + f32::from(self.settings.contact.threshold_pct) * 1.2;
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
                "A zone uses a Pulse output path. Change the receiver.".into(),
                p.err,
            ),
            ContactStatus::PortUnavailable => (
                "Input port in use. Choose another local port.".into(),
                p.err,
            ),
            ContactStatus::NoZones => ("Switch on the zones you want to use.".into(), p.muted),
            _ if !zone.enabled => (
                "Enable this zone for live input. You can still simulate it.".into(),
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
                "Watch unavailable. OSC rules can still receive touches.".into(),
                p.warn,
            ),
            ContactStatus::Disabled => {
                ("Turn on watch alerts or a rule to listen.".into(), p.muted)
            }
            ContactStatus::Listening => ("Listening for a release, then a new touch.".into(), p.ok),
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x + 136., y + 128., width - 136., 29.),
            color,
            &caption,
            false,
        );
        cv.fill(Rect::new(x, y + 171., width, 1.), p.line, 255);
        cv.text(Font::Semibold, 19., x, y + 188., p.fg, "Watch behavior");
        cv.text(
            Font::Regular,
            13.,
            x + 159.,
            y + 194.,
            p.muted,
            "Applies to all enabled zones",
        );
        let choices = [Trigger::Touch, Trigger::Release, Trigger::Both];
        let selected = choices
            .iter()
            .position(|v| *v == self.settings.contact.trigger)
            .unwrap_or_default();
        if let Some(n) = segment(
            cv,
            p,
            Rect::new(x, y + 223., width, 36.),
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
            cv.text(Font::Regular, 13.5, xx, y + 274., p.muted, label);
            self.input(
                cv,
                p,
                field,
                Rect::new(xx, y + 298., w, 36.),
                &value,
                hint,
                inp,
            );
        }
        cv.text(
            Font::Regular,
            13.5,
            x,
            y + 345.,
            p.muted,
            "Cooldown is shared across zones and tests. A held touch won’t repeat.",
        );
        cv.fill(Rect::new(x, y + 376., width, 1.), p.line, 255);

        let sim = Rect::new(x, y + 392., 172., 40.);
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
            Rect::new(x, sim.y + 43., 302., 25.),
            p.muted,
            self.touch_demo
                .as_deref()
                .unwrap_or("Local preview only. Nothing is sent."),
            false,
        );

        let test = Rect::new(right - 174., sim.y, 174., 40.);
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
            if cfg!(feature="study"){"Preview D3 test"}else{"Send D3 test"}.into()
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
        let help = if cfg!(feature="study"){if ready.is_none() {"Connect the demo watch first."}else{"Simulated. No notification sent."}}else if ready.is_none() {
            "Connect an idle D3 for a real test."
        } else {
            "Sends one real watch notification."
        };
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(right - 241., sim.y + 43., 241., 25.),
            p.muted,
            help,
            true,
        );
        if send {
            return UiAction::TestTouch(i);
        }
        let start = y + 485.;
        cv.text(
            Font::Regular,
            13.5,
            x,
            start,
            p.fg,
            if cfg!(feature="study"){"The watch and receiver are simulated."}else{"Vibration follows your D3 notification settings."},
        );
        cv.text(
            Font::Regular,
            13.,
            x,
            start + 22.,
            p.muted,
            if cfg!(feature="study"){"Save keeps changes only for this session."}else{"Check wrist detection and Do Not Disturb on the watch."},
        );
        if draw_btn(
            cv,
            p,
            Rect::new(right - 122., start, 122., 39.),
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
