//! The saved value is never an input default. A blank draft is always a no-op.
//! Clear requires a distinct action, at a different location from its trigger.
use super::*;

pub(super) const CLEAR: &str = "clear_huawei_id";

impl UiState {
    pub(super) fn account_panel(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        r: Rect,
        saved: bool,
        inp: InputState,
    ) -> UiAction {
        cv.surface(r, p.panel, p.line);
        let x = r.x + 18.;
        let y = r.y + 42.;
        let right = r.x + r.w - 18.;
        let save = Rect::new(right - 268., y, 100., 36.);
        let clear = Rect::new(right - 390., y, 110., 36.);
        let replace = Rect::new(x, y, clear.x - x - 12., 36.);
        let forget = Rect::new(right - 158., y, 158., 36.);
        let header = if saved {
            if cfg!(feature="study"){"Huawei ID saved · simulated"}else{"Huawei ID saved"}
        } else {
            "No Huawei ID saved"
        };
        cv.text(Font::Semibold, 15., x, r.y + 13., p.fg, header);
        let helper = Rect::new(x, r.y + 86., r.w - 36., 31.);
        if self.armed(CLEAR, inp.now) && saved && self.account_draft.is_empty() {
            // A second click at Clear lands on Keep ID, never on confirmation.
            let remove = Rect::new(clear.x - 184., y, 164., 36.);
            cv.text_clip(
                Font::Regular,
                15.,
                Rect::new(x, y, remove.x - x - 10., 36.),
                p.fg,
                "Clear this PC's saved Huawei ID?",
                false,
            );
            cv.text_clip(
                Font::Regular,
                13.,
                helper,
                p.muted,
                "This won't remove your Huawei account or unpair your watch.",
                false,
            );
            let keep = draw_btn(cv, p, clear, "Keep ID", true, false, inp);
            let confirmed = draw_btn(cv, p, remove, "Confirm clear", false, true, inp);
            if keep || confirmed || inp.clicked {
                self.confirm = None;
                self.focus.cancel();
                if confirmed {
                    return UiAction::Watch(WatchCmd::ClearAccountId);
                }
            }
            return UiAction::None;
        }
        if self.confirm.as_ref().is_some_and(|(key, _)| key == CLEAR) {
            self.confirm = None;
        }
        let draft = self.account_draft.clone();
        let hint = if saved {
            "Enter a replacement ID"
        } else {
            "Enter a numeric Huawei ID"
        };
        self.input(cv, p, EditField::AccountId, replace, &draft, hint, inp);
        let value = if self.active_edit == Some(EditField::AccountId) {
            self.edit_buf.trim()
        } else {
            draft.trim()
        };
        let lang = self.settings.language;
        let empty = value.is_empty();
        let valid = !empty && self.edit_error(EditField::AccountId, value).is_none();
        if valid {
            if draw_btn(cv, p, save, crate::i18n::tr(lang, "Save ID"), true, false, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    let id = self.account_draft.trim();
                    if !id.is_empty() && self.edit_error(EditField::AccountId, id).is_none() {
                        let action = UiAction::Watch(WatchCmd::SaveAccountId(id.to_owned()));
                        self.account_draft.clear();
                        self.confirm = None;
                        self.focus.cancel();
                        return action;
                    }
                }
            }
        } else {
            liquid::muted_button(cv, p, save, crate::i18n::tr(lang, "Save ID"));
        }
        if saved && empty {
            if draw_btn(cv, p, clear, crate::i18n::tr(lang, "Clear ID"), false, false, inp) {
                self.confirm = Some((CLEAR.to_owned(), inp.now + Duration::from_secs(10)));
                self.focus.cancel();
                return UiAction::None;
            }
        } else {
            liquid::muted_button(cv, p, clear, crate::i18n::tr(lang, "Clear ID"));
        }
        // Session removal is deliberately not part of either account action.
        let key = "forget_tok";
        if draw_btn(
            cv,
            p,
            forget,
            crate::i18n::tr(
                lang,
                if self.armed(key, inp.now) {
                    "Confirm forget?"
                } else {
                    "Forget session"
                },
            ),
            false,
            true,
            inp,
        ) && self.arm(
            key,
            "Click Forget session again to clear Pulse keys on this PC. Windows pairing stays.",
            inp.now,
        ) {
            return UiAction::Watch(WatchCmd::ForgetSession);
        }
        let (ink, text) = if !empty && !valid {
            (p.err, "Use 6 to 32 digits. Press Esc to cancel editing.")
        } else {
            (
                p.muted,
                if cfg!(feature="study"){"Simulation only. Use a made-up number. No ID is written to disk or sent."}else{"Save keeps your ID on this PC. After pairing, Pulse sends it to your D3 over an encrypted connection."},
            )
        };
        cv.text_clip(Font::Regular, 13., helper, ink, text, false);
        UiAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_snapshot(link: LinkState) -> AppSnapshot {
        AppSnapshot {
            hr: Default::default(),
            watch: crate::watch::WatchSnapshot {
                link,
                account_linked: false,
                account_hint: String::new(),
            },
            tracker: Default::default(),
            vrchat_running: false,
            legacy_error: false,
            feedback: Default::default(),
            pkt_per_sec: 0.0,
            channels: Vec::new(),
            chatbox_preview: String::new(),
            notice_seq: 0,
            notice: String::new(),
        }
    }
    fn account_frame(
        ui: &mut UiState,
        cv: &mut Canvas,
        snap: &AppSnapshot,
        s: f32,
        x: f32,
        down: bool,
        click: bool,
    ) -> UiAction {
        cv.begin(
            (980. * s) as u32,
            (700. * s) as u32,
            s,
            ui.settings.theme.palette()[0],
        );
        ui.render_and_update(
            cv,
            snap,
            InputState {
                mx: x,
                my: 586.,
                down,
                pressed: down,
                clicked: click,
                wheel: 0.,
                now: Instant::now(),
            },
        )
    }
    fn account_click(
        ui: &mut UiState,
        cv: &mut Canvas,
        snap: &AppSnapshot,
        s: f32,
        x: f32,
    ) -> UiAction {
        assert!(matches!(
            account_frame(ui, cv, snap, s, x, true, false),
            UiAction::None
        ));
        account_frame(ui, cv, snap, s, x, false, true)
    }

