use super::*;

#[test]
fn interval_entry_can_open_while_off_without_requesting_a_session() -> Result<(), String> {
    for scale in [1., 1.25, 1.5] {
        let mut f = Surface::new(scale, Settings::parse("watch_live_hr=0\n"))?;
        let original = f.ui.settings.clone();
        f.settle();
        assert!(
            f.ui.focus.hit(603., 96.).is_some(),
            "Interval entry must be reachable"
        );
        assert!(matches!(f.local(603., 96.), UiAction::None));
        f.settle();
        assert!(f.ui.focus.hit(176., 314.).is_some(), "First interval");
        assert!(
            f.ui.focus.hit(814., 499.).is_none(),
            "Cannot start before Connect"
        );
        assert!(matches!(f.local(814., 499.), UiAction::None));
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        f.settle();
        assert!(f.ui.focus.hit(176., 314.).is_none());
        assert_eq!(f.ui.settings, original);
    }
    Ok(())
}

fn connected(scale: f32) -> Result<Surface, String> {
    let mut f = Surface::new(scale, Settings::parse("watch_live_hr=0\n"))?;
    let mut w = studio_sample();
    w.layout_session = 91;
    w.periodic_supported = true;
    f.snap.watch.link = LinkState::Connected(Box::new(w));
    assert!(matches!(f.local(603., 96.), UiAction::None));
    f.settle();
    assert!(f.ui.interval.open);
    Ok(f)
}
fn input(f: &mut Surface, v: &str) {
    assert!(matches!(f.local(226., 392.), UiAction::None));
    assert_eq!(f.ui.active_edit, Some(EditField::IntervalNumber));
    f.ui.on_key(Key::SelectAll, None);
    f.ui.on_key(Key::Paste, Some(v));
    assert!(matches!(f.ui.on_key(Key::Enter, None), UiAction::None));
}
#[test]
fn pulse_interval_typed_seconds_minutes_presets_and_cancel() -> Result<(), String> {
    for (scale, fallback) in [(1., false), (1.25, false), (1.5, false), (1., true)] {
        let mut f = connected(scale)?;
        f.fallback = fallback;
        let old = f.ui.settings.serialize();
        for (i, duration) in crate::watch::PERIODIC_INTERVALS.iter().enumerate() {
            assert!(matches!(
                f.local(176. + 206. * i as f32, 314.),
                UiAction::None
            ));
            assert_eq!(f.ui.interval.value * 60, *duration);
        }
        assert!(matches!(f.local(518., 391.), UiAction::None));
        assert_eq!(f.ui.interval.value, 60);
        input(&mut f, "1");
        assert!(f.ui.active_edit.is_none());
        assert_eq!(f.ui.interval.value, 1);
        assert!(matches!(f.local(700., 391.), UiAction::None));
        assert_eq!(f.ui.interval.parse("1"), Some(60));
        assert!(matches!(f.local(520., 391.), UiAction::None));
        assert_eq!(f.ui.interval.parse("1"), Some(1));
        assert!(matches!(
            f.local(812., 499.),
            UiAction::Watch(WatchCmd::StartPeriodic {
                session: 91,
                interval_secs: 1
            })
        ));
        // A second click is not another Start or an accidental Stop.
        assert!(matches!(f.local(812., 499.), UiAction::None));
        assert!(matches!(
            f.local(604., 95.),
            UiAction::Watch(WatchCmd::StopPeriodic { session: 91 })
        ));
        assert!(matches!(f.local(176., 314.), UiAction::None));
        input(&mut f, "7");
        assert!(matches!(
            f.local(812., 499.),
            UiAction::Watch(WatchCmd::StartPeriodic {
                session: 91,
                interval_secs: 420
            })
        ));
        assert!(matches!(
            f.local(604., 95.),
            UiAction::Watch(WatchCmd::StopPeriodic { session: 91 })
        ));
        assert_eq!(old, f.ui.settings.serialize());
    }
    Ok(())
}
#[test]
fn pulse_interval_no_automatic_start_or_cross_session_press() -> Result<(), String> {
    let mut f = connected(1.)?;
    assert!(matches!(
        f.frame(814. + RAIL, 499., true, false),
        UiAction::None
    ));
    f.snap.watch.link.connected_mut().unwrap().layout_session = 95;
    assert!(matches!(
        f.frame(814. + RAIL, 499., false, true),
        UiAction::None
    ));
    f.settle();
    assert!(matches!(
        f.local(814., 499.),
        UiAction::Watch(WatchCmd::StartPeriodic {
            session: 95,
            interval_secs: 300
        })
    ));
    f.settle();
    f.snap.watch.link = LinkState::default();
    f.settle();
    let mut w = studio_sample();
    w.layout_session = 97;
    w.periodic_supported = true;
    f.snap.watch.link = LinkState::Connected(Box::new(w));
    f.settle();
    assert!(f.ui.focus.hit(814., 499.).is_some());
    f.ui.go(Page::Output);
    f.settle();
    f.ui.go(Page::Pulse);
    f.settle();
    assert!(!f.ui.interval.open);
    assert!(!f.ui.settings.watch.live_hr);
    Ok(())
}
#[test]
fn pulse_interval_invalid_values_and_ambiguous_prior_session_are_not_start() -> Result<(), String> {
    for v in [
        "0",
        "-1",
        "1.5",
        "bad",
        "18446744073709551616",
        "18446744073709551615",
        "9223372036854775807",
    ] {
        let mut f = connected(1.)?;
        input(&mut f, v);
        assert!(f.ui.active_edit.is_some(), "{v}");
        assert!(matches!(f.local(814., 499.), UiAction::None), "{v}");
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        assert_eq!(f.ui.interval.value, 5);
    }
    for i in 0..8 {
        let mut f = connected(1.)?;
        let w = f.snap.watch.link.connected_mut().unwrap();
        match i {
            0 => w.periodic_supported = false,
            1 => w.live_hr_release = crate::watch::LiveHrRelease::Unverified,
            2 => w.bg_hr_active = true,
            3 => w.finding = true,
            4 => {
                w.transfer = TransferState::Running {
                    label: "fixture".into(),
                    pct: 35,
                }
            }
            5 => w.periodic_hr = crate::watch::PeriodicHr::Paused,
            6 => w.call_id = Some(7),
            _ => f.ui.settings.watch.live_hr = true,
        }
        f.settle();
        assert!(f.ui.focus.hit(814., 499.).is_none(), "gate {i}");
        assert!(matches!(f.local(814., 499.), UiAction::None));
    }
    Ok(())
}
#[test]
fn pulse_interval_always_exposes_stop_including_busy_and_waiting() -> Result<(), String> {
    use crate::watch::PeriodicHr::*;
    for phase in [Starting, Waiting, Stopping, Sleeping] {
        let mut f = connected(1.)?;
        let w = f.snap.watch.link.connected_mut().unwrap();
        w.periodic_hr = phase;
        w.periodic_secs = 2;
        w.transfer = TransferState::Running {
            label: "fixture".into(),
            pct: 12,
        };
        f.settle();
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        assert!(!f.ui.interval.open);
        assert!(matches!(
            f.local(603., 95.),
            UiAction::Watch(WatchCmd::StopPeriodic { session: 91 })
        ));
        assert!(!f.ui.settings.watch.live_hr);
    }
    Ok(())
}

