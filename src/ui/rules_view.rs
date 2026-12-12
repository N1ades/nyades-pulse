//! Explicit drafts and a dry-run compiler for local OSC output. Widgets never
//! mutate active routes while a user is still editing their condition or target.
use super::liquid::{muted_button, segment, selection, toggle};
use super::*;
use crate::config::OscParamType;
use crate::rules::{Condition, MAX_RULES, Mapping, Rule, Source, exact_address};

#[derive(Default)]
pub(super) struct Editor {
    pub(super) selected: usize,
    draft: Option<Rule>,
    port: Option<u16>,
    result: Option<String>,
}

pub(super) const LIVE: Rect = Rect::new(34., 87., 234., 34.);
pub(super) const TEST: Rect = Rect::new(795., 485., 155., 34.);
pub(super) const ROW_TOP: f32 = 214.;
pub(super) const ROW_STEP: f32 = 40.;
impl UiState {
    fn rule(&self) -> Rule {
        let i = self.editor.selected;
        self.editor
            .draft
            .as_ref()
            .or_else(|| self.settings.rules.rows.get(i))
            .cloned()
            .unwrap_or_else(|| Rule::example(i))
    }
    fn output_port(&self) -> u16 {
        self.editor.port.unwrap_or(self.settings.rules.port)
    }
    fn changed(&self) -> bool {
        let i = self.editor.selected;
        let old = self
            .settings
            .rules
            .rows
            .get(i)
            .cloned()
            .unwrap_or_else(|| Rule::example(i));
        self.rule() != old || self.output_port() != self.settings.rules.port
    }
    fn select_rule(&mut self, slot: usize) {
        if self.changed() {
            self.set_err("Apply or discard this draft before switching rules.");
            return;
        }
        self.editor = Editor {
            selected: slot,
            ..Default::default()
        };
        self.confirm = None;
        self.notice = Notice::Idle;
    }

