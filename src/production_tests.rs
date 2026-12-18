//! Offline checks for the production entry point. Never run main or start Runtime.
#[test]
fn manual_connect_disables_all_startup_ticks_not_explicit_connect() {
    use crate::Launch;
    let mode = Launch::parse(["--manual-connect"]).unwrap();
    assert!(!mode.background && !mode.auto);
    for args in [
        ["--background", "--manual-connect"],
        ["--manual-connect", "--background"],
    ] {
        let both = Launch::parse(args).unwrap();
        assert!(both.background && !both.auto);
    }
    for args in [vec![], vec!["--background"]] {
        assert!(Launch::parse(args).unwrap().auto);
    }
    let health = Launch::parse(["--pulse-update-health", r"C:\stage"]).unwrap();
    assert_eq!(
        health.health_stage.as_deref(),
        Some(std::path::Path::new(r"C:\stage"))
    );
    assert!(Launch::parse(["--pulse-update-health"]).is_err());
    assert!(Launch::parse(["--pulse-update-health", ""]).is_err());
    assert!(Launch::parse(["--pulse-update-health", "a", "--pulse-update-health", "b"]).is_err());
    assert!(Launch::parse(["--bad-flag"]).is_err());
    let now = std::time::Instant::now();
    for seconds in [0, 1, 8, 90, 3600, 86400] {
        assert!(!crate::watch::reconnect_due(
            mode.auto,
            now + std::time::Duration::from_secs(seconds),
            now
        ));
    }
    assert!(crate::watch::reconnect_due(true, now, now));
    assert!(!crate::watch::reconnect_due(false, now, now));
}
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
    assert!(main.contains("Launch::current()"));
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
fn no_agreement_request_or_silent_classic_unpair_in_shipping_source() {
    let watch = include_str!("watch.rs");
    assert!(
        !watch.contains("user_license_agreement")
            && !watch.contains("watch.log")
            && !watch.contains("run_live_selftest")
    );
    // Regular Connect / ensure_os_paired must never silently unpair Classic
    // or touch BLE. Inside repair_os_pairing, stale BLE cleanup is allowed
    // ONLY strictly BEFORE pair_classic_windows — never after pairing, which
    // triggers Windows 11 BTHUSB Event 10 and wipes the shared CTKD link key.
    let win = include_str!("win.rs");
    let ensure_body = win
        .split_once("pub fn ensure_os_paired(")
        .and_then(|(_, rest)| rest.split_once("pub fn repair_os_pairing("))
        .map(|(body, _)| body)
        .unwrap_or("");
    assert!(!ensure_body.is_empty());
    assert!(!ensure_body.contains(".UnpairAsync("));
    assert!(!ensure_body.contains("BluetoothLEDevice"));

    let repair_body = win
        .split_once("pub fn repair_os_pairing(")
        .and_then(|(_, rest)| rest.split_once("// Native File Picker"))
        .map(|(body, _)| body)
        .unwrap_or("");
    let pair_pos = repair_body.find("pair_classic_windows(").unwrap_or(0);
    assert!(pair_pos > 0);
    let after_pair = &repair_body[pair_pos..];
    assert!(!after_pair.contains("BluetoothLEDevice"));
    assert!(!after_pair.contains(".UnpairAsync("));
}
