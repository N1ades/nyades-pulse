//! Offline production UI contract. These tests stop at UiAction; there is no
//! Runtime, native window, Bluetooth, OSC, clipboard, registry or personal file.
#![cfg(all(test, feature = "rust-glass-ui", not(feature = "study")))]
use super::*;
use std::sync::atomic::Ordering;
mod history_panel;
mod pulse_interval;

impl UiState {
    pub(crate) fn has_d3_target(&self) -> bool {
        self.focus.hit(855., 292.) == Some(touch::TEST)
    }
}

struct Surface {
    cv: Canvas,
    ui: UiState,
    snap: AppSnapshot,
    scale: f32,
    fallback: bool,
}

// Disable reading a local draft during construction. No real
// account is read: build WatchSnapshot explicitly, never through Default.
fn fresh_ui(settings: Settings) -> UiState {
    static CONSTRUCT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = CONSTRUCT.lock().unwrap_or_else(|e| e.into_inner());
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::config::AUDIT.store(self.0, Ordering::SeqCst);
        }
    }
    let _restore = Restore(crate::config::AUDIT.swap(true, Ordering::SeqCst));
    UiState::new(settings, false)
}

impl Surface {
    fn new(scale: f32, settings: Settings) -> Result<Self, String> {
        let snap = AppSnapshot {
            hr: Default::default(),
            watch: crate::watch::WatchSnapshot {
                link: LinkState::default(),
                account_linked: false,
                account_hint: String::new(),
            },
            tracker: Default::default(),
            vrchat_running: false,
            legacy_error: false,
            feedback: Default::default(),
            pkt_per_sec: 0.,
            channels: Vec::new(),
            chatbox_preview: String::new(),
            notice_seq: 0,
            notice: String::new(),
        };
        Ok(Self {
            cv: Canvas::new()?,
            ui: fresh_ui(settings),
            snap,
            scale,
            fallback: false,
        })
    }

    fn frame(&mut self, x: f32, y: f32, down: bool, up: bool) -> UiAction {
        self.frame_at(x,y,down,up,Instant::now())
    }
    fn frame_at(&mut self, x:f32, y:f32, down:bool, up:bool, now:Instant)->UiAction {
        let s = self.scale;
        self.ui.sync(&self.snap);
        self.cv.begin(
            (OUTER_W * s).round() as u32,
            (LOGICAL_H * s).round() as u32,
            s,
            self.ui.settings.theme.palette()[0],
        );
        self.cv.start_workspace(true);
        self.cv.rg_fallback = self.fallback;
        // Real path: physical coordinates / scale, then subtract rail once.
        let inp = InputState {
            mx: (x * s).round() / s - RAIL,
            my: (y * s).round() / s,
            pressed: down,
            down,
            clicked: up,
            wheel: 0.,
            now,
        };
        self.ui.render_and_update(&mut self.cv, &self.snap, inp)
    }
    fn settle(&mut self) {
        assert!(matches!(
            self.frame(-80., -40., false, false),
            UiAction::None
        ));
    }
    fn tap(&mut self, x: f32, y: f32) -> UiAction {
        self.settle();
        assert!(matches!(self.frame(x, y, true, false), UiAction::None));
        self.frame(x, y, false, true)
    }
    fn local(&mut self, x: f32, y: f32) -> UiAction {
        self.tap(x + RAIL, y)
    }
    fn nav(&mut self, page: Page, y: f32) {
        assert!(matches!(self.tap(109., y), UiAction::None));
        assert_eq!(self.ui.page, page);
        self.settle();
    }
}

#[test]
fn studio_text_is_an_optional_user_layer() -> Result<(), String> {
    for s in [1., 1.25, 1.5] {
        let mut f = Surface::new(s, Settings::default())?;
        f.ui.page = Page::Studio;
        f.ui.studio_tab = StudioTab::Layers;
        f.settle();
        assert!(f.ui.studio.text.text.is_empty());
        assert_eq!(f.ui.active_edit, None);
        assert!(matches!(f.local(458., 302.), UiAction::None));
        assert_eq!(f.ui.active_edit, Some(EditField::StudioText));
        assert!(f.ui.edit_buf.is_empty());
        for ch in "Кадр | B".chars() {
            f.ui.on_char(ch);
        }
        let _ = f.ui.on_key(Key::Enter, None);
        assert_eq!(f.ui.studio.text.text, "Кадр | B");
        f.settle();
        assert!(matches!(f.local(925., 321.), UiAction::None));
        assert_eq!(f.ui.active_edit, None);
        assert!(f.ui.studio.text.text.is_empty());
        assert_eq!(f.ui.layout_auto.next_due(), None);
    }
    Ok(())
}

#[test]
fn production_eleven_routes_in_the_full_shell_and_solid_fallback() -> Result<(), String> {
    let pages = [
        (Page::Pulse, 105.),
        (Page::Contacts, 141.),
        (Page::Output, 177.),
        (Page::History, 213.),
        (Page::Device, 294.),
        (Page::Alerts, 330.),
        (Page::Health, 366.),
        (Page::Media, 402.),
        (Page::Motion, 438.),
        (Page::Studio, 519.),
        (Page::Faces, 555.),
    ];
    for (scale, fallback) in [(1., false), (1.25, false), (1.5, false), (1.25, true)] {
        let mut f = Surface::new(scale, Settings::parse("background_opacity=20\n"))?;
        f.fallback = fallback;
        for (page, y) in pages {
            f.nav(page, y);
            assert!(f.ui.expanded);
            if fallback {
                assert!(f.cv.mirrors.is_empty());
                assert_eq!(f.cv.glass[4], 1.);
            } else {
                assert!((f.cv.glass[4] - 0.2).abs() < 0.001);
            }
        }
        for (page, _) in pages {
            assert!(matches!(f.ui.on_key(Key::NextPage, None), UiAction::None));
            assert_eq!(f.ui.page, page);
        }
        assert_eq!(f.ui.settings.theme.background_opacity, 20);
        assert!(matches!(f.tap(109., 643.), UiAction::None)); // no simulation switch
        assert!(matches!(f.local(945., 35.), UiAction::Hide));
    }
    Ok(())
}

