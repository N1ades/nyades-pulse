//! Offline production UI contract. These tests stop at UiAction; there is no
//! Runtime, native window, Bluetooth, OSC, clipboard, registry or personal file.
#![cfg(all(test, feature = "rust-glass-ui", not(feature = "study")))]
use super::*;
use std::sync::atomic::Ordering;

struct Surface {
    cv: Canvas,
    ui: UiState,
    snap: AppSnapshot,
    scale: f32,
    fallback: bool,
}

// Disable loading the owner's Studio presets during construction. No real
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
            vrchat_running: false,
            legacy_error: false,
            feedback: Default::default(),
            pkt_per_sec: 0.,
            channels: Vec::new(),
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
            now: Instant::now(),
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
fn production_ten_routes_in_the_full_shell_and_solid_fallback() -> Result<(), String> {
    let pages = [
        (Page::Pulse, 105.),
        (Page::Contacts, 141.),
        (Page::Rules, 177.),
        (Page::Output, 213.),
        (Page::Device, 294.),
        (Page::Alerts, 330.),
        (Page::Health, 366.),
        (Page::Media, 402.),
        (Page::Studio, 483.),
        (Page::Faces, 519.),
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
    assert!(matches!(f.local(738., 424.), UiAction::ToggleStartup));
    assert!(!f.ui.startup); // this test never dispatches anything to Windows
    if f.ui.overlay != Overlay::None {
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
    }
    assert!(matches!(f.local(810., 35.), UiAction::None));
    assert_eq!(f.ui.overlay, Overlay::ThemeMenu);
    for (x, v) in [(528., 0), (838., 100), (683., 50)] {
        assert!(matches!(f.local(x, 461.), UiAction::None));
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
        assert!(matches!(f.local(821., 368.), UiAction::None));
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
fn production_touch_simulation_and_watch_action_never_cross() -> Result<(), String> {
    let mut f = Surface::new(1.5, Settings::default())?;
    f.nav(Page::Contacts, 141.);
    assert!(matches!(f.local(650., 394.), UiAction::None));
    assert!(f.ui.touch_demo.is_some());
    assert!(!f.ui.settings.contact.active);
    assert!(matches!(
        f.frame(RAIL + 650., 533., true, false),
        UiAction::None
    ));
    f.snap.watch.link = LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
        info: crate::proto::ProductInfo {
            model: "RIV-B10".into(),
            ..Default::default()
        },
        ..Default::default()
    }));
    assert!(matches!(
        f.frame(RAIL + 650., 533., false, true),
        UiAction::None
    ));
    assert!(matches!(f.local(650., 394.), UiAction::None));
    assert!(matches!(f.local(650., 533.), UiAction::TestTouch(0)));
    f.snap.feedback.cooldown_ms = 2500;
    assert!(matches!(f.local(650., 533.), UiAction::None));
    Ok(())
}

#[test]
fn production_osc_preview_is_not_apply_and_apply_is_not_live() -> Result<(), String> {
    let mut cfg = Settings::default();
    cfg.contact.zones[0].enabled = true;
    let mut f = Surface::new(1.25, cfg)?;
    f.nav(Page::Rules, 177.);
    assert!(matches!(f.local(917., 106.), UiAction::None));
    assert!(matches!(f.local(849., 502.), UiAction::None));
    assert!(matches!(&f.ui.notice, Notice::Info(s) if s.contains("true") && s.contains("false")));
    assert!(f.ui.settings.rules.rows.is_empty() && !f.ui.settings.rules.live);
    assert!(matches!(f.local(881., 616.), UiAction::Save));
    assert_eq!(f.ui.settings.rules.rows.len(), 1);
    assert!(f.ui.settings.rules.rows[0].enabled && !f.ui.settings.rules.live);
    assert!(matches!(f.local(535., 35.), UiAction::None));
    assert_eq!(f.ui.page, Page::Output);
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
