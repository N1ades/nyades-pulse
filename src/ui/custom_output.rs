//! Fixed output packs and user parameters share one ordered list. Nothing
//! here sends a packet: changes belong to Settings, just like the OSC header.
use super::*;
use crate::config::{CustomRoute, MetricSource, OscParamType};
use crate::osc::{custom_address, pack_writes};

const ROWS: usize = 7;
const PACKS: [(u16, &str, &str); 5] = [
    (
        OscFlags::VRCOSC,
        "VRCOSC",
        "Heart rate, average, connection and estimated beat",
    ),
    (
        OscFlags::NYADES,
        "Nyades",
        "HeartRateValue · HeartSpike · OffWrist",
    ),
    (
        OscFlags::CLASSIC,
        "Classic",
        "HR, HRPercent, floatHR, connection, beat and battery",
    ),
    (
        OscFlags::DIGITS,
        "Digits",
        "Separate hundreds, tens and ones for a BPM counter",
    ),
    (
        OscFlags::CHATBOX,
        "Chatbox",
        "Sends the message above to OSC chatbox",
    ),
];

fn signal(source: MetricSource) -> (&'static str, OscParamType) {
    use MetricSource as M;
    use OscParamType::{Bool, Float, Int};
    match source {
        M::BpmRaw => ("Heart rate · BPM", Int),
        M::BpmNormalised => ("BPM / norm max · 0 to 1", Float),
        M::BpmRange => ("BPM range · 0 to 1", Float),
        M::BpmSigned => ("BPM range · -1 to 1", Float),
        M::AvgRaw => ("Average BPM", Int),
        M::BeatPulse => ("Estimated beat · pulse", Bool),
        M::BeatToggle => ("Estimated beat · toggle", Bool),
        M::Connected => ("Live HR connected", Bool),
        M::BatteryNorm => ("Battery · 0 to 1", Float),
        M::BatteryPct => ("Battery · percent", Int),
        M::HrvMs => ("HRV · ms", Float),
        M::Steps => ("Steps", Int),
        M::Calories => ("Calories · kcal", Int),
        M::HeartSpike => ("Heart spike · 0 to 1", Float),
        M::HeartSpikeBool => ("Heart spike · active", Bool),
        M::OffWrist => ("Watch off wrist", Bool),
    }
}

fn type_name(kind: OscParamType) -> &'static str {
    match kind {
        OscParamType::Bool => "Bool",
        OscParamType::Int => "Int",
        OscParamType::Float => "Float",
    }
}

