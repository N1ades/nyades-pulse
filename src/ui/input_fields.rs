//! Single-line drafts keep the full input. Validate on commit, not by
//! dropping a suffix that could change the target, alarm time or content.
use super::{EditField, UiState};

impl UiState {
    pub(super) fn insert_edit(&mut self, text: &str) {
        let replace = self.focus.selected;
        let additional = if replace {
            text.len().saturating_sub(self.edit_buf.len())
        } else {
            text.len()
        };
        if self.edit_buf.try_reserve(additional).is_err() {
            self.set_err("Not enough memory to edit this field.");
            return;
        }
        if replace {
            self.edit_buf.clear();
            self.focus.selected = false;
        }
        self.edit_buf.push_str(text);
    }
}

impl EditField {
    pub(super) fn encoder_input(self, value: &str) -> &str {
        match self {
            Self::WeatherCity | Self::AlarmLabel => value.trim(),
            _ => value,
        }
    }

    /// What Pulse can encode today, not a claim about the watch firmware.
    pub(super) fn encoded_chars(self) -> Option<usize> {
        use crate::proto;
        match self {
            Self::NotifTitle => Some(proto::NOTIFICATION_TITLE_CHARS),
            Self::NotifBody => Some(proto::NOTIFICATION_BODY_CHARS),
            Self::WeatherCity => Some(proto::WEATHER_CITY_CHARS),
            Self::AlarmLabel => Some(proto::ALARM_LABEL_CHARS),
            _ => None,
        }
    }
}

pub(super) fn alarm_time(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.trim().split_once(':')?;
    if !(1..=2).contains(&h.len())
        || m.len() != 2
        || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hm = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
    (hm.0 < 24 && hm.1 < 60).then_some(hm)
}