#[test]
fn production_options_and_opacity_keep_preferences_separate() -> Result<(), String> {
    let mut f = Surface::new(1.5, Settings::parse("background_opacity=20\n"))?;
    assert!(matches!(f.local(709., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::Tools);
    // Language switcher inside compact Options switches cleanly to Russian and back.
    assert!(matches!(f.local(650., 127.), UiAction::None));
    assert_eq!(f.ui.settings.language, crate::i18n::Lang::Ru);
    assert!(matches!(f.local(548., 127.), UiAction::None));
    assert_eq!(f.ui.settings.language, crate::i18n::Lang::En);
    assert!(matches!(f.local(738., 217.), UiAction::ToggleStartup));
    assert!(!f.ui.startup); // this test never dispatches anything to Windows
    if f.ui.overlay != Overlay::None {
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
    }
    assert!(matches!(f.local(810., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    for (x, v) in [(580., 0), (836., 100), (708., 50)] {
        assert!(matches!(f.local(x, 263.), UiAction::None));
        assert_eq!(f.ui.settings.theme.background_opacity, v);
    }
    for (key, v) in [
        (Key::Home, 0),
        (Key::Right, 1),
        (Key::End, 100),
        (Key::Left, 99),
        (Key::Home, 0),
    ] {
        assert!(matches!(f.ui.on_key(key, None), UiAction::None));
        f.settle();
        assert_eq!(f.ui.settings.theme.background_opacity, v);
    }
    for (value, alpha) in [(true, 1.), (false, 0.)] {
        assert!(matches!(f.local(821., 413.), UiAction::None));
        f.settle();
        assert_eq!(f.ui.settings.theme.reduce_transparency, value);
        assert_eq!(f.cv.glass[4], alpha);
        assert_eq!(f.ui.settings.theme.background_opacity, 0);
        let roundtrip = Settings::parse(&f.ui.settings.serialize());
        assert_eq!(roundtrip.theme, f.ui.settings.theme);
    }
    Ok(())
}

#[test]
fn production_cancel_release_cannot_turn_into_connect_or_pair() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    assert!(matches!(
        f.local(490., 465.),
        UiAction::Watch(WatchCmd::Connect)
    ));
    let opening = LinkState::Connecting("Opening Bluetooth".into());
    f.snap.watch.link = opening.clone();
    f.settle();
    assert!(matches!(
        f.frame(RAIL + 490., 465., true, false),
        UiAction::None
    ));
    f.snap.watch.link = LinkState::default();
    assert!(matches!(
        f.frame(RAIL + 490., 465., false, true),
        UiAction::None
    ));
    f.snap.watch.link = opening;
    assert!(matches!(
        f.local(490., 465.),
        UiAction::Watch(WatchCmd::Disconnect)
    ));
    assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
    Ok(())
}

#[test]
fn production_missing_or_wrong_id_routes_to_a_masked_editor_not_pairing() -> Result<(), String> {
    for reason in [
        "Huawei ID required.",
        "Huawei ID mismatch.",
        "Watch idle (Huawei ID required.)",
        "Pair failed: Huawei ID mismatch.",
    ] {
        let mut f = Surface::new(1.25, Settings::default())?;
        f.snap.watch.account_linked = reason.contains("mismatch");
        f.snap.watch.link = LinkState::Disconnected(reason.into());
        assert!(matches!(f.local(490., 465.), UiAction::None));
        f.settle();
        assert_eq!(f.ui.page, Page::Media);
        assert_eq!(f.ui.active_edit, Some(EditField::AccountId));
        assert!(f.ui.edit_buf.is_empty());
        assert!(matches!(
            f.ui.on_key(Key::Paste, Some("000123456")),
            UiAction::None
        ));
        assert!(
            matches!(f.local(728., 586.), UiAction::Watch(WatchCmd::SaveAccountId(ref id)) if id == "000123456")
        );
        assert!(!f.ui.settings.serialize().contains("000123456"));
        assert!(f.ui.account_draft.is_empty());
        assert!(matches!(f.local(728., 586.), UiAction::None));
        f.snap.watch.account_edited(true);
        assert!(f.snap.watch.account_linked);
        f.nav(Page::Pulse, 105.);
        assert!(matches!(
            f.local(490., 465.),
            UiAction::Watch(WatchCmd::Connect)
        ));
        f.settle();
        f.snap.watch.link = LinkState::Connected(Default::default());
        f.snap.watch.account_edited(true);
        assert!(f.snap.watch.link.connected().is_some());
    }
    Ok(())
}

#[test]
fn touch_map_edits_the_avatars_side_and_preserves_every_receiver() -> Result<(), String> {
    for (scale, fallback) in [(1., false), (1.25, false), (1.5, false), (1., true)] {
        let mut f = Surface::new(scale, Settings::default())?;
        f.fallback = fallback;
        f.nav(Page::Contacts, 141.);
        // Front-facing avatar: the avatar's left is on the viewer's right.
        for (i, x, y) in [
            (1, 261., 236.),
            (0, 266., 158.),
            (3, 256., 305.),
            (4, 351., 348.),
            (5, 140., 343.),
            (6, 312., 569.),
            (7, 197., 568.),
            (2, 380., 93.),
        ] {
            let before = f.ui.settings.contact.clone();
            assert!(matches!(f.local(x, y), UiAction::None));
            assert_eq!(f.ui.touch_zone, i);
            assert_eq!(f.ui.settings.contact, before);
            f.local(924., 94.);
            assert!(f.ui.settings.contact.zones[i].enabled);
            f.local(673., 155.);
            assert_eq!(f.ui.active_edit, Some(EditField::ContactAddress(i)));
            f.ui.on_key(Key::Paste, Some(&format!("/avatar/parameters/Test{i}")));
            f.ui.on_key(Key::Enter, None);
        }
        for (i, x, y) in [
            (4, 145., 348.),
            (5, 356., 343.),
            (6, 184., 569.),
            (7, 299., 568.),
            (2, 275., 236.),
            (1, 298., 93.),
        ] {
            f.local(x, y);
            assert_eq!(f.ui.touch_zone, i);
        }
        assert!(matches!(f.local(893., 624.), UiAction::Save));
        let restored = Settings::parse(&f.ui.settings.serialize());
        assert!(!restored.contact.active);
        for (i, zone) in restored.contact.zones.iter().enumerate() {
            assert!(zone.enabled);
            assert_eq!(zone.address, format!("/avatar/parameters/Test{i}"));
        }
    }
    Ok(())
}

#[test]
fn keyboard_can_select_and_preview_a_touch_without_enabling_it() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    let before = f.ui.settings.contact.clone();
    let hand =
        f.ui.focus
            .hit(351., 348.)
            .ok_or("Missing left hand button")?;
    assert_eq!(f.ui.focus.hit(407., 348.), Some(hand));
    for target in [hand, touch::SIM] {
        for _ in 0..50 {
            f.ui.on_key(Key::Tab, None);
            f.settle();
            if f.ui.focus.focused(target) {
                break;
            }
        }
        assert!(f.ui.focus.focused(target));
        if target == hand {
            let other =
                f.ui.focus
                    .hit(140., 348.)
                    .ok_or("Missing right hand button")?;
            f.ui.on_key(Key::BackTab, None);
            f.settle();
            assert!(f.ui.focus.focused(other));
            f.ui.on_key(Key::Tab, None);
            f.settle();
            assert!(f.ui.focus.focused(hand));
        }
        f.ui.on_key(Key::Space, None);
        f.settle();
        assert_eq!(f.ui.touch_zone, 4);
        assert_eq!(f.ui.settings.contact, before);
    }
    assert!(f.ui.touch_demo.is_some());
    Ok(())
}

#[test]
fn touch_map_keeps_selection_and_shared_settings_independent() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    f.frame(RAIL + 140., 343., true, false);
    f.frame(RAIL + 351., 348., false, true);
    assert_eq!(f.ui.touch_zone, 0);
    f.local(407., 348.); // Padding at the end of the left hand label
    f.local(298., 93.); // Already facing front
    assert_eq!(f.ui.touch_zone, 4);
    f.local(924., 94.);
    f.local(920., 402.);
    f.local(900., 464.);
    for (x, y, field, value) in [
        (161., 628., EditField::ContactPort, "9012"),
        (555., 539., EditField::ContactThreshold, "72"),
        (716., 539., EditField::ContactHold, "300"),
        (895., 539., EditField::ContactCooldown, "3500"),
    ] {
        f.local(x, y);
        assert_eq!(f.ui.active_edit, Some(field));
        f.ui.on_key(Key::Paste, Some(value));
        f.ui.on_key(Key::Enter, None);
    }
    assert!(matches!(f.local(893., 624.), UiAction::Save));
    let c = Settings::parse(&f.ui.settings.serialize()).contact;
    assert!(c.active && c.zones[4].enabled && !c.zones[5].enabled);
    assert_eq!(c.trigger, crate::contact::Trigger::Both);
    assert_eq!(
        (c.port, c.threshold_pct, c.hold_ms, c.cooldown_ms),
        (9012, 72, 300, 3500)
    );
    Ok(())
}

#[test]
fn turning_the_avatar_keeps_the_zone_grid_aligned() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    for view in [298., 380., 298.] {
        f.local(view, 93.);
        f.settle();
        for (x, y) in [
            (228., 160.),
            (228., 232.),
            (228., 304.),
            (104., 352.),
            (352., 352.),
            (160., 568.),
            (296., 568.),
        ] {
            let rect = f.ui.focus.hit(x, y).ok_or("Missing zone button")?;
            assert_eq!(rect, Rect::new(x - 59., y - 18., 118., 36.));
        }
    }
    Ok(())
}

#[test]
fn each_zone_is_one_button_from_edge_to_edge() -> Result<(), String> {
    for (scale, fallback) in [(1., false), (1.25, false), (1.5, false), (1., true)] {
        let mut f = Surface::new(scale, Settings::default())?;
        f.fallback = fallback;
        f.nav(Page::Contacts, 141.);
        let before = f.ui.settings.contact.clone();
        for (zone, x, y) in [
            (0, 228., 160.),
            (1, 228., 232.),
            (3, 228., 304.),
            (5, 104., 352.),
            (4, 352., 352.),
            (7, 160., 568.),
            (6, 296., 568.),
            (2, 228., 232.),
        ] {
            if zone == 2 {
                f.local(380., 93.);
            }
            let r = f.ui.focus.hit(x, y).ok_or("No button at the landmark")?;
            assert!(r.w >= 88. && r.h >= 34.);
            for edge in [r.x + 3., r.x + r.w * 0.5, r.x + r.w - 3.] {
                f.local(266., 158.);
                if zone == 0 {
                    f.local(261., 236.);
                }
                assert_eq!(f.ui.focus.hit(edge, y), Some(r));
                assert!(matches!(f.local(edge, y), UiAction::None));
                assert_eq!(f.ui.touch_zone, zone);
                assert_eq!(f.ui.settings.contact, before);
            }
        }
        // Old side labels must no longer accept clicks.
        assert!(f.ui.focus.hit(386., 236.).is_none());
    }
    Ok(())
}

#[test]
fn production_touch_simulation_and_watch_action_never_cross() -> Result<(), String> {
    let mut f = Surface::new(1.5, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    assert!(matches!(f.local(650., 292.), UiAction::None));
    assert!(f.ui.touch_demo.is_some());
    assert!(f.ui.touch_map.ripple.is_some() && f.ui.animating());
    f.ui.touch_map.ripple = Some(Instant::now() - Duration::from_secs(1));
    f.settle();
    assert!(f.ui.touch_map.ripple.is_none());
    f.ui.settings.theme.reduce_motion = true;
    assert!(matches!(f.local(650., 292.), UiAction::None));
    assert!(f.ui.touch_map.ripple.is_none() && !f.ui.animating());
    assert!(!f.ui.settings.contact.active);
    assert!(matches!(
        f.frame(RAIL + 855., 292., true, false),
        UiAction::None
    ));
    f.snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
        layout_session: 72,
        contact_device: crate::watch::contact_gate::ContactDevice::CurrentD3,
        info: crate::proto::ProductInfo {
            model: "RIV-B10".into(),
            ..Default::default()
        },
        ..Default::default()
    }));
    assert!(matches!(
        f.frame(RAIL + 855., 292., false, true),
        UiAction::None
    ));
    assert!(matches!(f.local(650., 292.), UiAction::None));
    assert!(matches!(f.local(855., 292.), UiAction::TestTouch(0, _)));
    f.snap.feedback.cooldown_ms = 2500;
    assert!(matches!(f.local(855., 292.), UiAction::None));
    Ok(())
}