    pub(super) fn rule_error(&self, field: EditField, value: &str) -> Option<&'static str> {
        let row = self.rule();
        match field {
            EditField::RulePort => match value.parse::<u16>() {
                Ok(1..) if value.parse::<u16>().ok() == Some(self.settings.contact.port) => {
                    Some("Use a different output port from the touch input.")
                }
                Ok(1..) => None,
                _ => Some("Use an OSC output port from 1 to 65535."),
            },
            EditField::RuleThreshold
                if !value
                    .parse::<f32>()
                    .is_ok_and(|v| v > 0. && v <= row.source.max()) =>
            {
                Some("Use a positive threshold within the displayed source range.")
            }
            EditField::RuleLiteral => row.literal_error(value),
            EditField::RuleCooldown if !matches!(value.parse::<u16>(), Ok(50..=60000)) => {
                Some("Use a cooldown of 50 to 60000 ms.")
            }
            EditField::RuleAddress if !exact_address(value) => {
                Some("Enter an exact path, e.g. /lamp/touch. No commands or wildcards.")
            }
            _ => None,
        }
    }

    pub(super) fn edit_rule_field(&mut self, field: EditField, val: String) {
        let mut row = self.rule();
        match field {
            EditField::RulePort => self.editor.port = val.parse().ok(),
            EditField::RuleThreshold => {
                if let Ok(v) = val.parse() {
                    row.threshold = v;
                }
            }
            EditField::RuleCooldown => {
                if let Ok(v) = val.parse() {
                    row.cooldown_ms = v;
                }
            }
            EditField::RuleAddress => row.address = val,
            EditField::RuleLiteral => row.literal = val,
            _ => return,
        }
        self.editor.draft = Some(row);
        self.editor.result = None;
        self.confirm = None;
    }

    fn validate_rules(&self, next: Option<&Rule>) -> Result<(), &'static str> {
        let mut cfg = self.settings.clone();
        let slot = self.editor.selected;
        if let Some(row) = next {
            if slot >= MAX_RULES || slot > cfg.rules.rows.len() {
                return Err("Use up to eight rules.");
            }
            cfg.rules.port = self.output_port();
            row.check(&cfg, slot, cfg.rules.port)?;
            // Other damaged routes must not prevent disabling or fixing this
            // route. Only a shared-port change can affect their validation.
            if cfg.rules.port == self.settings.rules.port {
                return Ok(());
            }
            if let Some(target) = cfg.rules.rows.get_mut(slot) {
                *target = row.clone();
            } else {
                cfg.rules.rows.push(row.clone());
            }
        }
        if next.is_none() && !cfg.rules.rows.iter().any(|r| r.enabled) {
            return Err("Enable a rule and apply it before switching on output.");
        }
        for (i, r) in cfg.rules.rows.iter().enumerate().filter(|(_, r)| r.enabled) {
            r.check(&cfg, i, cfg.rules.port)?;
        }
        Ok(())
    }

    pub(super) fn apply_rule(&mut self, row: Rule) -> UiAction {
        if let Err(reason) = self.validate_rules(Some(&row)) {
            self.set_err(reason);
            return UiAction::None;
        }
        let slot = self.editor.selected;
        self.settings.rules.port = self.output_port();
        if let Some(old) = self.settings.rules.rows.get_mut(slot) {
            *old = row;
        } else {
            self.settings.rules.rows.push(row);
        }
        if !self.settings.rules.rows.iter().any(|r| r.enabled) {
            self.settings.rules.live = false;
        }
        self.editor = Editor {
            selected: slot,
            ..Default::default()
        };
        self.confirm = None;
        UiAction::Save
    }

    pub(super) fn rule_sources(&mut self, cv: &mut Canvas, p: Paint, m: Rect, inp: InputState) {
        cv.text(
            Font::Semibold,
            19.,
            m.x + 18.,
            m.y + 15.,
            p.fg,
            "Choose an input",
        );
        if draw_btn(
            cv,
            p,
            Rect::new(m.x + m.w - 97., m.y + 10., 79., 32.),
            "Cancel",
            false,
            false,
            inp,
        ) {
            self.overlay = Overlay::None;
            return;
        }
        let mut row = self.rule();
        let w = (m.w - 46.) * 0.5;
        for (i, label) in ["Touch zones", "Watch signals"].into_iter().enumerate() {
            cv.text(
                Font::Regular,
                14.,
                m.x + 19. + i as f32 * (w + 10.),
                m.y + 56.,
                p.muted,
                label,
            );
        }
        for (i, src) in Source::ALL.into_iter().enumerate() {
            let item = Rect::new(
                m.x + 18. + (i / 8) as f32 * (w + 10.),
                m.y + 81. + (i % 8) as f32 * 42.,
                w,
                36.,
            );
            if selection(cv, p, item, src.label(), row.source == src, inp) {
                if row.source != src {
                    row.source = src;
                    row.threshold = src.suggested();
                    self.editor.draft = Some(row);
                    self.editor.result = None;
                }
                self.overlay = Overlay::None;
                return;
            }
        }
        cv.text(
            Font::Regular,
            13.,
            m.x + 18.,
            m.y + 425.,
            p.muted,
            "HR update is a new data packet, not an individual beat.",
        );
    }

    pub(super) fn page_rules(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        _r: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let list = Rect::new(20., 72., 260., 580.);
        let y = 83.;
        let x = 34.;
        let orig = p;
        let p = super::liquid::rail_paint(p);
        let rows = self.settings.rules.rows.len();
        let live = self.settings.rules.live;
        let invalid = self.settings.rules.invalid_file;
        cv.fill(Rect::new(298., 86., 1., 559.), p.fg, 27);
        if toggle(
            cv,
            p,
            LIVE,
            if live {
                "Rule output on"
            } else {
                "Rule output off"
            },
            live,
            inp,
        ) {
            if live {
                self.settings.rules.live = false;
                return UiAction::Save;
            }
            if invalid {
                self.set_err("Review the broken rules file before enabling output.");
            } else if self.changed() {
                self.set_err("Apply or discard your draft before enabling output.");
            } else if let Err(reason) = self.validate_rules(None) {
                self.set_err(reason);
            } else {
                self.settings.rules.live = true;
                return UiAction::Save;
            }
        }
        cv.text(Font::Regular, 13., x, 138., p.fg, "Local port");
        self.input(
            cv,
            orig,
            EditField::RulePort,
            Rect::new(172., 129., 96., 31.),
            &self.output_port().to_string(),
            "9000",
            inp,
        );
        cv.fill(Rect::new(x, 174., 234., 1.), p.fg, 35);
        cv.text(Font::Semibold, 16., x, 187., p.fg, "Saved rules");
        cv.text(
            Font::Regular,
            13.,
            217.,
            190.,
            p.muted,
            &format!("{rows} of 8"),
        );
        let slot = self.editor.selected;
        let new = slot == rows;
        if new && rows < MAX_RULES {
            let row = self.rule();
            let rect = Rect::new(24., ROW_TOP + rows as f32 * ROW_STEP, 252., 36.);
            if !self.expanded {
                cv.rounded(rect, 8., p.accent, 255);
            }
            cv.text_clip(
                Font::Semibold,
                14.,
                Rect::new(40., rect.y, 142., rect.h),
                if self.expanded {p.fg}else{p.on_accent},
                row.source.label(),
                false,
            );
            cv.text_clip(
                Font::Regular,
                13.,
                Rect::new(193., rect.y, 72., rect.h),
                if self.expanded {p.fg}else{p.on_accent},
                "Draft",
                true,
            );
        }
        if rows == 0 {
            for (i, text) in [
                "Try the rule locally first.",
                "Add rule saves it. Output stays off.",
            ]
            .iter()
            .enumerate()
            {
                cv.text(Font::Regular, 13.5, x, 287. + i as f32 * 21., p.muted, text);
            }
        }
        for n in 0..rows.min(MAX_RULES) {
            let rule = &self.settings.rules.rows[n];
            let item = Rect::new(list.x + 4., ROW_TOP + n as f32 * ROW_STEP, list.w - 8., 36.);
            cv.register(item);
            let hover = item.contains(inp.mx, inp.my);
            let fg = if n == slot && self.expanded {
                p.fg
            } else {
                super::liquid::list_item(cv, p, item, n == slot, hover)
            };
            let secondary = if n == slot { fg } else { p.muted };
            let name = format!("{}.  {}", n + 1, rule.source.label());
            cv.text_clip(
                Font::Semibold,
                14.,
                Rect::new(item.x + 14., item.y, item.w - 72., item.h),
                fg,
                &name,
                false,
            );
            let status = if !rule.enabled {
                "Off"
            } else if rule
                .check(&self.settings, n, self.settings.rules.port)
                .is_err()
            {
                "Fix"
            } else if live {
                "Live"
            } else {
                "Paused"
            };
            cv.text_clip(
                Font::Regular,
                13.,
                Rect::new(item.x + item.w - 57., item.y, 53., item.h),
                if n == slot {
                    secondary
                } else if status == "Live" {
                    p.ok
                } else if status == "Fix" {
                    p.err
                } else {
                    secondary
                },
                status,
                true,
            );
            if inp.clicked && hover && n != slot {
                self.select_rule(n);
                return UiAction::None;
            }
        }
        let add = Rect::new(x, 538., 234., 32.);
        if rows > 0 && rows < MAX_RULES && !new && !invalid {
            if draw_btn(cv, p, add, "+  New rule", false, false, inp) {
                self.select_rule(rows);
                return UiAction::None;
            }
        } else if rows == MAX_RULES {
            cv.text_clip(Font::Regular, 13., add, p.muted, "Eight rules in use", true);
        }
        let stats = &snap.feedback.diagnostics;
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, 593., 234., 20.),
            if stats.failed > 0 { p.err } else { p.muted },
            &format!("{} UDP sent  ·  {} errors", stats.sent, stats.failed),
            false,
        );
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, 616., 234., 20.),
            p.muted,
            &format!("{} active  ·  {} limited", stats.active, stats.limited),
            false,
        );

        let p = orig;
        let x = 330.;
        let width = 620.;
        let right = x + width;
        let before = self.rule();
        let mut row = before.clone();
        let title = if new {
            "New rule".to_owned()
        } else {
            format!("Rule {}", slot + 1)
        };
        cv.text(Font::Semibold, 20., x, y + 15., p.fg, &title);
        let dirty = self.changed();
        let status = if invalid {
            "Read error"
        } else if dirty && live && !new {
            "Draft · saved rule still running"
        } else if dirty || new {
            "Draft"
        } else if !live {
            "Output off"
        } else {
            "Applied"
        };
        cv.text(
            Font::Regular,
            13.,
            x + 128.,
            y + 20.,
            if dirty || invalid { p.warn } else { p.muted },
            status,
        );
        if toggle(
            cv,
            p,
            Rect::new(right - 144., y + 10., 144., 34.),
            "Use this rule",
            row.enabled,
            inp,
        ) {
            row.enabled = !row.enabled;
        }
        let label = |cv: &mut Canvas, dx: f32, dy: f32, text: &str| {
            cv.text(Font::Regular, 13.5, x + dx, y + dy, p.muted, text)
        };
        // Space separates the title from its condition; no boxed sub-panel.
        cv.text(Font::Semibold, 16., x, 160., p.fg, "When");

        if draw_btn(
            cv,
            p,
            Rect::new(x + 73., 151., 148., 33.),
            row.source.label(),
            false,
            false,
            inp,
        ) {
            self.confirm = None;
            self.overlay = Overlay::RuleSource;
            return UiAction::None;
        }
        cv.polyline(
            &[(x + 197., 166.), (x + 201., 170.), (x + 205., 166.)],
            1.7,
            p.fg,
            false,
        );
        if let Some(i) = segment(
            cv,
            p,
            Rect::new(x + 231., 151., width - 231., 33.),
            &Condition::ALL.map(Condition::label),
            Condition::ALL
                .iter()
                .position(|v| *v == row.when)
                .unwrap_or_default(),
            inp,
        ) {
            row.when = Condition::ALL[i];
        }
        label(
            cv,
            73.,
            122.,
            &format!("Threshold (0–{})", row.source.max()),
        );
        label(cv, 359., 122., "Cooldown (ms)");
        self.input(
            cv,
            p,
            EditField::RuleThreshold,
            Rect::new(x + 224., 196., 106., 32.),
            &row.threshold.to_string(),
            "0.65",
            inp,
        );
        self.input(
            cv,
            p,
            EditField::RuleCooldown,
            Rect::new(x + 482., 196., 138., 32.),
            &row.cooldown_ms.to_string(),
            "250",
            inp,
        );
        cv.fill(Rect::new(x,247.,width,1.),p.fg,21);
        cv.text(Font::Semibold, 16., x, 270., p.fg, "Send");
        self.input(
            cv,
            p,
            EditField::RuleAddress,
            Rect::new(x + 73., 263., width - 73., 33.),
            &row.address,
            "/bridge/touch",
            inp,
        );
        let types = [OscParamType::Bool, OscParamType::Int, OscParamType::Float];
        if let Some(i) = segment(
            cv,
            p,
            Rect::new(x + 73., 308., 232., 33.),
            &["Bool", "Int", "Float"],
            types
                .iter()
                .position(|v| *v == row.kind)
                .unwrap_or_default(),
            inp,
        ) {
            row.kind = types[i];
            if row.literal_error(&row.literal).is_some() {
                row.literal = "1".into();
            }
            if row.kind == OscParamType::Bool && row.mapping == Mapping::Source {
                row.mapping = Mapping::State;
            }
        }
        label(cv, 0., 233., "Format");
        label(cv, 0., 280., "Value");
        let choices = Mapping::ALL.map(Mapping::label);
        let visible = if row.kind == OscParamType::Bool { 2 } else { 3 };
        let chosen = Mapping::ALL
            .iter()
            .position(|v| *v == row.mapping)
            .unwrap_or_default()
            .min(visible - 1);
        if let Some(i) = segment(
            cv,
            p,
            Rect::new(x + 73., 353., width - 73., 33.),
            &choices[..visible],
            chosen,
            inp,
        ) {
            row.mapping = Mapping::ALL[i];
        }
        if row.mapping == Mapping::Fixed {
            if row.kind == OscParamType::Bool {
                label(cv, 325., 233., "Constant");
                if let Some(choice) = segment(
                    cv,
                    p,
                    Rect::new(right - 194., 308., 194., 33.),
                    &["True", "False"],
                    usize::from(matches!(row.literal.as_str(), "0" | "false")),
                    inp,
                ) {
                    row.literal = if choice == 0 { "1" } else { "0" }.into();
                }
            } else {
                label(cv, 325., 233., "Constant");
                self.input(
                    cv,
                    p,
                    EditField::RuleLiteral,
                    Rect::new(right - 194., 308., 194., 33.),
                    &row.literal,
                    "1",
                    inp,
                );
            }
        } else {
            label(cv, 325., 233., "Example");
            cv.text_clip(
                Font::Semibold,
                15.,
                Rect::new(right - 194., 308., 194., 33.),
                p.fg,
                row.preview().as_deref().unwrap_or("Check value"),
                false,
            );
        }
        if before != row {
            self.editor.draft = Some(row.clone());
            self.editor.result = None;
            self.confirm = None;
        }

        let explain = match (row.when, row.mapping) {
            (Condition::Change, Mapping::Source) if matches!(row.source, Source::Zone(_)) => {
                "Start below threshold. Then send every change, including values below it."
            }
            (Condition::Change, Mapping::Source) => {
                "Forward the input when it changes. Cooldown keeps the latest value."
            }
            (Condition::Both | Condition::Change, Mapping::State) => {
                "At or above threshold: true / 1. Below: false / 0. Cooldown keeps the latest state."
            }
            (Condition::Both, Mapping::Source) => {
                "Send the input value when it crosses the threshold in either direction."
            }
            (Condition::Change, Mapping::Fixed) => {
                "Send the same value on each change outside the cooldown."
            }
            (Condition::Both, Mapping::Fixed) => {
                "Send the same value on either threshold crossing outside the cooldown."
            }
            (Condition::Rise, _) => {
                "Send once at or above the threshold. No reset on the falling edge."
            }
            (Condition::Fall, _) => "Send once below the threshold. No reset on the rising edge.",
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x, 393., width, 26.),
            p.muted,
            explain,
            false,
        );
        cv.fill(Rect::new(x,434.,width,1.),p.fg,21);
        let reason = row.check(&self.settings, slot, self.output_port()).err();
        let demo = if matches!(row.source, Source::Zone(_) | Source::Link | Source::Beat) {
            1.
        } else {
            row.threshold
        };
        let path = if let Source::Zone(z) = row.source {
            self.settings.contact.zones[z].address.clone()
        } else {
            row.source.label().to_string()
        };
        let preview = if invalid {
            "Unreadable rules. Back up the file and keep its valid rows before editing.".to_owned()
        } else if let Some(reason) = reason {
            reason.to_owned()
        } else {
            format!("{path}   ·   0 → {demo} → 0")
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x, 446., width, 26.),
            if invalid || reason.is_some() {
                p.warn
            } else {
                p.muted
            },
            &preview,
            false,
        );
        let test = TEST;
        if invalid {
            let yes = self.armed("repair-osc", inp.now);
            if draw_btn(
                cv,
                p,
                test,
                if yes {
                    "Confirm repair"
                } else {
                    "Back up & repair"
                },
                false,
                false,
                inp,
            ) && self.arm(
                "repair-osc",
                "Keep a backup, drop unreadable rows and leave output off? Click Confirm repair.",
                inp.now,
            ) {
                return UiAction::RepairRules;
            }
        } else if draw_btn(cv, p, test, "Test locally", false, false, inp) {
            if let Some(sample) = row.preview() {
                let sent = format!("{} {sample}", row.type_name());
                self.editor.result = Some(sent.clone());
                self.set_info(format!(
                    "Preview only: {} → {} {sent}. No UDP sent.",
                    row.source.label(),
                    row.address
                ));
            } else {
                self.set_err("Fix the draft fields first.");
            }
        }
        let result = if invalid {
            "Original file is protected. No automatic save.".to_owned()
        } else if let Some(result) = &self.editor.result {
            format!("{result}   ·   No UDP sent")
        } else {
            format!(
                "Local preview   ·   {}  →  {}   ·   No UDP",
                row.source.label(),
                row.preview().as_deref().unwrap_or("Check value")
            )
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x, test.y, width - 172., test.h),
            p.fg,
            &result,
            false,
        );
        let note = if invalid {
            "Edit settings.ini in the data folder or confirm a local repair."
        } else if self.output_port() != self.settings.rules.port {
            "Applying changes the destination port for all rules."
        } else if let Some(problem) = stats.problem {
            problem
        } else if !stats.last.is_empty() {
            stats.last.as_str()
        } else if !new && !live {
            "Off stops new packets. It doesn’t reset the last value on the receiver."
        } else if matches!(row.source,Source::Zone(z) if !self.settings.contact.zones[z].enabled) {
            "Enable the source zone in Touch. Watch alerts can stay off."
        } else {
            "Local UDP only. Start below threshold to detect a new rising edge."
        };
        cv.text_clip(
            Font::Regular,
            13.,
            Rect::new(x, 533., width, 26.),
            if stats.problem.is_some() || stats.last.starts_with("UDP send failed") {
                p.warn
            } else {
                p.muted
            },
            note,
            false,
        );
        cv.fill(Rect::new(x,579.,width,1.),p.fg,21);
        let yy = 605.;
        if !new && !invalid {
            let armed = self.armed("delete-osc", inp.now);
            if draw_btn(
                cv,
                p,
                Rect::new(x, yy, 107., 38.),
                if armed { "Confirm" } else { "Delete" },
                false,
                true,
                inp,
            ) && self.arm(
                "delete-osc",
                "Delete this rule and discard its changes? Click Confirm.",
                inp.now,
            ) {
                self.settings.rules.rows.remove(slot);
                if !self.settings.rules.rows.iter().any(|r| r.enabled) {
                    self.settings.rules.live = false;
                }
                self.editor = Editor {
                    selected: slot.min(self.settings.rules.rows.len().saturating_sub(1)),
                    ..Default::default()
                };
                return UiAction::Save;
            }
        }
        if draw_btn(
            cv,
            p,
            Rect::new(x + if new { 0. } else { 117. }, yy, 103., 38.),
            "Example",
            false,
            false,
            inp,
        ) {
            self.editor = Editor {
                selected: slot,
                draft: Some(Rule::example(slot)),
                ..Default::default()
            };
            self.confirm = None;
            self.set_info("Draft reset. Apply to keep the example, or discard to return.");
        }
        let discard = Rect::new(right - 239., yy, 101., 38.);
        if dirty || new && rows > 0 {
            if draw_btn(cv, p, discard, "Discard", false, false, inp) {
                self.editor = Editor {
                    selected: slot.min(rows.saturating_sub(1)),
                    ..Default::default()
                };
                self.confirm = None;
                self.notice = Notice::Idle;
            }
        } else {
            muted_button(cv, p, discard, "Discard");
        }
        let apply = Rect::new(right - 128., yy, 128., 38.);
        let label = if new { "Add rule" } else { "Apply" };
        if invalid || reason.is_some() || !new && !dirty {
            muted_button(cv, p, apply, label);
        } else if draw_btn(cv, p, apply, label, true, false, inp) {
            return self.apply_rule(row);
        }
        UiAction::None
    }
}