/// IPv4 resolver host or ASCII DNS name. RFC 1035 section 2.3.4:
/// each label <= 63 bytes, 255 on the wire including lengths and root.
pub(super) fn host(text: &str) -> bool {
    let name = text.strip_suffix('.').unwrap_or(text);
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

#[cfg(all(test, feature = "study"))]
mod tests {
    use super::super::*;

    fn enter(ui: &mut UiState, field: EditField, text: &str, paste: bool) {
        ui.begin_edit(field, "replace");
        if paste {
            let _ = ui.on_key(Key::Paste, Some(text));
        } else {
            for ch in text.chars() {
                ui.on_char(ch);
            }
        }
        assert_eq!(ui.edit_buf, text);
        ui.commit_edit();
    }

    #[test]
    fn numeric_limits_studio_and_chatbox_keep_full_utf8() {
        for paste in [true, false] {
            let mut u = UiState::new(Settings::default(), false);
            let user_layer = "🌓".repeat(513) + " | text = done";
            enter(&mut u, EditField::StudioText, &user_layer, paste);
            let saved = studio::serialize_draft(&u.studio);
            let reloaded = studio::parse_draft(&saved).expect("roundtrip");
            assert_eq!(reloaded.text.text, user_layer);
            // The template can be longer than the message it renders.
            let template = "{bat}".repeat(41);
            enter(&mut u, EditField::ChatboxTpl, &template, paste);
            assert_eq!(
                Settings::parse(&u.settings.serialize()).osc.chatbox_tpl,
                template
            );
        }
    }

    #[test]
    fn numeric_limits_d3_encoder_bounds_show_errors_not_partial_commits() {
        for paste in [true, false] {
            for (field, n) in [
                (EditField::NotifTitle, 60),
                (EditField::NotifBody, 360),
                (EditField::WeatherCity, 40),
                (EditField::AlarmLabel, 24),
            ] {
                let mut ui = UiState::new(Settings::default(), false);
                let full = "語".repeat(n);
                enter(&mut ui, field, &full, paste);
                assert_eq!(ui.active_edit, None);
                enter(&mut ui, field, &(full.clone() + "X"), paste);
                assert_eq!(ui.active_edit, Some(field));
                assert!(matches!(ui.notice, Notice::Err(_)));
                let saved = match field {
                    EditField::NotifTitle => &ui.notif_title,
                    EditField::NotifBody => &ui.notif_body,
                    EditField::WeatherCity => &ui.settings.watch.weather_city,
                    _ => &ui.alarm_label,
                };
                assert_eq!(saved, &full);
            }
        }
    }

    #[test]
    fn numeric_limits_osc_host_and_receiver_match_transport() {
        let longest = [
            "x".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61),
        ]
        .join(".");
        for paste in [true, false] {
            let mut ui = UiState::new(Settings::default(), false);
            let host = longest.clone() + ".";
            enter(&mut ui, EditField::OscDest, &format!("{host}:65535"), paste);
            assert_eq!(ui.active_edit, None);
            let path = "/avatar/parameters/".to_owned() + &"x".repeat(2024);
            enter(&mut ui, EditField::ContactAddress(1), &path, paste);
            assert_eq!(ui.active_edit, None);
            let saved = Settings::parse(&ui.settings.serialize());
            assert_eq!(saved.osc.host, host);
            assert_eq!(saved.osc.port, u16::MAX);
            assert_eq!(saved.contact.zones[1].address, path);
            assert!(
                ui.edit_error(EditField::ContactAddress(1), &(path + "a"))
                    .is_some()
            );
        }
        let ui = UiState::new(Settings::default(), false);
        for bad in [
            format!("{longest}z:80"),
            format!("{}.test:80", "x".repeat(64)),
            "x:0".to_owned(),
            "x:65536".to_owned(),
            "x..y:80".to_owned(),
            "x:9001".to_owned(),
            "x:-1".to_owned(),
        ] {
            assert!(ui.edit_error(EditField::OscDest, &bad).is_some());
        }
    }

    #[test]
    fn numeric_limits_alarm_never_substitutes_a_different_time() {
        for paste in [true, false] {
            for bad in [
                "24:00", "07:60", "99:99", "2x:05", "10:012", "12:01x", ":02", "13",
            ] {
                let mut ui = UiState::new(Settings::default(), false);
                enter(&mut ui, EditField::AlarmTime, bad, paste);
                assert_eq!(ui.active_edit, Some(EditField::AlarmTime));
                assert_eq!(ui.alarm_time, "08:00");
            }
            for good in ["0:00", "08:05", "23:59"] {
                let mut ui = UiState::new(Settings::default(), false);
                enter(&mut ui, EditField::AlarmTime, good, paste);
                assert_eq!(ui.active_edit, None);
                assert_eq!(ui.alarm_time, good);
            }
        }
    }

    #[test]
    fn numeric_limits_visible_edge_keeps_complete_unicode_glyphs() -> Result<(), String> {
        let mut cv = Canvas::new()?;
        let text = "\u{6f22}\u{1f313}\u{0434}W".repeat(8192) + "|";
        for scale in [1.0, 1.25, 1.5] {
            cv.begin(512, 160, scale, 0);
            for tail in [false, true] {
                let n = cv.fitting_bytes(Font::Regular, 14., &text, 100., tail);
                let visible = if tail {
                    text.get(text.len() - n..)
                } else {
                    text.get(..n)
                }
                .ok_or("Cut a UTF-8 code point")?;
                assert!(!visible.is_empty());
                assert!(cv.measure(Font::Regular, 14., visible) <= 100.01);
                if tail {
                    assert!(visible.ends_with('|'));
                }
            }
            cv.text_clip(
                Font::Regular,
                14.,
                Rect::new(0., 0., 130., 35.),
                0xffffff,
                &text,
                false,
            );
        }
        Ok(())
    }

    #[test]
    fn numeric_limits_do_not_accept_a_truncated_draft_or_destination() {
        for paste in [true, false] {
            let mut u = UiState::new(Settings::default(), false);
            let port = "0".repeat(252) + "9400";
            enter(&mut u, EditField::ContactPort, &(port.clone() + "x"), paste);
            assert_eq!(u.active_edit, Some(EditField::ContactPort));
            assert_eq!(u.settings.contact.port, 9001);
            let _ = u.on_key(Key::Escape, None);
            enter(&mut u, EditField::ContactPort, &port, paste);
            assert_eq!(u.settings.contact.port, 9400);
            let blank_prefix = " ".repeat(360) + "A";
            enter(&mut u, EditField::NotifBody, &blank_prefix, paste);
            assert_eq!(u.active_edit, Some(EditField::NotifBody));
        }
    }
}
