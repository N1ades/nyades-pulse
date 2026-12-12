//! Offline checks for the production entry point. Never run main or start Runtime.
use crate::config::{Settings, WatchFlags};

#[test]
fn explicit_notification_choice_wins_and_unknown_fails_closed() {
    let mirror = |s: &str| Settings::parse(s).watch.flags.has(WatchFlags::WIN_NOTIFS);
    for s in [
        "",
        "watch_flags=0",
        "win_notifs=0\nwatch_flags=2048",
        "watch_flags=2048\nwin_notifs=0",
        "win_notifs=bad",
        "\u{feff}win_notifs=0\nwatch_flags=2048",
        "win_notifs=0\nwin_notifs=1",
        "win_notifs=1\nwin_notifs=bad",
    ] {
        assert!(!mirror(s), "{s}");
    }
    for s in [
        "watch_flags=2048",
        "win_notifs=1\nwatch_flags=0",
        "watch_flags=0\nwin_notifs=1",
    ] {
        assert!(mirror(s), "{s}");
    }
}

#[test]
fn release_entrypoint_has_no_diagnostics_or_live_test() {
    let main = include_str!("main.rs")
        .rsplit_once("fn main() {")
        .unwrap()
        .1;
    assert!(!main.contains("--selftest") && !main.contains("--audit"));
    assert!(main.contains("--background"));
    let canvas = include_str!("canvas.rs");
    assert!(!canvas.contains("realtimetextroundedtest") && !canvas.contains("NEMESYS"));
    assert_eq!(crate::ui::OUTER_W, 1220.);
}
#[test]
fn production_accepts_clear_background_without_mutating_reduce_preferences() {
    for value in [0, 1, 19, 20, 70, 100] {
        let c = Settings::parse(&format!("background_opacity={value}"));
        assert_eq!(c.theme.background_opacity, value);
    }
}
#[test]
fn no_agreement_request_or_unpair_in_shipping_source() {
    let watch = include_str!("watch.rs");
    assert!(
        !watch.contains("user_license_agreement")
            && !watch.contains("watch.log")
            && !watch.contains("run_live_selftest")
    );
    assert!(!include_str!("win.rs").contains(".UnpairAsync("));
}
