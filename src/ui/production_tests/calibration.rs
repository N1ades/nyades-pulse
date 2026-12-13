//! Stop at UiAction. No Runtime or hardware.
use super::*;
use crate::watch::arm_api::fixture::{self, Feed};
fn enter(s: f32) -> Result<Surface, String> {
    let mut f = setup(s)?;
    assert!(matches!(f.local(808., 624.), UiAction::None));
    f.settle();
    assert_eq!(f.ui.arm_status(), "Ready to calibrate");
    Ok(f)
}
fn launch(f: &mut Surface) -> Feed {
    assert!(matches!(f.local(800., 550.), UiAction::CalibrateArm(77)));
    assert!(f.ui.arm_ready_for(77));
    let (api, feed) = fixture::start(77);
    f.ui.attach_arm(77, Ok(api));
    assert!(!f.ui.arm_ready_for(77));
    f.settle();
    assert!(!feed.cancelled());
    feed
}
#[test]
fn arm_calibration_requires_own_action_and_idle_session_across_dpi() -> Result<(), String> {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = enter(scale)?;
        let feed = launch(&mut f);
        assert!(matches!(f.local(800., 550.), UiAction::None));
        assert!(feed.cancelled());
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Calibration cancelled");
        assert!(matches!(f.local(110., 623.), UiAction::None));
        f.settle();
        assert_eq!(f.ui.arm_status(), "Viewer");
        let s = take_start(&mut f);
        assert!(matches!(f.local(808., 624.), UiAction::None));
        assert_eq!(f.ui.arm_status(), "Viewer");
        s.cancel();
    }
    let mut f = enter(1.)?;
    f.frame(800. + RAIL, 550., true, false);
    f.snap.watch.link.connected_mut().unwrap().layout_session = 78;
    assert!(matches!(
        f.frame(800. + RAIL, 550., false, true),
        UiAction::None
    ));
    f.snap.watch.link.connected_mut().unwrap().finding = true;
    assert!(matches!(f.local(800., 550.), UiAction::None));
    f.snap.watch.link = LinkState::default();
    assert!(matches!(f.local(800., 550.), UiAction::None));
    Ok(())
}
#[test]
fn arm_calibration_leave_or_focus_loss_requests_stop_without_auto_resume() -> Result<(), String> {
    for action in 0..6 {
        let mut f = enter(1.)?;
        let feed = launch(&mut f);
        match action {
            0 => f.ui.window_blur(),
            1 => f.nav(Page::History, 213.),
            2 => {
                f.ui.on_key(Key::Escape, None);
            }
            3 => f.ui.cancel_motion(),
            4 => {
                f.snap.watch.link.connected_mut().unwrap().layout_session = 78;
                f.settle();
            }
            _ => {
                f.local(100., 623.);
            }
        }
        assert!(feed.cancelled(), "exit {action}");
        feed.finish(false);
        f.settle();
        f.settle();
        assert!(!f.ui.arm_ready_for(77));
    }
    Ok(())
}
#[test]
fn arm_calibration_only_shows_success_after_two_stops_and_independent_fit() -> Result<(), String> {
    for ok in [true, false] {
        let mut f = enter(1.)?;
        let feed = launch(&mut f);
        let t = Instant::now();
        for i in 0..=246 {
            let b = crate::arm::demo(t, i, 0);
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
            if i < 246 {
                assert!(!feed.cancelled());
            }
        }
        assert!(feed.cancelled());
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        feed.finish(ok);
        f.settle();
        assert_eq!(
            f.ui.arm_status(),
            if ok {
                "Three turns checked"
            } else {
                "Stop not verified"
            }
        );
        f.settle();
    }
    Ok(())
}

#[test]
fn arm_calibration_never_restarts_on_a_stale_ready_snapshot_after_unverified_stop()
-> Result<(), String> {
    let mut f = enter(1.)?;
    let feed = launch(&mut f);
    feed.finish(false);
    f.settle();
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert!(matches!(f.local(800., 550.), UiAction::None));
    f.snap.watch.link.connected_mut().unwrap().layout_session = 99;
    f.settle();
    assert!(!f.ui.arm_ready_for(99));
    assert!(matches!(f.local(800., 550.), UiAction::CalibrateArm(99)));
    Ok(())
}

#[test]
fn arm_cadence_closing_does_not_override_worker_fault_or_user_abort() {
    for loss in [true, false] {
        let mut f = enter(1.).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now();
        for i in 0..=246 {
            let b = crate::arm::demo(t, i, 0);
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
        }
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        if loss {
            feed.fault();
        } else {
            f.ui.window_blur();
            feed.finish(true);
        }
        f.settle();
        assert_eq!(
            f.ui.arm_status(),
            if loss {
                "Calibration incomplete"
            } else {
                "Calibration cancelled"
            }
        );
    }
}