#[test]
fn production_touch_zero_and_long_times_are_not_clamped() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    for (hold, cooldown, threshold) in [(0u64, 0u64, 0), (60001, 912345, 100), (u64::MAX, u64::MAX, 1)] {
        for (x, value) in [(716., hold.to_string()), (895., cooldown.to_string()), (555., threshold.to_string())] {
            f.local(x, 539.);
            f.ui.on_key(Key::SelectAll, None);
            f.ui.on_key(Key::Paste, Some(&value));
            f.ui.on_key(Key::Enter, None);
            assert_eq!(f.ui.active_edit, None, "{value}");
        }
        assert!(matches!(f.local(893., 624.), UiAction::Save));
        let c = Settings::parse(&f.ui.settings.serialize()).contact;
        assert_eq!((c.hold_ms,c.cooldown_ms,c.threshold_pct), (hold,cooldown,threshold));
    }
    for bad in ["-1", "18446744073709551616", "1.5", ""] {
        f.local(895.,539.);
        f.ui.on_key(Key::SelectAll,None);
        f.ui.on_key(Key::Paste, Some(bad));
        f.ui.on_key(Key::Enter, None);
        assert_eq!(f.ui.active_edit,Some(EditField::ContactCooldown));
        assert_eq!(f.ui.settings.contact.cooldown_ms,u64::MAX);
        f.ui.on_key(Key::Escape,None);
    }
    Ok(())
}

#[test]
fn production_touch_bonded_suffix_only_on_same_idle_authorized_session() -> Result<(), String> {
    use crate::watch::{ConnectedWatch, TransferState, contact_gate};
    for scale in [1.0, 1.25, 1.5] {
        let mut f = Surface::new(scale, Settings::default())?;
        f.nav(Page::Contacts, 141.);
        assert!(!f.ui.settings.contact.active);
        assert!(f.ui.settings.contact.zones.iter().all(|z| !z.enabled));
        let sample = ConnectedWatch {
            layout_session: 91,
            contact_device: contact_gate::ContactDevice::authenticated(
                crate::win::is_watch_d3("HUAWEI WATCH D3-A1F"),
                &crate::proto::ProductInfo::parse(&crate::proto::Tlv::new().str(0x0A,"Riva-B10"))),
            info: crate::proto::ProductInfo::parse(&crate::proto::Tlv::new().str(0x0A,"Riva-B10")),
            name: "untrusted saved alias".into(),
            ..Default::default()
        };
        let set = |f: &mut Surface, w: ConnectedWatch| {
            f.snap.watch.link = LinkState::Connected(Box::new(w));
        };
        set(&mut f, sample.clone());
        assert!(matches!(f.local(650., 292.), UiAction::None));
        assert!(matches!(f.local(855., 292.), UiAction::TestTouch(0, 91)));
        f.settle();
        f.snap.feedback.cooldown_ms = 2460;
        assert!(matches!(f.local(855., 292.), UiAction::None));
        f.snap.feedback.cooldown_ms = 0;
        for kind in 0..4 {
            set(&mut f, sample.clone());
            f.settle();
            assert!(matches!(f.frame(RAIL + 855., 292., true, false), UiAction::None));
            let mut changed = sample.clone();
            match kind {
                0 => changed.transfer = TransferState::Running { label:"fixture".into(), pct:10 },
                1 => changed.contact_device=contact_gate::ContactDevice::Unconfirmed,
                2 => changed.contact_device=contact_gate::ContactDevice::Conflict,
                _ => changed.layout_session += 1,
            }
            set(&mut f, changed);
            assert!(matches!(f.frame(RAIL + 855., 292., false, true), UiAction::None));
            if kind != 3 { assert!(matches!(f.local(855., 292.), UiAction::None)); }
        }
        f.snap.watch.link = LinkState::default();
        assert!(matches!(f.local(855., 292.), UiAction::None));
    }
    Ok(())
}

#[test]
fn production_archived_rules_are_inert_in_navigation_and_editing() -> Result<(), String> {
    let source="rules_live=1\nrule_port=9312\nrule=broken\nrule=1|z0|both|0.65|b|state|1|250|/avatar/parameters/Test\n";
    for scale in [1.,1.25,1.5] {
        let mut f=Surface::new(scale, Settings::parse(source))?;
        f.nav(Page::Contacts,141.);
        assert!(f.ui.edit_error(EditField::ContactPort,"9312").is_none());
        assert!(f.ui.edit_error(EditField::ContactAddress(0),"/avatar/parameters/Test").is_none());
        assert!(matches!(f.ui.on_key(Key::NextPage,None),UiAction::None));
        assert_eq!(f.ui.page,Page::Output);
        f.settle();
        assert_eq!(PAGES.len(),11);
        assert!(f.ui.settings.serialize().contains(source));
        assert!(matches!(f.ui.on_key(Key::PreviousPage,None),UiAction::None));
        assert_eq!(f.ui.page,Page::Contacts);
        f.tap(109.,70.);
        f.nav(Page::Device,150.);
        assert_eq!(f.ui.page,Page::Device);
    }
    Ok(())
}

#[test]
fn production_canvas_excludes_the_three_unlicensed_font_sources() {
    let canvas = include_str!("../canvas.rs").to_ascii_lowercase();
    for retired in [
        "nemesys-regular.ttf",
        "realtimetextroundedtest-regular.otf",
        "realtimetextroundedtest-semibold.otf",
    ] {
        assert!(
            !canvas.contains(retired),
            "retired face in production canvas: {retired}"
        );
    }
}

// The normal (not study) frame path, but no runtime is constructed and no
// actions are dispatched. The only persisted fixture is a fresh test-owned
// LOCALAPPDATA in target, shared across two independent test processes.
#[test]
fn appearance_production_mouse_keyboard_and_forced_solid() -> Result<(), String> {
    for s in [1.0, 1.25, 1.5] {
        let mut f = Surface::new(s, Settings::parse("background_opacity=20\n"))?;
        assert!(matches!(f.local(810., 35.), UiAction::None));
        assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
        for (x, v) in [(580., 0), (836., 100), (708., 50)] {
            assert!(matches!(f.local(x, 311.), UiAction::None));
            f.settle();
            assert_eq!(f.ui.settings.theme.background_blur, v);
            assert_eq!(f.ui.settings.theme.background_opacity, 20);
            assert!((f.cv.glass[11] - f32::from(v)/100.).abs()<0.0001);
        }
        for (key, v) in [(Key::Home,0),(Key::Right,1),(Key::End,100),(Key::Left,99)] {
            assert!(matches!(f.ui.on_key(key,None),UiAction::None));
            f.settle();
            assert_eq!(f.ui.settings.theme.background_blur, v);
        }
        f.fallback=true;
        f.settle();
        assert_eq!(f.cv.glass[4],1.);
        assert!(!f.ui.settings.theme.reduce_transparency);
        assert!(matches!(f.local(821.,413.),UiAction::None));
        f.settle();
        assert!(f.ui.settings.theme.reduce_transparency,
            "The GPU fallback is not the user's saved preference");
        assert!(matches!(f.local(821.,457.),UiAction::None));
        f.settle();
        assert!(f.ui.settings.theme.reduce_motion);
        assert_eq!(f.ui.settings.theme.background_blur,99);
        assert_eq!(f.ui.settings.theme.background_opacity,20);
    }
    Ok(())
}