    #[test]
    fn account_empty_and_repeated_save_never_clear() -> Result<(), String> {
        for scale in [1., 1.25, 1.5] {
            let mut ui = UiState::new(Settings::default(), false);
            ui.page = Page::Media;
            let mut cv = Canvas::new()?;
            let mut snap = fixture_snapshot(LinkState::default());
            snap.watch.account_linked = true;
            let _ = account_frame(&mut ui, &mut cv, &snap, scale, -1., false, false);
            assert!(matches!(
                account_click(&mut ui, &mut cv, &snap, scale, 728.),
                UiAction::None
            ));
            assert!(matches!(
                account_click(&mut ui, &mut cv, &snap, scale, 108.),
                UiAction::None
            ));
            let _ = ui.on_key(Key::Paste, Some("000123456"));
            assert!(
                matches!(account_click(&mut ui,&mut cv,&snap,scale,728.),UiAction::Watch(WatchCmd::SaveAccountId(ref id)) if id=="000123456")
            );
            assert!(matches!(
                account_click(&mut ui, &mut cv, &snap, scale, 728.),
                UiAction::None
            ));
        }
        Ok(())
    }

    #[test]
    fn account_saved_status_does_not_render_a_hint() -> Result<(), String> {
        let mut ui = UiState::new(Settings::default(), false);
        ui.page = Page::Media;
        let mut cv = Canvas::new()?;
        let mut snap = fixture_snapshot(LinkState::default());
        snap.watch.account_linked = true;
        snap.watch.account_hint = "001…45".into();
        let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
        let before = cv.pixels().to_vec();
        snap.watch.account_hint = "999…07".into();
        let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
        assert!(before == cv.pixels(), "account hint disclosed in UI pixels");
        snap.watch.account_linked = false;
        let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
        assert!(before != cv.pixels(), "missing saved-state indicator");
        Ok(())
    }

