//! All actions stop at UiAction. No Runtime or watch.
use super::*;
use crate::watch::acc_api::{Phase, Request, View};
fn setup(scale: f32) -> Result<Surface, String> {
    let mut f = Surface::new(scale, Settings::default())?;
    let mut w = studio_sample();
    #[cfg(feature="arm-calibration")]
    { w.motion_link=51; }
    w.motion.phase = Phase::Ready;
    f.snap.watch.link = LinkState::Connected(Box::new(w));
    f.nav(Page::Motion, 438.);
    Ok(f)
}
fn take_start(f: &mut Surface) -> Request {
    let UiAction::Watch(WatchCmd::StartMotion(r)) = f.local(809., 160.) else {
        panic!("Start must issue one explicit action")
    };
    assert_eq!(r.session, 77);
    assert!(!r.cancelled());
    r
}
#[test]
fn foreground_only_across_dpi_and_session_changes() -> Result<(), String> {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = setup(scale)?;
        let r = take_start(&mut f);
        let view = View {
            phase: Phase::Live,
            serial: r.serial,
            axes: Some([i16::MIN, 17, -997]),
            rate_tenths: Some(980),
            count: 170,
            note: "",
        };
        f.snap.watch.link.connected_mut().unwrap().motion = view;
        f.settle();
        assert!(!r.cancelled());
        assert!(matches!(f.local(809., 160.), UiAction::None));
        assert!(r.cancelled());
        f.settle();
        r.finish();
        f.snap.watch.link.connected_mut().unwrap().motion = View {
            phase: Phase::Stopped,
            serial: r.serial,
            ..View::default()
        };
        f.settle();
        let r = take_start(&mut f);
        f.snap.watch.link.connected_mut().unwrap().layout_session = 78;
        f.settle();
        assert!(r.cancelled());
        f.nav(Page::Pulse, 105.);
        f.nav(Page::Motion, 438.);
        assert!(matches!(
            f.frame(809. + RAIL, 160., true, false),
            UiAction::None
        ));
        f.snap.watch.link.connected_mut().unwrap().layout_session = 79;
        assert!(matches!(
            f.frame(809. + RAIL, 160., false, true),
            UiAction::None
        ));
    }
    Ok(())
}
#[test]
fn leave_blur_escape_and_minimize_cancel_without_reopening() -> Result<(), String> {
    for mode in 0..5 {
        let mut f = setup(1.)?;
        let r = take_start(&mut f);
        match mode {
            0 => f.ui.window_blur(),
            1 => f.nav(Page::History, 213.),
            2 => {
                f.ui.on_key(Key::Escape, None);
            }
            3 => f.ui.cancel_motion(),
            _ => {
                f.snap.watch.link = LinkState::default();
                f.settle();
            }
        }
        assert!(r.cancelled());
        f.settle();
        f.settle();
    }
    Ok(())
}
#[test]
fn disabled_while_busy_without_capability_or_unverified_stop() -> Result<(), String> {
    let mut f = setup(1.)?;
    for phase in [
        Phase::Unavailable,
        Phase::Blocked,
        Phase::Unverified,
        Phase::Tail,
        Phase::Starting,
        Phase::Stopping,
    ] {
        f.snap.watch.link.connected_mut().unwrap().motion.phase = phase;
        assert!(matches!(f.local(809., 160.), UiAction::None));
    }
    let w = f.snap.watch.link.connected_mut().unwrap();
    w.motion.phase = Phase::Ready;
    w.finding = true;
    assert!(matches!(f.local(809., 160.), UiAction::None));
    Ok(())
}

#[cfg(feature="arm-calibration")]
#[path="calibration.rs"]
mod calibration;
#[cfg(feature="arm-calibration")]
#[path="auto_elbow.rs"]
mod auto_elbow;