#[test]
fn appearance_restart_phases() -> Result<(), String> {
    use std::{env,fs,process::Command,time::SystemTime};
    const ID:&str="NYADES_APPEARANCE_TEST_PHASE";
    if let Some(phase)=env::var_os(ID) {
        let path=crate::config::data_dir()?;
        let root=env::current_dir().unwrap().join("target").join("appearance-restart");
        assert!(path.starts_with(&root));
        assert_eq!(path.parent().unwrap().parent().unwrap(),root);
        let fixture=Settings::parse("theme=6\ncustom=061104,1A2521,FCFAF8,71EEC1\nbackground_opacity=20\nhue_shift=-67\nreduce_motion=1\nosc_port=9050\n");
        assert_eq!(fixture.theme.background_blur,60);
        let mut wanted=fixture.clone();
        wanted.theme.background_blur=87;
        let mut clear=wanted.clone();
        clear.theme.background_opacity=0;
        clear.theme.background_blur=69;
        match phase.to_str() {
            Some("fresh")=>{
                assert!(!path.exists());
                let f=Surface::new(1.25, Settings::load())?;
                assert_eq!(f.ui.settings.theme,theme::Theme::default());
                assert_eq!(f.ui.settings.theme.background_opacity,9);
                assert!(!path.exists());
            }
            Some("save")=>{
                assert!(!path.exists());
                let mut f=Surface::new(1.25,fixture)?;
                assert!(matches!(f.local(810.,35.),UiAction::None));
                assert!(matches!(f.local(803.,311.),UiAction::None));
                assert_eq!(f.ui.settings,wanted);
                f.ui.settings.save()?;
            }
            Some("load")=>{
                assert!(path.join("settings.ini").is_file());
                let f=Surface::new(1.25,Settings::load())?;
                assert_eq!(f.ui.settings,wanted);
            }
            Some("save-clear")=>{
                let mut f=Surface::new(1.25,Settings::load())?;
                assert_eq!(f.ui.settings,wanted);
                assert!(matches!(f.local(810.,35.),UiAction::None));
                let _=f.local(580.,263.);
                let _=f.local(757.,311.);
                assert_eq!(f.ui.settings,clear);
                f.ui.settings.save()?;
            }
            Some("load-clear")=>{
                let mut f=Surface::new(1.25,Settings::load())?;
                assert_eq!(f.ui.settings,clear);
                f.settle();
                assert_eq!((f.cv.glass[4],f.cv.glass[11]),(0.,0.69));
                let _=f.local(810.,35.);
                f.settle();
                let _=f.ui.on_key(Key::BackTab,None);
                f.settle();
                let _=f.ui.on_key(Key::Enter,None);
                f.settle();
                assert_eq!(f.ui.settings.theme,theme::Theme::default());
                f.ui.settings.save()?;
            }
            Some("load-reset")=>{
                clear.theme=theme::Theme::default();
                assert_eq!(Settings::load(),clear);
            }
            _=>panic!("Test phase not allowed"),
        }
        return Ok(());
    }
    let base=env::current_dir().unwrap().join("target/appearance-restart");
    let scratch=base.join(format!("{}-{}",std::process::id(),
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir_all(&base).map_err(|e|e.to_string())?;
    fs::create_dir(&scratch).map_err(|e|e.to_string())?;
    for phase in ["fresh","save","load","save-clear","load-clear","load-reset"] {
        let result=Command::new(env::current_exe().unwrap())
            .args(["--exact","ui::production_tests::appearance_restart_phases","--test-threads=1"])
            .env("LOCALAPPDATA",&scratch).env("APPDATA",&scratch).env("USERPROFILE",&scratch)
            .env(ID,phase).output().map_err(|e|e.to_string())?;
        let report=String::from_utf8_lossy(&result.stdout);
        assert!(result.status.success() && report.contains("1 passed"),"{}: {}",phase,report);
    }
    Ok(())
}

#[test]
fn live_hr_switch_works_before_connect_and_with_readings() -> Result<(), String> {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut f = Surface::new(scale, Settings::default())?;
        let original = f.ui.settings.clone();
        let toggle = |f: &mut Surface, state: &str| {
            assert!(matches!(f.local(902., 97.), UiAction::None));
            assert!(f.ui.settings.serialize().lines().any(|line| line == state));
            assert_eq!(f.ui.settings.watch.flags, original.watch.flags);
            assert_eq!(f.ui.settings.osc, original.osc);
            assert_eq!(f.ui.settings.archived_rules, original.archived_rules);
        };
        toggle(&mut f, "watch_live_hr=0");
        f.snap.watch.link = LinkState::Connected(Default::default());
        toggle(&mut f, "watch_live_hr=1");
        f.snap.hr.live = true;
        f.snap.hr.bpm = 73;
        f.snap.hr.history = vec![(72, 72), (73, 72)];
        toggle(&mut f, "watch_live_hr=0");
        f.settle();
        assert_eq!(f.ui.page, Page::Pulse);
        toggle(&mut f, "watch_live_hr=1");
    }
    Ok(())
}

#[test]
fn live_hr_reconnect_is_explicit_and_never_interrupts_a_transfer() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    f.snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
        bg_hr_active: true,
        live_hr_needs_reconnect: true,
        transfer: TransferState::Running { label: "Test".into(), pct: 10 },
        ..Default::default()
    }));
    assert!(matches!(f.local(901., 94.), UiAction::None));
    assert!(!f.ui.settings.watch.live_hr);
    assert!(matches!(f.local(490., 466.), UiAction::None));
    f.ui.go(Page::Pulse);
    if let Some(w) = f.snap.watch.link.connected_mut() {
        w.transfer = TransferState::Idle;
    }
    f.settle();
    assert!(matches!(f.local(490., 466.), UiAction::Watch(WatchCmd::Connect)));
    assert!(!f.ui.settings.watch.live_hr);
    Ok(())
}

#[test]
fn appearance_settings_rows_keep_press_release_and_one_target() -> Result<(), String> {
    for s in [1.0,1.25,1.5] {
        let mut f=Surface::new(s,Settings::parse("background_opacity=0\n"))?;
        for (page,row,x,y,bit) in [
            (Page::Alerts,330.,895.,136.,WatchFlags::AUTO_WEATHER),
            (Page::Alerts,330.,894.,424.,WatchFlags::WIN_NOTIFS),
            (Page::Alerts,330.,640.,463.,WatchFlags::MEDIA_BRIDGE),
            (Page::Alerts,330.,844.,463.,WatchFlags::FIND_PC),
            (Page::Health,366.,400.,271.,WatchFlags::HRV_RRI),
            (Page::Health,366.,400.,317.,WatchFlags::AUTO_HR),
            (Page::Health,366.,400.,363.,WatchFlags::TRUSLEEP),
            (Page::Health,366.,400.,409.,WatchFlags::AUTO_SPO2),
        ] {
            f.nav(page,row);
            let before=f.ui.settings.clone();
            let mut expected=before.clone();
            expected.watch.flags.toggle(bit);
            assert!(matches!(f.local(x,y),UiAction::None));
            assert_eq!(f.ui.settings,expected);
            assert!(matches!(f.local(x,y),UiAction::None));
            assert_eq!(f.ui.settings,before);
        }
    }
    Ok(())
}