impl UiState {
    fn address_issue(
        &self,
        index: usize,
        value: &str,
        ty: OscParamType,
        enabled: bool,
        existing: bool,
    ) -> Option<&'static str> {
        let addr = match custom_address(value, ty) {
            Ok(a) => a,
            Err(e) => return Some(e),
        };
        if self.settings.contact.zones.iter().any(|z| z.address == addr) {
            return Some("Reserved for Touch input. Use another parameter.");
        }
        if !enabled {
            return None;
        }
        let cfg = &self.settings.osc;
        if pack_writes(cfg.flags, &addr) {
            return Some("A built-in pack uses this name. Disable that pack or rename this output.");
        }
        if cfg.custom_routes.iter().enumerate().any(|(i, r)| {
            i != index && (!existing || i < index) && r.enabled && r.normalized_address() == addr
        }) {
            return Some("Another output uses this name. Disable it or choose a different name.");
        }
        None
    }

    pub(super) fn custom_error(&self, index: usize, value: &str) -> Option<&'static str> {
        let rows = &self.settings.osc.custom_routes;
        if index > rows.len() {
            return Some("This output no longer exists.");
        }
        if index == rows.len() && value.is_empty() {
            return None;
        }
        let row = rows.get(index);
        self.address_issue(
            index,
            value,
            row.map_or(OscParamType::Float, |r| r.param_type),
            row.is_some_and(|r| r.enabled),
            false,
        )
    }

    pub(super) fn custom_edit(&mut self, index: usize, val: &str) {
        if let Some(reason) = self.custom_error(index, val) {
            self.set_err(reason);
            return;
        }
        let rows = &mut self.settings.osc.custom_routes;
        if let Some(row) = rows.get_mut(index) {
            val.trim().clone_into(&mut row.address);
        } else if index == rows.len() && !val.is_empty() {
            rows.push(CustomRoute {
                address: val.trim().to_owned(),
                source: MetricSource::BpmNormalised,
                param_type: OscParamType::Float,
                enabled: false,
            });
            self.set_info("Choose a signal and turn this output on when ready.");
        }
        self.confirm = None;
    }

    fn toggle_pack(&mut self, bit: u16) {
        let cfg = &self.settings.osc;
        if !cfg.flags.has(bit) {
            let owns = |name: &str| pack_writes(OscFlags(bit), name);
            if self.settings.contact.zones.iter().any(|z| owns(&z.address)) {
                self.set_err("A Touch input uses a name from this pack. Rename that input first.");
                return;
            }
            if let Some(index) = cfg
                .custom_routes
                .iter()
                .position(|row| row.enabled && owns(&row.normalized_address()))
            {
                self.set_err(format!(
                    "Disable or rename custom output {} before enabling this pack.",
                    index + 1
                ));
                return;
            }
        }
        self.settings.osc.flags.toggle(bit);
        self.notice = Notice::Idle;
    }

    fn toggle_route(&mut self, i: usize) {
        let Some(row) = self.settings.osc.custom_routes.get(i) else {
            return;
        };
        if !row.enabled
            && let Some(reason) = self.address_issue(i, &row.address, row.param_type, true, false)
        {
            self.set_err(reason);
            return;
        }
        if let Some(row) = self.settings.osc.custom_routes.get_mut(i) {
            row.enabled = !row.enabled;
        }
        self.notice = Notice::Idle;
    }

    fn choose_signal(&mut self, i: usize, source: MetricSource) {
        let Some(row) = self.settings.osc.custom_routes.get(i) else {
            return;
        };
        let ty = signal(source).1;
        if let Some(reason) = self.address_issue(i, &row.address, ty, row.enabled, false) {
            self.set_err(reason);
            return;
        }
        if let Some(row) = self.settings.osc.custom_routes.get_mut(i) {
            row.source = source;
            row.param_type = ty;
        }
        self.notice = Notice::Idle;
    }

    fn signals(&mut self, cv: &mut Canvas, p: Paint, r: Rect, inp: InputState, i: usize) {
        let Some(row) = self.settings.osc.custom_routes.get(i) else {
            self.custom_picker = None;
            return;
        };
        let current = row.source;
        cv.text_clip(
            Font::Semibold,
            16.,
            Rect::new(r.x + 18., r.y + 9., r.w - 150., 36.),
            p.fg,
            &format!("Signal for {}", row.address.chars().take(78).collect::<String>()),
            false,
        );
        let lang = self.settings.language;
        if draw_btn(
            cv,
            p,
            Rect::new(r.x + r.w - 112., r.y + 9., 94., 34.),
            crate::i18n::tr(lang, "Back"),
            false,
            false,
            inp,
        ) {
            self.custom_picker = None;
            self.focus.cancel();
            return;
        }
        let w = (r.w - 48.) / 2.;
        for (n, src) in MetricSource::ALL.into_iter().enumerate() {
            let at = Rect::new(
                r.x + 18. + (n / 7) as f32 * (w + 12.),
                r.y + 54. + (n % 7) as f32 * 44.,
                w,
                36.,
            );
            let (label, kind) = signal(src);
            if liquid::selection(
                cv,
                p,
                at,
                &format!("{label}   /   {}", type_name(kind)),
                src == current,
                inp,
            ) {
                self.choose_signal(i, src);
                self.custom_picker = None;
                self.focus.cancel();
                return;
            }
        }
        cv.text(Font::Regular,13.,r.x+18.,r.y+r.h-32.,p.muted,
            "The signal sets the OSC type. Estimated beats follow BPM, not individual beats from the watch.");
    }

    pub(super) fn custom_output(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        r: Rect,
        inp: InputState,
    ) -> UiAction {
        cv.surface(r, p.panel, p.line);
        if let Some(i) = self.custom_picker {
            self.signals(cv, p, r, inp, i);
            return UiAction::None;
        }
        let n = self.settings.osc.custom_routes.len();
        let adding = self.active_edit == Some(EditField::CustomOsc(n));
        let total = PACKS.len() + n + usize::from(adding);
        let last = (total - 1) / ROWS * ROWS;
        self.custom_page = self.custom_page.min(last);
        let first = self.custom_page;
        let x = r.x + 18.;
        let right = r.x + r.w - 18.;
        let top = r.y + 10.;
        let lang = self.settings.language;
        cv.text_clip(
            Font::Semibold,
            16.,
            Rect::new(x, top, 365., 34.),
            p.fg,
            &crate::i18n::outputs_header(lang, PACKS.len(), n),
            false,
        );
        let prev = Rect::new(right - 451., top, 76., 34.);
        let next = Rect::new(right - 232., top, 70., 34.);
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(prev.x + 80., top, 135., 34.),
            p.muted,
            &format!("{} / {}", first / ROWS + 1, last / ROWS + 1),
            true,
        );
        let mut page = first;
        if first == 0 {
            liquid::muted_button(cv, p, prev, crate::i18n::tr(lang, "Prev"));
        } else if draw_btn(cv, p, prev, crate::i18n::tr(lang, "Prev"), false, false, inp) {
            page = first.saturating_sub(ROWS);
        }
        if first == last {
            liquid::muted_button(cv, p, next, crate::i18n::tr(lang, "Next"));
        } else if draw_btn(cv, p, next, crate::i18n::tr(lang, "Next"), false, false, inp) {
            page = first + ROWS;
        }
        if self.active_edit.is_none() && r.contains(inp.mx, inp.my) && inp.wheel != 0. {
            page = if inp.wheel > 0. {
                first.saturating_sub(ROWS)
            } else {
                (first + ROWS).min(last)
            };
        }
        if page != first {
            self.custom_page = page;
            self.confirm = None;
            self.focus.cancel();
            return UiAction::None;
        }
        let add = Rect::new(right - 148., top, 148., 34.);
        if adding {
            liquid::muted_button(cv, p, add, crate::i18n::tr(lang, "Enter a name"));
        } else if draw_btn(cv, p, add, crate::i18n::tr(lang, "+ Add parameter"), false, false, inp) {
            self.confirm = None;
            self.focus.cancel();
            self.custom_page = (PACKS.len() + n) / ROWS * ROWS;
            self.begin_edit(EditField::CustomOsc(n), "");
            self.hover_input=true; // consume Add release, not a click outside this brand-new editor
            return UiAction::None;
        }

        let mut hint = None;
        for pos in first..total.min(first + ROWS) {
            let y = r.y + 55. + (pos - first) as f32 * 44.;
            cv.line(x, y - 5., right, y - 5., 1., p.line);
            let switch = Rect::new(right - 89., y, 89., 34.);
            if let Some(&(bit, label, details)) = PACKS.get(pos) {
                let on = self.settings.osc.flags.has(bit);
                cv.text_clip(
                    Font::Semibold,
                    14.,
                    Rect::new(x + 6., y, 144., 34.),
                    p.fg,
                    label,
                    false,
                );
                cv.text_clip(
                    Font::Regular,
                    13.,
                    Rect::new(x + 155., y, 476., 34.),
                    p.muted,
                    crate::i18n::tr(lang, details),
                    false,
                );
                cv.text_clip(
                    Font::Regular,
                    13.,
                    Rect::new(right - 202., y, 99., 34.),
                    p.muted,
                    crate::i18n::tr(lang, "Built-in"),
                    true,
                );
                if liquid::toggle(
                    cv,
                    p,
                    switch,
                    crate::i18n::tr(lang, if on { "On" } else { "Off" }),
                    on,
                    inp,
                ) {
                    self.toggle_pack(bit);
                    self.confirm = None;
                }
                continue;
            }

            let i = pos - PACKS.len();
            let field = EditField::CustomOsc(i);
            let row = self.settings.osc.custom_routes.get(i);
            let name = row.map_or("", |v| v.address.as_str()).to_owned();
            cv.text_clip(
                Font::Regular,
                13.,
                Rect::new(x, y, 48., 34.),
                p.muted,
                &format!("#{}", i + 1),
                false,
            );
            self.input(
                cv,
                p,
                field,
                Rect::new(x + 46., y, 322., 34.),
                &name,
                "Name or /avatar/parameters/Name",
                inp,
            );
            let Some(row) = self.settings.osc.custom_routes.get(i) else {
                cv.text(
                    Font::Regular,
                    13.,
                    x + 382.,
                    y + 8.,
                    p.muted,
                    "Enter to add · Esc to cancel · starts off",
                );
                continue;
            };
            let on = row.enabled;
            let source = row.source;
            let ty = row.param_type;
            let issue = self.address_issue(i, &name, ty, on, true);
            if let Some(reason) = issue {
                hint.get_or_insert_with(|| format!("Custom #{}: {reason}", i + 1));
            }
            if draw_btn(
                cv,
                p,
                Rect::new(x + 378., y, 213., 34.),
                signal(source).0,
                false,
                false,
                inp,
            ) {
                self.custom_picker = Some(i);
                self.confirm = None;
                self.focus.cancel();
                return UiAction::None;
            }
            cv.text_clip(
                Font::Semibold,
                13.,
                Rect::new(x + 597., y, 76., 34.),
                if issue.is_some() { p.warn } else { p.muted },
                if issue.is_some() { crate::i18n::tr(lang, "Blocked") } else { type_name(ty) },
                true,
            );
            let key = format!("remove-osc:{i}");
            let armed = self.armed(&key, inp.now);
            if draw_btn(
                cv,
                p,
                Rect::new(right - 202., y, 99., 34.),
                crate::i18n::tr(lang, if armed { "Confirm" } else { "Remove" }),
                false,
                armed,
                inp,
            ) && self.arm(&key, "Click Confirm to remove this parameter.", inp.now)
            {
                self.settings.osc.custom_routes.remove(i);
                self.notice = Notice::Idle;
                self.focus.cancel();
                return UiAction::None;
            }
            if liquid::toggle(
                cv,
                p,
                switch,
                crate::i18n::tr(lang, if on { "On" } else { "Off" }),
                on,
                inp,
            ) {
                self.toggle_route(i);
                self.confirm = None;
            }
        }
        let help = if self.settings.osc.mode == RouteMode::Auto {
            "Auto filters by discovered avatar names. Add a name, choose a signal and turn it on. Changes apply live. Save to keep."
        } else {
            "Enter a name or /avatar/parameters/Name. Several parameters can use the same signal. Changes apply live. Save to keep."
        };
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, r.y + r.h - 43., r.w - 36., 31.),
            if hint.is_some() { p.warn } else { p.muted },
            hint.as_deref().unwrap_or(help),
            false,
        );
        UiAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fresh() -> UiState {
        use std::sync::atomic::Ordering;
        // Never load personal Studio presets in this fixture.
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::config::AUDIT.store(self.0, Ordering::SeqCst);
            }
        }
        let _restore = Restore(crate::config::AUDIT.swap(true, Ordering::SeqCst));
        UiState::new(Settings::default(), false)
    }
    #[test]
    fn addresses_and_types_round_trip_without_changing_packs() -> Result<(), &'static str> {
        let mut ui = fresh();
        let flags = ui.settings.osc.flags;
        for (i, source) in MetricSource::ALL.into_iter().enumerate() {
            let path = format!("My/{i}/{}", "x".repeat(300));
            assert_eq!(ui.custom_error(i, &path), None);
            ui.custom_edit(i, &path);
            ui.choose_signal(i, source);
            let added = ui.settings.osc.custom_routes.get(i).ok_or("route not created")?;
            assert!(!added.enabled);
            assert_eq!(added.source, source);
            assert_eq!(added.param_type, signal(source).1);
            ui.toggle_route(i);
        }
        let saved = Settings::parse(&ui.settings.serialize());
        assert_eq!(saved.osc.custom_routes, ui.settings.osc.custom_routes);
        assert!(saved.osc.custom_routes.iter().all(|r| r.enabled));
        assert_eq!(saved.osc.flags, flags);
        assert_eq!(saved.contact, ui.settings.contact);
        Ok(())
    }

    #[test]
    fn one_owner_per_address_protects_presets_and_touch() -> Result<(), &'static str> {
        let mut ui = fresh();
        ui.settings.osc.flags = OscFlags(OscFlags::CLASSIC);
        let zone = ui
            .settings
            .contact
            .zones
            .first()
            .ok_or("missing zone")?
            .address
            .clone();
        assert!(ui.custom_error(0, &zone).is_some());
        ui.custom_edit(0, "HR");
        ui.toggle_route(0);
        assert!(
            !ui.settings
                .osc
                .custom_routes
                .first()
                .ok_or("missing route")?
                .enabled
        );
        ui.toggle_pack(OscFlags::CLASSIC);
        ui.toggle_route(0);
        ui.toggle_pack(OscFlags::CLASSIC);
        assert!(!ui.settings.osc.flags.has(OscFlags::CLASSIC));
        ui.custom_edit(1, "/avatar/parameters/HR");
        ui.toggle_route(1);
        assert!(
            !ui.settings
                .osc
                .custom_routes
                .get(1)
                .ok_or("missing duplicate")?
                .enabled
        );
        ui.custom_edit(1, "HR2");
        ui.toggle_route(1);
        assert!(ui.custom_error(1, "HR").is_some());
        assert!(ui.settings.osc.custom_routes.iter().all(|r| r.enabled));
        Ok(())
    }

    #[test]
    fn canvas_add_pick_page_and_confirm_removal() -> Result<(), String> {
        let mut ui = fresh();
        ui.page = Page::Output;
        let mut cv = Canvas::new()?;
        let p = Paint::from(ui.settings.theme);
        let area = Rect::new(34., 249., 916., 410.);
        let mut tap = |ui: &mut UiState, mx: f32, my: f32| {
            cv.begin(980, 700, 1., p.bg);
            let inp = InputState {
                mx,
                my,
                pressed: false,
                down: false,
                clicked: true,
                wheel: 0.,
                now: Instant::now(),
            };
            assert!(matches!(ui.custom_output(&mut cv, p, area, inp), UiAction::None));
        };
        let original = ui.settings.osc.flags;
        tap(&mut ui, 870., 277.);
        let _ = ui.on_key(Key::Escape, None);
        assert!(ui.settings.osc.custom_routes.is_empty());
        for i in 0..3 {
            tap(&mut ui, 870., 277.);
            assert_eq!(ui.active_edit, Some(EditField::CustomOsc(i)));
            let _ = ui.on_key(Key::Paste, Some(&format!("Test{i}")));
            let _ = ui.on_key(Key::Enter, None);
            assert_eq!(ui.settings.osc.custom_routes.len(), i + 1);
        }
        assert_eq!(ui.custom_page, ROWS);
        tap(&mut ui, 520., 320.);
        assert_eq!(ui.custom_picker, Some(2));
        tap(&mut ui, 600., 320.);
        assert_eq!(ui.custom_picker, None);
        tap(&mut ui, 894., 320.);
        let row = ui.settings.osc.custom_routes.get(2).ok_or("missing route")?;
        assert!(row.enabled);
        assert_eq!(row.source, MetricSource::Connected);
        assert_eq!(row.param_type, OscParamType::Bool);
        tap(&mut ui, 520., 276.);
        assert_eq!(ui.custom_page, 0);
        tap(&mut ui, 730., 276.);
        assert_eq!(ui.custom_page, ROWS);
        tap(&mut ui, 777., 320.);
        assert_eq!(ui.settings.osc.custom_routes.len(), 3);
        tap(&mut ui, 777., 320.);
        assert_eq!(ui.settings.osc.custom_routes.len(), 2);
        assert_eq!(ui.settings.osc.flags, original);
        Ok(())
    }
}