    #[test]
    fn account_clear_requires_a_distinct_target_and_cancel_is_safe() -> Result<(), String> {
        for scale in [1., 1.25, 1.5] {
            let mut ui = UiState::new(Settings::default(), false);
            ui.page = Page::Media;
            let mut cv = Canvas::new()?;
            let mut snap = fixture_snapshot(LinkState::default());
            snap.watch.account_linked = true;
            let _ = account_frame(&mut ui, &mut cv, &snap, scale, -1., false, false);
            let mut click = |u: &mut UiState, x| account_click(u, &mut cv, &snap, scale, x);
            // Double clicks on the trigger return to the normal controls.
            assert!(matches!(click(&mut ui, 610.), UiAction::None));
            assert!(ui.armed(account::CLEAR, Instant::now()));
            assert!(matches!(click(&mut ui, 610.), UiAction::None));
            assert!(ui.confirm.is_none());
            assert!(matches!(click(&mut ui, 610.), UiAction::None));
            assert!(matches!(ui.on_key(Key::Escape, None), UiAction::None));
            assert!(ui.confirm.is_none());
            assert!(matches!(click(&mut ui, 610.), UiAction::None));
            ui.window_blur();
            assert!(ui.confirm.is_none());
            assert!(matches!(click(&mut ui, 610.), UiAction::None));
            assert!(matches!(
                click(&mut ui, 460.),
                UiAction::Watch(WatchCmd::ClearAccountId)
            ));
            assert!(matches!(click(&mut ui, 460.), UiAction::None));
            assert!(ui.confirm.is_none());
        }
        Ok(())
    }

    #[test]
    fn account_invalid_paste_is_not_silently_truncated_or_saved() -> Result<(), String> {
        for bad in [
            "12x345678",
            "12345",
            "123456789012345678901234567890123",
            "0001234x",
        ] {
            let mut ui = UiState::new(Settings::default(), false);
            ui.page = Page::Media;
            let mut cv = Canvas::new()?;
            let mut snap = fixture_snapshot(LinkState::default());
            snap.watch.account_linked = true;
            let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
            let _ = account_click(&mut ui, &mut cv, &snap, 1., 108.);
            let _ = ui.on_key(Key::Paste, Some(bad));
            assert!(matches!(
                account_click(&mut ui, &mut cv, &snap, 1., 728.),
                UiAction::None
            ));
            assert_eq!(ui.active_edit, Some(EditField::AccountId));
            assert_eq!(ui.edit_buf, bad);
        }
        Ok(())
    }

    #[test]
    fn account_replacement_is_masked_in_both_edit_and_draft() -> Result<(), String> {
        let mut ui = UiState::new(Settings::default(), false);
        ui.page = Page::Media;
        let mut cv = Canvas::new()?;
        let snap = fixture_snapshot(LinkState::default());
        let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
        let mut hashes = Vec::new();
        for fake_id in ["000123456", "987654321"] {
            let _ = account_click(&mut ui, &mut cv, &snap, 1., 108.);
            let _ = ui.on_key(Key::SelectAll, None);
            let _ = ui.on_key(Key::Paste, Some(fake_id));
            let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
            hashes.push(cv.pixels().to_vec());
            let _ = ui.on_key(Key::Enter, None);
            let _ = account_frame(&mut ui, &mut cv, &snap, 1., -1., false, false);
            hashes.push(cv.pixels().to_vec());
        }
        assert!(hashes[0] == hashes[2] && hashes[1] == hashes[3]);
        Ok(())
    }
}