#[test]
fn appearance_black_levels_and_quiet_form() -> Result<(), String> {
    let settings = Settings::parse("theme=0\nbackground_opacity=70\n");
    let p=Paint::from(settings.theme);
    for shift in [0u32,8,16] {
        let c=|v:u32| (v>>shift)&255;
        assert!(c(p.bg)<=13, "Near-black canvas, not raised chrome");
        assert!(c(p.panel)>=c(p.bg)+12 && c(p.raised)>=c(p.panel)+12);
    }
    assert!(theme::ratio(p.fg,p.muted)>1.25);
    for grade in [p.bg,p.panel,p.raised] {assert!(theme::ratio(grade,p.muted)>=4.5);}
    for scale in [1.,1.25,1.5] {
        let mut f=Surface::new(scale,settings.clone())?;
        f.nav(Page::Contacts,141.);
        // The RC5 avatar replaced the list. A stale list click must not
        // change a receiver; the chest button is centred on the figure.
        let contact=f.ui.settings.contact.clone();
        assert!(matches!(f.local(90.,163.),UiAction::None));
        assert_eq!(f.ui.touch_zone,0);
        assert!(matches!(f.local(228.,232.),UiAction::None));
        assert_eq!(f.ui.touch_zone,1);
        assert_eq!(f.ui.settings.contact,contact);
        assert!(matches!(f.local(810.,35.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::ThemeMenu);
        assert!(matches!(f.ui.on_key(Key::Escape,None),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::None);
    }
    Ok(())
}

#[test]
fn appearance_system_limits_never_become_profile_values() -> Result<(), String> {
    let settings=Settings::parse("theme=0\nbackground_opacity=20\nbackground_blur=77\n");
    let mut f=Surface::new(1.25,settings.clone())?;
    for (solid,still,high_contrast) in [
        (false,true,false),(true,false,false),(false,false,true),(false,false,false)
    ]{
        f.cv.accessibility=crate::canvas::Accessibility{solid,still,high_contrast};
        f.settle();
        assert_eq!(f.cv.glass[4],if solid||high_contrast {1.}else{0.20});
        assert_eq!(f.cv.glass[23],if still||high_contrast {0.}else{1.});
        assert_eq!(f.ui.settings.theme,settings.theme);
        assert!(matches!(f.local(810.,35.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::ThemeMenu);
        if solid||high_contrast {
            let _=f.local(708.,311.);
            assert_eq!(f.ui.settings.theme,settings.theme);
        }
        let _=f.ui.on_key(Key::Escape,None);
    }
    Ok(())
}

/// A fresh install and an explicit, reversible appearance reset only change
/// appearance. Old INIs keep the meaning of absent keys and saved overrides.
#[test]
fn appearance_custom_zero_defaults_and_reset_scope() -> Result<(), String> {
    let desired=theme::Theme {
        index:6, custom:[0x000500,0x2c2c2c,0xffffff,0xffffff],
        hue_shift:10, background_opacity:9, background_blur:69,
        reduce_motion:false, reduce_transparency:false,
    };
    assert_eq!(Settings::default().theme,desired);
    assert_eq!(Settings::parse("").theme,desired);
    assert_eq!(Settings::parse(&Settings::default().serialize()).theme,desired);
    let old=Settings::parse("theme=3\nbackground_opacity=70\n");
    assert_eq!((old.theme.index,old.theme.hue_shift,old.theme.background_blur),(3,0,60));
    let input=Settings::parse("theme=6\ncustom=061104,1A2521,FCFAF8,71EEC1\nhue_shift=-67\nbackground_opacity=0\nbackground_blur=0\nreduce_motion=1\nreduce_transparency=1\nosc_port=9050\ncontact_hold_ms=130\n");
    assert_eq!(Settings::parse(&input.serialize()),input);
    assert_eq!(input.theme.custom,[0x061104,0x1a2521,0xfcfaf8,0x71eec1]);
    let mut reset=input.clone();
    reset.theme=desired;
    for scale in [1.,1.25,1.5] {
        let mut f=Surface::new(scale,input.clone())?;
        assert!(matches!(f.local(810.,35.),UiAction::None));
        assert!(matches!(f.local(330.,530.),UiAction::None));
        f.settle();
        assert_eq!(f.ui.overlay,Overlay::ThemeMenu);
        assert_eq!(f.ui.settings,reset,"reset must not change anything beyond Theme");
        assert!(matches!(f.local(476.,530.),UiAction::None));
        f.settle();
        assert_eq!(f.ui.settings,input,"undo restores custom palette and accessibility");
        assert!(matches!(f.local(330.,530.),UiAction::None));
        assert!(matches!(f.local(805.,146.),UiAction::None)); // Reset hue still means 0
        assert_eq!(f.ui.settings.theme.hue_shift,0);
        assert_eq!(f.ui.settings.theme.background_opacity,9);
    }
    Ok(())
}

#[test]
fn appearance_custom_zero_accepts_mouse_keys_and_accessibility() -> Result<(),String>{
    for scale in [1.,1.25,1.5] {
        let mut f=Surface::new(scale,Settings::parse("background_opacity=0\nbackground_blur=0\n"))?;
        assert!(matches!(f.local(810.,35.),UiAction::None));
        assert!(matches!(f.local(757.,311.),UiAction::None));
        f.settle();
        assert_eq!(f.ui.settings.theme.background_blur,69);
        for (key,value) in [(Key::Home,0),(Key::Right,1),(Key::End,100),(Key::Left,99)] {
            let _=f.ui.on_key(key,None);
            f.settle();
            assert_eq!(f.ui.settings.theme.background_blur,value);
            // app.rs immediately repaints after an in-frame slider update.
            f.settle();
            assert_eq!(f.ui.settings.theme.background_opacity,0);
            assert_eq!(f.cv.glass[4],0.);
            assert!((f.cv.glass[11]-f32::from(value)/100.).abs()<1e-4);
        }
        let _=f.ui.on_key(Key::BackTab,None);
        f.settle();
        let _=f.ui.on_key(Key::Home,None);
        f.settle();
        let _=f.ui.on_key(Key::Tab,None);
        f.settle();
        let _=f.ui.on_key(Key::Left,None);
        f.settle();
        assert_eq!(f.ui.settings.theme.background_blur,98);
        for mode in [1,2,3,4] {
            f.fallback=mode==1;
            f.cv.accessibility.solid=mode==2;
            f.cv.accessibility.high_contrast=mode==3;
            f.ui.settings.theme.reduce_transparency=mode==4;
            f.settle();
            assert_eq!(f.cv.glass[4],1.);
            assert!(matches!(f.local(580.,311.),UiAction::None));
            assert_eq!(f.ui.settings.theme.background_blur,98);
            assert_eq!(f.ui.settings.theme.background_opacity,0);
        }
        f.ui.settings.theme.reduce_transparency=false;
        f.settle();
        assert_eq!(f.cv.glass[4],0.);
        assert_eq!(f.cv.glass[11],0.98);
        assert!(matches!(f.local(836.,263.),UiAction::None));
        assert!(matches!(f.local(580.,311.),UiAction::None));
        assert_eq!(f.ui.settings.theme.background_opacity,100);
        assert_eq!(f.ui.settings.theme.background_blur,98);
    }
    Ok(())
}

/// A writer keeps the actual Appearance overlay open while a separate
/// process parses its saved values. Neither process can use an owner path.
#[test]
fn appearance_autosave_without_hiding_or_applying_watch_settings() -> Result<(), String> {
    use crate::config::AppearanceSave;
    use std::{env,fs,process::Command,time::SystemTime};
    const PHASE:&str="NYADES_TEST_AUTOSAVE_PHASE";
    const NAME:&str="ui::production_tests::appearance_autosave_without_hiding_or_applying_watch_settings";
    const OTHER:&str="# future preferences\r\nunknown_extension=unchanged\r\nosc_port=9050\r\nwin_notifs=0\r\nstep_goal=6500\r\ncontact_hold_ms=130";
    let root=env::current_dir().unwrap().join("target").join("appearance-autosave");
    let run=|phase:&str,workspace:&std::path::Path|->Result<(),String>{
        let result=Command::new(env::current_exe().unwrap())
            .args(["--exact",NAME,"--test-threads=1","--nocapture"])
            .env("LOCALAPPDATA",workspace).env("APPDATA",workspace).env("USERPROFILE",workspace)
            .env(PHASE,phase).output().map_err(|e|e.to_string())?;
        let report=String::from_utf8_lossy(&result.stdout);
        let err=String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success() && report.contains("1 passed"),"{phase}: {report} {err}");
        if phase=="writer"{print!("{report}");}
        Ok(())
    };
    let Some(phase)=env::var_os(PHASE) else {
        let scratch=root.join(format!("{}-{}",std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&root).map_err(|e|e.to_string())?;
        fs::create_dir(&scratch).map_err(|e|e.to_string())?;
        run("writer",&scratch)?;
        return Ok(());
    };
    let dir=crate::config::data_dir()?;
    let scratch=dir.parent().unwrap();
    assert_eq!(scratch.parent().unwrap(),root);
    assert_eq!(dir,scratch.join("NyadesPulse"));
    let file=dir.join("settings.ini");
    if phase=="reader" {
        let disk=Settings::load();
        assert_eq!((disk.theme.background_opacity,disk.theme.background_blur),(0,69));
        assert_eq!(disk.osc.port,9050);
        assert_eq!(disk.watch.step_goal,6500);
        assert_eq!(disk.contact.hold_ms,130);
        let contents=fs::read_to_string(&file).unwrap();
        assert!(contents.starts_with('\u{feff}') && contents.ends_with(OTHER));
        assert_eq!(contents.matches("background_opacity=").count(),1);
        return Ok(());
    }
    assert_eq!(phase,"writer");
    fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let original=format!("\u{feff}theme=6\r\nbackground_opacity=19\r\nbackground_opacity=20\r\nbackground_blur=69\r\n{OTHER}");
    fs::write(&file,&original).unwrap();
    let mut surface=Surface::new(1.25,Settings::load())?;
    let mut save=AppearanceSave::new(surface.ui.settings.theme);
    // Model unrelated, uncommitted changes. They must not be serialized.
    surface.ui.settings.osc.port=9123;
    surface.ui.settings.watch.step_goal=9000;
    surface.ui.settings.contact.hold_ms=350;
    let _=surface.local(810.,35.);
    let start=Instant::now()-Duration::from_secs(2);
    for i in 0..300u64 {
        let mut t=surface.ui.settings.theme;
        t.background_opacity=(i%100) as u8;
        assert!(!save.tick(t,true,start+Duration::from_millis(i*4))?);
    }
    assert_eq!(fs::read_to_string(&file).unwrap(),original);
    // The last actual mouse sample sits at the left endpoint. No release,
    // Done, close or Save command is required after the short quiet interval.
    let _=surface.frame(580.+RAIL,263.,true,false);
    assert_eq!(surface.ui.settings.theme.background_opacity,0);
    let at=Instant::now();
    assert!(!save.tick(surface.ui.settings.theme,true,at)?);
    let first=loop {
        if save.tick(surface.ui.settings.theme,true,Instant::now())? {break at.elapsed();}
        assert!(at.elapsed()<Duration::from_secs(2),"a paused drag never auto-saved");
        std::thread::sleep(Duration::from_millis(8));
    };
    assert!(first>=Duration::from_millis(150));
    assert_eq!(surface.ui.overlay,Overlay::ThemeMenu);
    run("reader",scratch)?;
    assert_eq!(surface.ui.overlay,Overlay::ThemeMenu);
    let stamp=fs::metadata(&file).unwrap().modified().unwrap();
    let _=surface.frame(580.+RAIL,263.,false,true);
    for _ in 0..240 {
        assert!(!save.tick(surface.ui.settings.theme,false,Instant::now())?);
    }
    assert_eq!(stamp,fs::metadata(&file).unwrap().modified().unwrap());
    // Release and keyboard changes flush without waiting for another frame.
    let _=surface.frame(708.+RAIL,311.,true,false);
    assert_eq!(surface.ui.settings.theme.background_blur,50);
    assert!(!save.tick(surface.ui.settings.theme,true,Instant::now())?);
    let _=surface.frame(708.+RAIL,311.,false,true);
    assert!(save.tick(surface.ui.settings.theme,false,Instant::now())?);
    assert_eq!(Settings::load().theme.background_blur,50);
    let _=surface.ui.on_key(Key::Right,None);
    surface.settle();
    assert!(save.tick(surface.ui.settings.theme,false,Instant::now())?);
    assert_eq!(Settings::load().theme.background_blur,51);
    // A final dismissal flushes any outstanding edit.
    surface.ui.settings.theme.hue_shift=-53;
    assert!(!save.tick(surface.ui.settings.theme,true,Instant::now())?);
    let _=surface.local(800.,98.);
    assert_eq!(surface.ui.overlay,Overlay::None);
    assert!(save.tick(surface.ui.settings.theme,false,Instant::now())?);
    assert_eq!(Settings::load().theme.hue_shift,-53);
    assert!(fs::read_to_string(&file).unwrap().ends_with(OTHER));
    // A paused write can be denied by an external lock. Do not retry on
    // idle; releasing the pointer must still flush the final value.
    let blocker = dir.join(format!("settings.appearance-{}.tmp",std::process::id()));
    fs::write(&blocker,b"fixture").unwrap();
    let time=Instant::now();
    surface.ui.settings.theme.hue_shift=-52;
    assert!(!save.tick(surface.ui.settings.theme,true,time)?);
    assert!(save.tick(surface.ui.settings.theme,true,time+Duration::from_secs(1)).is_err());
    assert_eq!(fs::read(&blocker).unwrap(),b"fixture");
    fs::remove_file(&blocker).unwrap();
    assert!(!save.tick(surface.ui.settings.theme,true,time+Duration::from_secs(2))?);
    assert!(save.tick(surface.ui.settings.theme,false,time+Duration::from_secs(2))?);
    assert_eq!(Settings::load().theme.hue_shift,-52);
    // Retired rule records are inert text, never an obstacle to saving appearance.
    let old=b"rule=not-valid\n";
    fs::write(&file,old).unwrap();
    surface.ui.settings.theme.hue_shift+=1;
    assert!(save.tick(surface.ui.settings.theme,false,Instant::now())?);
    assert!(fs::read(&file).unwrap().ends_with(old));
    assert_eq!(Settings::load().theme, surface.ui.settings.theme);
    // Binary and damaged files must never be repaired implicitly.
    for raw in [&b"not\0text\n"[..],&[0xffu8,0xfe,0x01,0][..]] {
        fs::write(&file,raw).unwrap();
        surface.ui.settings.theme.hue_shift+=1;
        assert!(save.tick(surface.ui.settings.theme,false,Instant::now()).is_err());
        assert_eq!(fs::read(&file).unwrap(),raw);
        assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
    }
    // A fresh profile gets seven keys, not a snapshot of unsaved drafts.
    fs::remove_file(&file).unwrap();
    surface.ui.settings.theme=theme::Theme::default();
    surface.ui.settings.theme.background_blur=0;
    assert!(save.tick(surface.ui.settings.theme,false,Instant::now())?);
    let fresh=fs::read_to_string(&file).unwrap();
    assert_eq!(fresh.lines().count(),7);
    // An appearance-only file is indistinguishable from an old installation
    // without an explicit OSC mask. Do not silently opt it into Chatbox.
    let mut expected=Settings{theme:surface.ui.settings.theme,..Settings::default()};
    expected.osc.flags.0 &= !(OscFlags::DIGITS | OscFlags::CHATBOX);
    assert_eq!(Settings::load(),expected);
    println!("300 drag frames: 0 writes; quiet commit {first:?}; reader verified while open; 240 idle frames: 0 writes");
    Ok(())
}

#[test]
fn production_output_edits_reach_actual_user_rows() -> Result<(),String>{
    let mut f=Surface::new(1.25,Settings::default())?;
    f.ui.page=Page::Output;
    for (i,bit) in [OscFlags::VRCOSC,OscFlags::NYADES,OscFlags::CLASSIC,OscFlags::DIGITS,OscFlags::CHATBOX].into_iter().enumerate(){
        let mask=f.ui.settings.osc.flags.0;
        assert!(matches!(f.local(889.,321.+i as f32*44.),UiAction::None));
        assert_eq!(f.ui.settings.osc.flags.0,mask^bit);
        assert!(f.ui.settings.osc.custom_routes.is_empty());
    }
    let long=format!("User{}", "A".repeat(300));
    assert!(matches!(f.local(858.,276.),UiAction::None));
    assert_eq!(f.ui.active_edit,Some(EditField::CustomOsc(0)));
    f.ui.on_key(Key::Paste,Some(&long));
    f.ui.on_key(Key::Enter,None);
    f.settle();
    let row=f.ui.settings.osc.custom_routes.first().ok_or("missing row")?;
    assert_eq!(row.address,long);
    assert!(!row.enabled);
    assert!(matches!(f.local(889.,541.),UiAction::None));
    assert!(f.ui.settings.osc.custom_routes[0].enabled);
    assert!(matches!(f.local(524.,132.),UiAction::Save));
    let stored=Settings::parse(&f.ui.settings.serialize());
    assert_eq!(stored.osc,f.ui.settings.osc);
    Ok(())
}

#[test]
fn studio_bridge_five_riva_slots_require_selection_then_one_cosmetic_write()->Result<(),String>{
    for scale in [1.,1.25,1.5]{
        let mut f=Surface::new(scale,Settings::default())?;
        let mut w=studio_sample();
        w.info.model="Riva-B10".into();
        w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
        w.faces[0].face_type=0x11;
        w.video_max=11;
        w.gallery_videos=(1..=11).map(|index|crate::proto::GalleryVideo{
            index,kind:if index<=5{2}else{1},hidden:index>5,mp4:if index<=5{format!("movie{index}.mp4")}else{format!("A100_{index}.mp4")},..Default::default()
        }).collect();
        f.snap.watch.link=LinkState::Connected(Box::new(w.clone()));
        f.ui.page=Page::Studio;
        f.ui.studio.mode=ScreenMode::Video;
        f.ui.studio_tab=StudioTab::Clock;
        f.settle();
        assert!(matches!(f.local(505.,312.),UiAction::None));
        assert_eq!(f.ui.layout_auto.next_due(),None);
        assert!(matches!(f.local(292.,578.),UiAction::None));
        assert_eq!(f.ui.page,Page::Faces);
        assert_eq!(f.ui.face_tab,FaceTab::Video);
        assert!(matches!(f.local(161.,270.),UiAction::None));
        assert_eq!(f.ui.page,Page::Studio);
        assert_eq!(f.ui.slot_target,Some((77,true,"movie1.mp4".into())));
        f.settle();
        assert_eq!(f.ui.layout_auto.next_due(),None);
        assert!(matches!(f.local(570.,312.),UiAction::None));
        let due=f.ui.layout_auto.next_due().ok_or("Riva-B10 clock should arm")?;
        let UiAction::Watch(WatchCmd::AutoLayout(req))=f.frame_at(-5.,-8.,false,false,due) else{return Err("one expected request".into())};
        assert!(req.validate(&w));
        w.gallery_videos[0].mp4="replacement.mp4".into();
        assert!(!req.validate(&w));
    }
    Ok(())
}

fn studio_sample() -> crate::watch::ConnectedWatch {
    let mut w=crate::watch::ConnectedWatch{layout_session:77,gallery_max:20,..Default::default()};
    w.info.model="RIV-B10".into();
    w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
    w.faces.push(crate::proto::InstalledFace{name:"studio".into(),version:"3".into(),face_type:0x21,..Default::default()});
    w.gallery_photos.push(crate::proto::GalleryPhoto{index:0,name:"day.png".into(),..Default::default()});
    w
}

#[test]
fn studio_bridge_edits_are_debounced_no_implicit_push_or_stale_session() -> Result<(), String> {
    for s in [1.,1.25,1.5] {
        let mut f=Surface::new(s,Settings::default())?;
        f.snap.watch.link=LinkState::Connected(Box::new(studio_sample()));
        f.ui.page=Page::Studio;
        f.ui.studio_tab=StudioTab::Clock;
        f.settle();
        assert_eq!(f.ui.layout_auto.next_due(),None);
        // Baked-only backing and manual wrist setting do not touch the watch.
        assert!(matches!(f.local(877.,529.),UiAction::None));
        assert_eq!(f.ui.studio.clock_back.style,studio::BackStyle::Glass);
        assert!(matches!(f.local(809.,468.),UiAction::None));
        assert!(f.ui.studio.layout.wrist_switch);
        assert_eq!(f.ui.layout_auto.next_due(),None);
        assert!(matches!(f.local(505.,312.),UiAction::None));
        assert_eq!(f.ui.studio.layout.font,2);
        let due=f.ui.layout_auto.next_due().ok_or("missing debounce")?;
        assert!(matches!(f.frame_at(-5.,-8.,false,false,due-Duration::from_millis(1)),UiAction::None));
        let UiAction::Watch(WatchCmd::AutoLayout(req))=f.frame_at(-5.,-8.,false,false,due) else{return Err("expected only a cosmetic request".into())};
        assert!(req.validate(&studio_sample()));
        f.settle();
        let _=f.ui.on_key(Key::Escape,None);
        assert!(!req.validate(&studio_sample()));
        assert_eq!(f.ui.layout_auto.next_due(),None);
        // Commit must stay scoped to the session where the edit began.
        assert!(matches!(f.local(453.,466.),UiAction::None));
        assert_eq!(f.ui.active_edit,Some(EditField::ClockHex));
        f.ui.edit_buf="#1A5762".into();
        let mut new=studio_sample();new.layout_session=78;
        f.snap.watch.link=LinkState::Connected(Box::new(new));
        f.settle();
        assert_eq!(f.ui.active_edit,None);
        assert_eq!(f.ui.layout_auto.next_due(),None);
        assert_ne!(f.ui.studio.clock_rgb(),0x1A5762);
        assert!(matches!(f.local(206.,577.),UiAction::None));
        assert!(f.ui.confirm.is_some());
        f.snap.watch.link=LinkState::Connected(Box::new(studio_sample()));
        f.settle();
        assert!(f.ui.confirm.is_none());
        assert!(matches!(f.local(206.,577.),UiAction::None));
        assert!(matches!(f.local(206.,577.),UiAction::Watch(WatchCmd::ApplyStudioLayout{is_video:false,..})));
        assert!(matches!(f.local(98.,578.),UiAction::None));
        assert!(!f.ui.layout_auto.enabled());
        assert!(matches!(f.local(570.,312.),UiAction::None));
        assert_eq!(f.ui.studio.layout.font,3);
        assert_eq!(f.ui.layout_auto.next_due(),None);
    }
    Ok(())
}

#[test]
fn production_alarm_overflow_cannot_partially_replace_a_longer_list() -> Result<(),String>{
    let mut f=Surface::new(1.0, Settings::default())?;
    let six=(1..=6).map(|index| WatchAlarm {index, hour:index, ..Default::default()}).collect::<Vec<_>>();
    assert_eq!(crate::proto::parse_alarms(&crate::proto::build_alarms_tlv(&six[..5])?),six[..5]);
    assert!(crate::proto::build_alarms_tlv(&six).is_err());
    let mut item=six[0].clone();
    item.name="a".repeat(25);
    assert!(crate::proto::build_alarms_tlv(&[item]).is_err());
    f.snap.watch.link=LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
        alarms:six.clone(), ..Default::default()
    }));
    f.ui.page=Page::Health;
    f.settle();
    assert_eq!(f.ui.alarms_local.len(),6);
    assert!(matches!(f.local(889.,222.),UiAction::None));
    f.snap.watch.link.connected_mut().unwrap().alarms.truncate(5);
    f.settle();
    assert!(matches!(f.local(889.,222.),UiAction::Watch(WatchCmd::SaveAlarms(list)) if list==six[..5]));
    Ok(())
}

#[test]
fn live_hr_release_ui_tracks_only_the_current_session() -> Result<(), String> {
    use crate::watch::LiveHrRelease::{Acknowledged, Idle, Stopping, Unverified};
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for (release, outstanding, busy, allow_connect) in [
            (Stopping, true, false, false),
            (Acknowledged, false, false, false),
            (Unverified, true, true, false),
            (Unverified, true, false, true),
            (Idle, false, false, false),
        ] {
            let mut f = Surface::new(scale, Settings::default())?;
            f.snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
                layout_session: 13,
                bg_hr_active: true,
                ..Default::default()
            }));
            f.snap.hr.live = true;
            f.snap.hr.bpm = 73;
            f.snap.hr.history = vec![(72, 72), (73, 72)];
            let untouched = f.ui.settings.clone();
            assert!(matches!(f.local(902., 97.), UiAction::None));
            assert!(!f.ui.settings.watch.live_hr);
            // Old readings can still be in the frame that handled mouse-up.
            // Polling and drawing may never issue Connect, health or Pair by themselves.
            f.settle();
            f.snap.hr = Default::default();
            let w = f.snap.watch.link.connected_mut().ok_or("missing fixture")?;
            w.live_hr_release = release;
            w.bg_hr_active = release == Stopping;
            w.live_hr_needs_reconnect = outstanding;
            if busy {
                w.transfer = TransferState::Running { label: "Fixture".into(), pct: 10 };
            }
            f.settle();
            f.settle();
            let action = f.local(490., 466.);
            if allow_connect {
                assert!(matches!(action, UiAction::Watch(WatchCmd::Connect)));
            } else {
                assert!(matches!(action, UiAction::None));
            }
            assert!(!f.ui.settings.watch.live_hr);
            assert_eq!(f.ui.settings.watch.flags, untouched.watch.flags);
            assert_eq!(f.ui.settings.osc, untouched.osc);
            assert_eq!(f.ui.settings.contact, untouched.contact);
        }
    }
    Ok(())
}