#[test]
fn wrist_ui_interval_stays_stoppable_with_no_new_start_or_history_effects() -> Result<(), String> {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = connected(scale)?;
        let settings = f.ui.settings.clone();
        let w = f.snap.watch.link.connected_mut().unwrap();
        w.off_wrist = true;
        w.live_wrist_paused = true;
        f.settle();
        assert!(f.ui.focus.hit(814., 499.).is_none());
        assert!(matches!(f.local(814., 499.), UiAction::None));
        f.snap.watch.link.connected_mut().unwrap().periodic_hr = crate::watch::PeriodicHr::Sleeping;
        f.settle();
        assert_eq!(
            f.ui.interval.status(&f.snap).unwrap().0,
            "Interval paused off wrist"
        );
        assert!(matches!(f.ui.on_key(Key::Escape, None), UiAction::None));
        f.ui.go(Page::History);
        f.settle();
        f.ui.go(Page::Pulse);
        f.settle();
        assert!(matches!(
            f.local(603., 95.),
            UiAction::Watch(WatchCmd::StopPeriodic { session: 91 })
        ));
        assert_eq!(f.ui.settings, settings);
    }
    Ok(())
}

#[test]
fn wrist_ui_live_old_reading_is_not_a_resume_and_stale_click_cannot_cross_removal()
-> Result<(), String> {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = Surface::new(scale, Settings::default())?;
        let settings = f.ui.settings.clone();
        let mut w = studio_sample();
        w.layout_session = 91;
        w.wrist_epoch = 1;
        w.off_wrist = true;
        w.live_wrist_paused = true;
        w.live_hr_release = crate::watch::LiveHrRelease::Acknowledged;
        f.snap.hr.live = true;
        f.snap.hr.bpm = 80;
        f.snap.watch.link = LinkState::Connected(Box::new(w));
        f.settle();
        assert!(matches!(f.local(485., 466.), UiAction::None));
        assert!(f.ui.focus.hit(485., 466.).is_none());
        f.snap.watch.link.connected_mut().unwrap().off_wrist = false;
        f.settle();
        assert!(f.ui.focus.hit(485., 466.).is_some());
        assert!(matches!(
            f.frame(485. + RAIL, 466., true, false),
            UiAction::None
        ));
        f.snap.watch.link.connected_mut().unwrap().wrist_epoch = 2;
        assert!(matches!(
            f.frame(485. + RAIL, 466., false, true),
            UiAction::None
        ));
        assert!(matches!(
            f.local(485., 466.),
            UiAction::Watch(WatchCmd::ResumeLive {
                session: 91,
                interruption: 2
            })
        ));
        f.settle();
        assert_eq!(f.ui.settings, settings);
        let w = f.snap.watch.link.connected_mut().unwrap();
        w.live_hr_release = crate::watch::LiveHrRelease::Unverified;
        w.live_hr_needs_reconnect = true;
        f.settle();
        assert!(matches!(
            f.local(485., 466.),
            UiAction::Watch(WatchCmd::Connect)
        ));
        assert_eq!(f.ui.settings, settings);
    }
    Ok(())
}