#[test]
fn pulse_call_stop_details_do_not_restart_a_failed_pattern() -> Result<(), String> {
    use crate::call::session_trace::{Observation,ResultKind,Stage};
    for s in [1., 1.25, 1.5, 2.] {
        let mut f=Surface::new(s,Settings::default())?;
        let mut w=studio_sample();
        w.layout_session=91;
        w.call_id=Some(102);
        w.call_status="Stop not verified. Check your watch.";
        w.call_trace.note(Stage::End,Observation{result:ResultKind::OtherStage,ms:30});
        f.snap.watch.link=LinkState::Connected(Box::new(w));
        f.ui.page=Page::Alerts;
        f.settle();
        assert!(matches!(f.local(401.,632.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::CallTest);
        f.settle();
        assert!(matches!(f.local(696.,511.),UiAction::None));
        assert!(!f.ui.call_queued);
        assert!(matches!(f.local(555.,511.),UiAction::StopCall(91)));
        assert!(matches!(f.local(722.,180.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::None);
        f.settle();
        assert!(matches!(f.local(180.,632.),UiAction::StopCall(91)));
    }
    Ok(())
}

#[test]
fn pulse_call_starts_only_after_an_intentional_release() -> Result<(), String> {
    for s in [1., 1.25, 1.5, 2.] {
        let mut f=Surface::new(s,Settings::default())?;
        let mut w=studio_sample();
        w.layout_session=91;
        f.snap.watch.link=LinkState::Connected(Box::new(w));
        f.ui.page=Page::Contacts;
        assert!(matches!(f.local(572.,625.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::CallTest);
        f.settle();
        for (x,field,v) in [(327.,EditField::CallOn,"1"),(505.,EditField::CallGap,"0"),(683.,EditField::CallCount,"5")] {
            assert!(matches!(f.local(x,290.),UiAction::None));
            assert_eq!(f.ui.active_edit,Some(field));
            f.ui.on_key(Key::SelectAll,None);
            f.ui.on_key(Key::Paste,Some(v));
            assert!(matches!(f.ui.on_key(Key::Enter,None),UiAction::None));
            assert_eq!(f.ui.active_edit,None);
        }
        assert_eq!(f.ui.settings.call.encode(),"1,0,5");
        assert_eq!(Settings::parse(&f.ui.settings.serialize()).call,f.ui.settings.call);
        assert!(matches!(f.frame(696.+RAIL,511.,true,false),UiAction::None));
        f.snap.watch.link.connected_mut().unwrap().layout_session=95;
        assert!(matches!(f.frame(696.+RAIL,511.,false,true),UiAction::None));
        assert!(matches!(f.local(696.,511.),UiAction::StartCall(95)));
        assert!(f.ui.call_queued);
        assert!(matches!(f.local(696.,511.),UiAction::None));
        assert!(matches!(f.local(555.,511.),UiAction::StopCall(95)));
        let w=f.snap.watch.link.connected_mut().unwrap();
        w.call_id=Some(102);
        w.transfer=TransferState::Running {label:"fixture".into(),pct:21};
        assert!(matches!(f.local(555.,511.),UiAction::StopCall(95)));
        // Dismiss cancels in-flight work out of band. It is not consent to retry
        // a failed Stop against an otherwise idle watch.
        f.ui.call_queued=false;
        assert!(matches!(f.local(722.,180.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::None);
        assert!(!f.ui.settings.contact.active);
        assert!(f.ui.settings.contact.zones.iter().all(|z| !z.enabled));
    }
    Ok(())
}
#[test]
fn pulse_call_dismiss_and_invalid_edit_never_arm() -> Result<(), String> {
    let mut f=Surface::new(1.25,Settings::default())?;
    f.ui.page=Page::Contacts;
    assert!(matches!(f.local(572.,625.),UiAction::None));
    assert_eq!(f.ui.overlay,Overlay::CallTest);
    assert!(matches!(f.local(696.,511.),UiAction::None));
    f.snap.watch.link=LinkState::Connected(Box::new(studio_sample()));
    for (x,bad) in [(327.,"0"),(505.,"-1"),(683.,"65537"),(327.,"4294967296")] {
        assert!(matches!(f.local(x,290.),UiAction::None));
        f.ui.on_key(Key::SelectAll,None);
        f.ui.on_key(Key::Paste,Some(bad));
        assert!(matches!(f.local(696.,511.),UiAction::None));
        assert!(f.ui.active_edit.is_some());
        assert!(!f.ui.call_queued);
        assert!(matches!(f.local(722.,180.),UiAction::None));
        assert_eq!(f.ui.overlay,Overlay::None);
        assert!(matches!(f.local(572.,625.),UiAction::None));
    }
    f.ui.on_key(Key::Escape,None);
    assert_eq!(f.ui.overlay,Overlay::None);
    assert!(matches!(f.local(572.,625.),UiAction::None));
    f.ui.window_blur();
    assert_eq!(f.ui.overlay,Overlay::None);
    Ok(())
}

#[test]
fn github_links_and_updates_overlay_route_cleanly() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::default())?;
    // Sidebar GitHub pill (screen x = 22..114, y = 663..689)
    assert!(matches!(f.tap(68., 676.), UiAction::OpenGitHub));
    // Sidebar version pill opens Updates sheet
    assert!(matches!(f.tap(168., 676.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::Updates);
    // Check for updates button inside Updates sheet
    assert!(matches!(f.local(510., 266.), UiAction::CheckUpdates));
    // With an available release, Install button triggers InstallUpdate
    f.ui.updater = crate::updater::Snapshot {
        seq: 1,
        status: crate::updater::Status::Available(crate::updater::Offer {
            version: "9.9.9".into(),
            tag: "v9.9.9".into(),
            size: 4_000_000,
            sha256: "a".repeat(64),
        }),
    };
    f.settle();
    assert!(matches!(
        f.local(540., 266.),
        UiAction::InstallUpdate(ref v) if v == "9.9.9"
    ));
    // GitHub repository button inside Updates sheet
    assert!(matches!(f.local(520., 368.), UiAction::OpenGitHub));
    assert_eq!(f.ui.overlay, Overlay::None);
    // Options -> GitHub row (menu y = 72 + 222 = 294..333)
    assert!(matches!(f.local(709., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::Tools);
    assert!(matches!(f.local(650., 313.), UiAction::OpenGitHub));
    assert_eq!(f.ui.overlay, Overlay::None);
    // Options -> Updates row (menu y = 72 + 181 = 253..292)
    assert!(matches!(f.local(709., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::Tools);
    assert!(matches!(f.local(650., 272.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::Updates);
    // Releases page button inside Updates sheet
    assert!(matches!(f.local(750., 368.), UiAction::OpenReleases));
    assert_eq!(f.ui.overlay, Overlay::None);
    Ok(())
}

#[test]
fn inline_custom_theme_editor_and_copy_preset_stay_in_appearance() -> Result<(), String> {
    let mut f = Surface::new(1.25, Settings::parse("theme=4\n"))?;
    assert!(matches!(f.local(810., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    // Click "Copy preset" (x = 242+172..538 = 414..538, y = 72+86+118 = 276..309)
    assert!(matches!(f.local(476., 292.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    assert_eq!(f.ui.settings.theme.index, 6);
    assert_eq!(f.ui.settings.theme.custom, theme::PRESETS[4]);
    // Select Background role tab (i=0: x = 242..311, y = 72+256 = 328..360)
    assert!(matches!(f.local(275., 344.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    // Edit Hex inline without bouncing to a separate ColorPicker overlay
    assert!(matches!(f.local(310., 480.), UiAction::None));
    assert_eq!(f.ui.active_edit, Some(EditField::CustomHex));
    f.ui.on_key(Key::SelectAll, None);
    f.ui.on_key(Key::Paste, Some("#102030"));
    f.ui.on_key(Key::Enter, None);
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    assert_eq!(f.ui.settings.theme.custom[0], 0x10_2030);
    Ok(())
}
