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
    f.snap.watch.link.connected_mut().unwrap().motion_link = 52;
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

fn receiving(f: &mut Surface) -> Request {
    let r = take_start(f);
    let watch = f.snap.watch.link.connected_mut().unwrap();
    watch.bg_hr_active = true;
    watch.motion = View {
        phase: Phase::Live,
        serial: r.serial,
        axes: Some([10, 20, 1004]),
        rate_tenths: Some(993),
        count: 400,
        note: "",
    };
    f.settle();
    r
}
#[test]
fn arm_handoff_993_stops_a_single_owned_viewer_then_waits_for_matching_tail() -> Result<(), String>
{
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = setup(scale)?;
        let r = receiving(&mut f);
        assert!(matches!(f.local(808., 624.), UiAction::None));
        assert!(
            r.cancelled(),
            "click on Wrist calibration at 99.3 sps must close our viewer"
        );
        r.finish();
        f.settle(); // stale published Live after worker lease completion
        assert_eq!(f.ui.arm_status(), "Viewer");
        for phase in [Phase::Stopping, Phase::Tail] {
            f.snap.watch.link.connected_mut().unwrap().motion.phase = phase;
            assert!(matches!(f.local(808., 624.), UiAction::None));
            assert_eq!(f.ui.arm_status(), "Viewer");
        }
        f.snap.watch.link.connected_mut().unwrap().motion.phase = Phase::Stopped;
        f.settle();
        f.settle();
        assert_eq!(f.ui.arm_status(), "Ready to calibrate");
        assert!(!f.ui.arm_ready_for(77));
        let feed = launch(&mut f);
        f.ui.window_blur();
        assert!(feed.cancelled());
    }
    Ok(())
}

#[test]
fn arm_handoff_cancel_stale_or_failed_stop_never_opens_or_enables_a_second_stream()
-> Result<(), String> {
    for mode in 0..10 {
        let mut f = setup(1.)?;
        let r = receiving(&mut f);
        f.local(808., 624.);
        assert!(r.cancelled());
        let mut final_phase = Phase::Stopped;
        match mode {
            0 => f.ui.window_blur(),
            1 => {
                f.ui.on_key(Key::Escape, None);
            }
            2 => {
                f.nav(Page::Pulse, 105.);
                f.nav(Page::Motion, 438.);
            }
            3 => f.snap.watch.link.connected_mut().unwrap().layout_session += 1,
            4 => f.snap.watch.link.connected_mut().unwrap().motion.serial += 1,
            5 => final_phase = Phase::Blocked,
            6 => final_phase = Phase::Unverified,
            7 => final_phase = Phase::Ready,
            8 => {
                f.snap.watch.link = LinkState::default();
                f.settle();
                assert_eq!(f.ui.arm_status(), "Viewer");
                continue;
            }
            _ => f.ui.cancel_motion(),
        }
        r.finish();
        f.snap.watch.link.connected_mut().unwrap().motion.phase = final_phase;
        f.settle();
        assert_eq!(f.ui.arm_status(), "Viewer", "case {mode}");
        assert!(!f.ui.arm_ready_for(77));
        if matches!(final_phase, Phase::Unverified | Phase::Blocked) {
            f.local(808., 624.);
            assert!(matches!(f.local(800., 550.), UiAction::None));
        }
    }
    Ok(())
}

#[test]
fn arm_handoff_never_claims_an_unowned_stream_and_requires_the_same_click() -> Result<(), String> {
    let mut f = setup(1.)?;
    let r = receiving(&mut f);
    f.frame(808. + RAIL, 624., true, false);
    f.snap.watch.link.connected_mut().unwrap().motion.serial += 1;
    f.frame(808. + RAIL, 624., false, true);
    f.local(808., 624.);
    assert!(!r.cancelled());
    assert_eq!(f.ui.arm_status(), "Viewer");
    f.snap.watch.link.connected_mut().unwrap().motion.serial = r.serial;
    f.frame(805. + RAIL, 624., true, false);
    f.frame(688. + RAIL, 624., false, true);
    assert!(!r.cancelled());
    Ok(())
}

fn complete_reader(f: &mut Surface, ok: bool) {
    let feed = launch(f);
    let t = Instant::now();
    for i in 0..=246 {
        let v = crate::arm::demo(t, i, 0);
        let at = v[0].received;
        feed.push(v);
        f.ui.motion.wizard.tick(at, Some(77));
    }
    assert!(feed.cancelled());
    f.settle();
    assert!(f.ui.focus.hit(816., 626.).is_none());
    feed.finish(ok);
    f.settle();
}
#[test]
fn arm_export_button_requires_verified_completion_same_session_and_complete_optional_mount()
-> Result<(), String> {
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut f = enter(dpi)?;
        assert!(f.ui.focus.hit(816., 626.).is_none());
        complete_reader(&mut f, true);
        assert_eq!(f.ui.arm_status(), "Three turns checked");
        assert!(
            f.ui.focus.hit(816., 626.).is_some(),
            "explicit Save after two ACKs"
        );
        f.local(674., 339.);
        f.settle();
        assert!(
            f.ui.focus.hit(816., 626.).is_none(),
            "wrist with no edge cannot be saved"
        );
        f.local(629., 412.);
        f.settle();
        assert!(f.ui.focus.hit(816., 626.).is_some());
        f.frame(816. + RAIL, 626., true, false);
        f.snap.watch.link.connected_mut().unwrap().layout_session += 1;
        f.frame(816. + RAIL, 626., false, true);
        f.settle();
        assert!(
            f.ui.focus.hit(816., 626.).is_none(),
            "discard the previous watch"
        );
    }
    let mut f = enter(1.)?;
    complete_reader(&mut f, false);
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert!(f.ui.focus.hit(816., 626.).is_none());
    Ok(())
}

#[test]
fn arm_export_failed_write_is_visible_and_does_not_start_or_overwrite() {
    let mut f = enter(1.).unwrap();
    complete_reader(&mut f, true);
    assert!(matches!(f.local(816., 626.), UiAction::None));
    f.settle();
    assert_eq!(
        f.ui.arm_export_state(),
        Some("Calibration export is unavailable in this run.")
    );
    assert_eq!(f.ui.arm_status(), "Three turns checked");
    assert!(!f.ui.arm_ready_for(77));
    f.nav(Page::History, 213.);
    f.nav(Page::Motion, 438.);
    assert_eq!(f.ui.arm_status(), "Three turns checked");
}

#[test]
fn arm_stop_report_is_not_the_previous_sessions_status_after_reconnect() {
    let mut f = enter(1.).unwrap();
    let feed = launch(&mut f);
    f.ui.window_blur();
    assert!(feed.cancelled());
    feed.finish(false);
    f.settle();
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert!(f.ui.focus.hit(810., 550.).is_none());
    // A disconnected snapshot is not a new authenticated session.
    let old = f.snap.watch.link.clone();
    f.snap.watch.link = LinkState::default();
    f.settle();
    f.snap.watch.link = old;
    f.settle();
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert!(matches!(f.local(810., 550.), UiAction::None));
    use crate::watch::contact_gate::ContactDevice;
    for (id, link, verdict) in [
        (0, 52, ContactDevice::CurrentD3),
        (78, 52, ContactDevice::Unconfirmed),
        (78, 52, ContactDevice::Conflict),
        (77, 51, ContactDevice::CurrentD3),
        (78, 0, ContactDevice::CurrentD3),
        (78, 50, ContactDevice::CurrentD3),
        (78, 51, ContactDevice::CurrentD3),
    ] {
        let w = f.snap.watch.link.connected_mut().unwrap();
        w.layout_session = id;
        w.motion_link = link;
        w.contact_device = verdict;
        f.settle();
        assert_eq!(f.ui.arm_status(), "Stop not verified");
        assert!(matches!(f.local(810., 550.), UiAction::None));
    }
    f.snap.watch.link.connected_mut().unwrap().contact_device = ContactDevice::CurrentD3;
    f.snap.watch.link.connected_mut().unwrap().layout_session = 78;
    f.snap.watch.link.connected_mut().unwrap().motion_link = 52;
    f.settle();
    assert_eq!(f.ui.arm_status(), "Ready to calibrate");
    assert!(!f.ui.arm_ready_for(78));
}

#[test]
fn arm_stop_report_displays_why_the_worker_did_not_verify_a_release() {
    for dpi in [1., 1.25, 1.5, 2.] {
        for tail in [true, false] {
            let mut f = enter(dpi).unwrap();
            let feed = launch(&mut f);
            if tail {
                f.ui.window_blur();
            } else {
                f.local(810., 550.);
            }
            assert!(feed.cancelled());
            feed.missed_stop(tail);
            f.settle();
            assert_eq!(f.ui.arm_status(), "Stop not verified");
            assert_eq!(
                f.ui.arm_stop_source(),
                Some(if tail {
                    "The window changed or lost focus."
                } else {
                    "You selected Stop."
                })
            );
            assert_eq!(
                f.ui.arm_stop_cause(),
                Some(if tail {
                    "Data arrived after Stop acknowledgement."
                } else {
                    "Gyroscope Stop timed out after 3200 ms."
                })
            );
            assert!(f.ui.focus.hit(810., 550.).is_none());
            assert!(f.ui.focus.hit(816., 626.).is_none());
            assert!(matches!(f.local(810., 550.), UiAction::None));
            assert!(!f.ui.arm_ready_for(77));
        }
    }
}

// Test-only adapter for the fake encrypted worker. It uses the actual
// Canvas click and UI hand-off; it cannot start a real runtime or radio.
impl UiState {
    pub(crate) fn arm_fixture_ui(reader: crate::watch::arm_api::ArmRequest) -> Self {
        let mut f = enter(1.).unwrap();
        let session = reader.view(Instant::now()).session;
        f.snap.watch.link.connected_mut().unwrap().layout_session = session;
        assert!(matches!(f.local(810.,550.),UiAction::CalibrateArm(id) if id==session));
        f.ui.attach_arm(session, Ok(reader));
        f.ui
    }
}

#[test]
fn arm_stop_boundary_keep_final_diagnosis_if_the_link_also_dropped() {
    let mut f = enter(1.).unwrap();
    let feed = launch(&mut f);
    f.ui.window_blur();
    feed.missed_stop(true);
    f.snap.watch.link = LinkState::default();
    f.settle();
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert_eq!(
        f.ui.arm_stop_cause(),
        Some("Data arrived after Stop acknowledgement.")
    );
    assert!(matches!(f.local(810., 550.), UiAction::None));
    assert!(!f.ui.arm_ready_for(77));
}

#[test]
fn arm_stop_boundary_refresh_is_not_a_reconnect() {
    let mut f = enter(1.).unwrap();
    let feed = launch(&mut f);
    f.ui.window_blur();
    feed.missed_stop(true);
    f.settle();
    let w = f.snap.watch.link.connected_mut().unwrap();
    // RefreshAll advances the gallery session without reopening the transport.
    w.layout_session += 1;
    w.motion.phase = Phase::Ready;
    f.settle();
    assert_eq!(f.ui.arm_status(), "Stop not verified");
    assert!(matches!(f.local(810., 550.), UiAction::None));
    assert!(!f.ui.arm_ready_for(78));
}

#[test]
fn arm_event_guide_real_surface_holds_ready_instead_of_counting_down() {
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut f = enter(dpi).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now() - std::time::Duration::from_millis(1400);
        for i in 0..15 {
            let b = crate::arm::demo(t, i, 0);
            let at = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(at, Some(77));
        }
        assert_eq!(f.ui.arm_status(), "Ready to turn");
        f.local(811., 625.);
        assert_eq!(f.ui.arm_status(), "Set the starting position");
        assert!(!feed.cancelled());
        f.ui.window_blur();
        assert!(feed.cancelled());
    }
}

#[test]
fn arm_event_guide_watchdog_asks_for_stop_even_when_stationary_or_awaiting_retry() {
    for mode in 0..3 {
        let mut f = enter(1.).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now();
        for i in 0..=600 {
            let b = crate::arm::demo_tilt(
                t,
                i,
                0,
                if mode == 0 { -1 } else { i as i64 - 10 },
                10,
                128.,
            );
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
            if i < 600 {
                assert!(!feed.cancelled());
            }
        }
        assert!(feed.cancelled());
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        assert!(f.ui.arm_stop_source().unwrap().contains("60 s"));
        feed.finish(mode != 2);
        f.settle();
        assert_eq!(
            f.ui.arm_status(),
            if mode == 2 {
                "Stop not verified"
            } else {
                "Calibration incomplete"
            }
        );
        assert!(f.ui.focus.hit(810., 623.).is_none());
    }
}
#[test]
fn natural_guide_auto_recovers_a_bad_step_on_all_dpi_and_never_restarts_the_radio() {
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut f = enter(dpi).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now() - std::time::Duration::from_millis(5900);
        for i in 0..60 {
            let step = i / 30;
            let b = crate::arm::demo_tilt(
                t,
                i,
                step,
                (i % 30) as i64 - 10,
                10,
                if step == 0 { 93.04 } else { 26. },
            );
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
        }
        assert_eq!(f.ui.arm_status(), "Paused partway");
        assert!(!feed.cancelled());
        for i in 60..120 {
            let b = crate::arm::demo_tilt(
                t,
                i,
                i / 30 - 1,
                (i % 30) as i64 - 10,
                10,
                if i < 90 { 72. } else { 98. },
            );
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
            if feed.cancelled() {
                assert_eq!(i, 115);
                break;
            }
        }
        assert!(feed.cancelled());
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        f.settle();
        assert!(f.ui.focus.hit(815., 625.).is_none());
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Three turns checked");
        assert!(f.ui.focus.hit(815., 625.).is_some());
    }
}

#[test]
fn natural_sensor_only_ui_accepts_an_independent_signed_third_but_cannot_claim_mount() {
    for dpi in [1., 1.5, 2.] {
        let mut f = enter(dpi).unwrap();
        let feed = launch(&mut f);
        let start = Instant::now();
        for i in 0..90 {
            let step = i / 30;
            let mut rows = crate::arm::demo_tilt(
                start,
                i,
                step,
                (i % 30) as i64 - 10,
                10,
                [93.04, 69., 81.][step as usize],
            );
            if step == 2 {
                // Same sensor axis, orientation of the labelled start
                // edge is not independently known to within six degrees.
                let (s, c) = 9_f64.to_radians().sin_cos();
                for p in &mut rows {
                    let [x, _, z] = p.acc.map(f64::from);
                    p.acc[0] = (c * x - s * z).round() as i16;
                    p.acc[2] = (s * x + c * z).round() as i16;
                }
            }
            let at = rows[0].received;
            feed.push(rows);
            f.ui.motion.wizard.tick(at, Some(77));
            if feed.cancelled() {
                break;
            }
        }
        assert!(feed.cancelled(), "{}", f.ui.arm_status());
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        f.settle();
        assert!(f.ui.focus.hit(810., 622.).is_none());
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Sensor fit only");
        assert!(f.ui.focus.hit(671., 336.).is_none());
        assert!(f.ui.focus.hit(690., 408.).is_none());
        assert!(f.ui.focus.hit(810., 624.).is_some());
        // Saving is disabled at the file API inside this fixture.
        f.local(810., 624.);
        assert!(f.ui.arm_export_state().is_some());
        assert!(!f.ui.arm_ready_for(77));
    }
}

// Real viewer hit targets and cancellation. The injected batches are
// independent inputs, not assignments to Wizard / Progress / headline.
#[test]
fn feedback_live_tilt_comes_from_the_current_batch_and_never_acts_as_a_score() {
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut f = enter(dpi).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now();
        for i in 0..56 {
            let v = crate::arm::demo_plateau(t, i, 1);
            let now = v[0].received;
            feed.push(v);
            f.ui.motion.wizard.tick(now, Some(77));
            let (code, angle, _, arrow) = f.ui.arm_feedback(now);
            match i {
                2 => {
                    assert_eq!(code, "P1");
                    assert_eq!(angle, None);
                }
                8 => {
                    assert_eq!(code, "M1");
                    assert_eq!(angle, Some(0.));
                    assert!(arrow);
                }
                15 => {
                    assert_eq!(code, "M2");
                    assert!((angle.unwrap() - 25.).abs() < 0.3);
                    assert!(arrow);
                }
                27 => {
                    assert_eq!(code, "M3");
                    assert!(angle.unwrap() > 76.);
                    assert!(!arrow);
                }
                36 => {
                    assert_eq!(code, "H7");
                    assert!(!arrow);
                    assert!(angle.is_some());
                }
                53 => {
                    assert_eq!(code, "R7");
                    assert!(!arrow);
                    assert_eq!(angle, None);
                }
                _ => (),
            }
            assert_eq!(
                f.ui.arm_feedback(now + std::time::Duration::from_millis(201))
                    .1,
                None
            );
            assert!(!feed.cancelled());
        }
        for i in 56..155 {
            let (step, offset) = match i {
                56..=85 => (0, 56),
                86..=115 => (1, 86),
                _ => (2, 116),
            };
            let b = crate::arm::demo_tilt(t, i, step, (i - offset) as i64 - 10, 10, 75.);
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
            if [63, 93, 123].contains(&i) {
                let (code, _, act, arrow) = f.ui.arm_feedback(now);
                assert!(arrow);
                assert_eq!(code, "M1");
                assert_eq!(
                    act,
                    [
                        "Lift the top edge",
                        "Lift the right edge",
                        "Turn the right edge up"
                    ][step as usize]
                );
            }
            if feed.cancelled() {
                break;
            }
        }
        assert!(feed.cancelled());
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        assert_eq!(f.ui.arm_feedback(t).1, None);
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Three turns checked");
    }
}

#[test]
fn wrist_logs_follow_real_buttons_without_exposing_samples_or_counterfeit_success() {
    use crate::diagnostics::{EventKind as E, MetricKind as Unit, Quality as Q, Reason, testing};
    for (fault, code, unit) in [
        (1, "R7d", Unit::Percent),
        (2, "R4p", Unit::RadiansPerSecond),
        (8, "H1", Unit::Degrees),
    ] {
        let events = testing(|| {
            let mut f = enter(1.).unwrap();
            let feed = launch(&mut f);
            let t = Instant::now();
            for i in 0..60 {
                let b = crate::arm::demo_plateau(t, i, fault);
                let now = b[0].received;
                feed.push(b);
                f.ui.motion.wizard.tick(now, Some(77));
            }
            f.ui.window_blur();
            assert!(feed.cancelled());
            feed.missed_stop(false);
            f.settle();
            assert_eq!(f.ui.arm_status(), "Stop not verified");
        });
        let hit = events
            .iter()
            .find(|e| e.reason == Reason::from_code(code))
            .unwrap_or_else(|| panic!("{code} {events:#?}"));
        assert_eq!(hit.step, Some(1));
        let m = hit.metric.unwrap();
        assert_eq!(m.kind, unit);
        assert!(m.value > m.threshold.unwrap());
        assert!(hit.window.is_some_and(|w| w.pairs >= 50 && w.ms >= 500));
        assert!(events.iter().any(|e| e.kind == E::Start));
        assert!(
            events
                .iter()
                .any(|e| e.kind == E::Stop && e.quality == Q::Unverified)
        );
        assert!(
            !events
                .iter()
                .any(|e| e.kind == E::Accept || e.quality == Q::Verified)
        );
    }
}
#[test]
fn wrist_logs_actual_noisy_three_turns_wait_for_both_stop_replies() {
    use crate::diagnostics::{EventKind as E, Phase, Quality as Q, testing};
    for mode in [
        crate::arm::DemoStress::Quantized,
        crate::arm::DemoStress::Sway,
        crate::arm::DemoStress::SlowSway,
    ] {
        let events = testing(|| {
            let mut f = enter(1.25).unwrap();
            let feed = launch(&mut f);
            let t = Instant::now();
            let mut i = 0;
            'steps: for step in 0..3 {
                for k in -18..66 {
                    let b = crate::arm::demo_sweep(t, i, k, step, 16., mode);
                    let now = b[0].received;
                    i += 1;
                    feed.push(b);
                    f.ui.motion.wizard.tick(now, Some(77));
                    if feed.cancelled() {
                        break 'steps;
                    }
                }
            }
            assert!(feed.cancelled(), "{mode:?}: {}", f.ui.arm_status());
            assert_eq!(f.ui.arm_status(), "Stopping both sensors");
            feed.finish(true);
            f.settle();
            assert!(matches!(
                f.ui.arm_status(),
                "Three turns checked" | "Sensor fit only"
            ));
        });
        let accepted: Vec<_> = events
            .iter()
            .filter(|e| e.kind == E::Accept)
            .map(|e| e.step.unwrap())
            .collect();
        assert_eq!(accepted, [1, 2, 3]);
        let stop = events
            .iter()
            .position(|e| e.kind == E::Stop && e.quality == Q::Verified)
            .unwrap();
        let complete = events
            .iter()
            .position(|e| e.phase == Phase::Complete)
            .unwrap();
        assert!(stop < complete);
    }
}
#[test]
fn wrist_logs_batch_recovery_at_the_paired_handoff() {
    use crate::diagnostics::{EventKind as E, MetricKind, Quality as Q, Reason, testing};
    {
        let events = testing(|| {
            let mut f = enter(1.).unwrap();
            let feed = launch(&mut f);
            let t = Instant::now();
            for i in 0..35 {
                let mut b = crate::arm::demo_tilt(t, i, 0, i as i64 - 22, 24, 90.);
                if i == 34 {
                    b.pop();
                    for p in &mut b {
                        p.batch_count = 9;
                    }
                }
                let now = b[0].received;
                feed.push(b);
                f.ui.motion.wizard.tick(now, Some(77));
            }
            assert!(!feed.cancelled());
            // A stale read immediately following the quarantined batch
            // must not replay the previous B02 as another reset.
            f.ui.motion
                .wizard
                .tick(t + std::time::Duration::from_millis(3601), Some(77));
            assert!(feed.cancelled());
            feed.finish(true);
            f.settle();
        });
        assert_eq!(
            events
                .iter()
                .filter(|e| e.reason == Reason::from_code("B02"))
                .count(),
            1
        );
        assert!(events.iter().any(|e| e.reason == Reason::from_code("H01")));
        let e = events
            .iter()
            .find(|e| e.reason == Reason::from_code("B02") && e.metric.is_some())
            .unwrap();
        assert_eq!(e.kind, E::Retry);
        assert_eq!(e.quality, Q::Rejected);
        assert_eq!(e.metric.unwrap().kind, MetricKind::Pairs);
        assert_eq!(e.metric.unwrap().value, 9.);
        assert_eq!(e.metric.unwrap().threshold, Some(10.));
    }
}

#[test]
fn wrist_logs_stop_timeout_and_disconnect_in_the_same_frame() {
    use crate::diagnostics::{EventKind as E, Reason, testing};
    let events = testing(|| {
        let mut f = enter(1.).unwrap();
        let feed = launch(&mut f);
        f.ui.window_blur();
        feed.missed_stop(false);
        f.ui.motion.wizard.tick(Instant::now(), None);
        assert_eq!(f.ui.arm_status(), "Stop not verified");
    });
    let stops: Vec<_> = events.iter().filter(|e| e.kind == E::Stop).collect();
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].reason, Reason::from_code("S4"));
}

#[test]
fn wrist_logs_watchdog_observed_elapsed_time_not_the_limit() {
    use crate::diagnostics::{EventKind as E, MetricKind, testing};
    let events = testing(|| {
        let mut f = enter(1.).unwrap();
        let feed = launch(&mut f);
        let t = Instant::now();
        for i in 0..610 {
            let b = crate::arm::demo_sweep(t, i, -5, 0, 16., crate::arm::DemoStress::Quiet);
            let now = b[0].received;
            feed.push(b);
            f.ui.motion.wizard.tick(now, Some(77));
            if feed.cancelled() {
                break;
            }
        }
        assert!(feed.cancelled());
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Calibration incomplete");
    });
    let event = events.iter().find(|e| e.kind == E::Timeout).unwrap();
    let m = event.metric.unwrap();
    assert_eq!(m.kind, MetricKind::Milliseconds);
    assert_eq!(m.threshold, Some(60000.));
    assert_eq!(m.value, 60088.);
}

#[test]
#[ignore = "Isolated file proof for the production wrist diagnostic path"]
fn arm_log_native_proof() {
    use crate::diagnostics::{Reason, testing};
    let mut runs: Vec<crate::diagnostics::Event> = Vec::new();
    for short in [false, true] {
        let events = testing(|| {
            let mut f = enter(1.).unwrap();
            let feed = launch(&mut f);
            let t = Instant::now();
            let bound = if short { 35 } else { 56 };
            for i in 0..bound {
                let mut b = if short {
                    crate::arm::demo_tilt(t, i, 0, i as i64 - 22, 24, 90.)
                } else {
                    crate::arm::demo_plateau(t, i, 1)
                };
                if short {
                    if i == 34 {
                        b.pop();
                    }
                    let n = b.len() as u16;
                    for p in &mut b {
                        p.batch_count = n;
                        let ms = 101 * i;
                        p.tick = 3000 + ms * 1000;
                        p.gyro_tick = 6000 + ms * 100;
                        p.utc_ms = 1_800_000_000_000 + ms;
                        p.gyro_utc_ms = p.utc_ms + u64::from(i == 34);
                        p.received =
                            t + std::time::Duration::from_millis(ms + if i == 34 { 8 } else { 0 });
                    }
                }
                let now = b[0].received;
                feed.push(b);
                f.ui.motion.wizard.tick(now, Some(77));
            }
            assert!(!feed.cancelled());
            f.ui.window_blur();
            feed.finish(true);
            f.settle();
        });
        let code = if short { "B02" } else { "R7d" };
        assert!(events.iter().any(|e| e.reason == Reason::from_code(code)));
        if let Some(e) = runs.last() {
            assert_ne!(events[0].attempt, e.attempt);
        }
        runs.extend(events);
    }
    use crate::arm::DemoTail;
    for mode in [DemoTail::StepBias, DemoTail::TrueYaw] {
        runs.extend(testing(|| {
            let mut f = enter(1.25).unwrap();
            let feed = launch(&mut f);
            drive_epoch_tail(&mut f, &feed, mode, None);
            if mode == DemoTail::TrueYaw {
                f.ui.window_blur();
            }
            assert!(feed.cancelled());
            feed.finish(true);
            f.settle();
        }));
    }
    use crate::arm::DemoRate;
    for mode in [DemoRate::Isolated, DemoRate::Tremor] {
        runs.extend(peak_wizard_events(mode, true));
    }

    let file = crate::diagnostics::proof_file(&runs);
    let lines = std::fs::read_to_string(file).unwrap();
    for code in ["F3", "F4", "F8", "S3", "H4p", "V1", "V2", "V8", "V9", "V10"] {
        assert!(lines.contains(&format!("\"reason\":\"{code}\"")));
    }

    for code in ["V8", "V9", "V10"] {
        // Both admitted and rejected paired windows have their stats. The
        // earlier moving packet must not eat them in the sink's limiter.
        let key = format!("\"reason\":\"{code}\"");
        assert_eq!(
            lines
                .lines()
                .filter(|l| l.contains(&key) && l.contains("\"operation\":\"paired_windows\""))
                .count(),
            2
        );
        assert!(
            lines
                .lines()
                .any(|l| l.contains(&key) && l.contains("\"operation\":\"rest_window\""))
        );
    }

    assert!(lines.contains("\"reason\":\"R7d\""));
    assert!(lines.contains("\"acc_utc_delta_ms\":101,\"gyro_utc_delta_ms\":102"));
    assert!(lines.contains("\"acc_tick_delta\":101000,\"gyro_tick_delta\":10100"));
    assert!(lines.contains("\"host_arrival_delta_ms\":109"));
    assert!(!lines.contains("1800000000"));
}

fn drive_epoch_tail(
    f: &mut Surface,
    feed: &Feed,
    mode: crate::arm::DemoTail,
    continuity_fault: Option<i64>,
) {
    use crate::arm::DemoTail;
    let t = Instant::now();
    let mut i = 0u64;
    'outer: for step in 0..3 {
        let main = if step == 0 { 15 } else { 20 };
        let tail = if step == 0 { 162 } else { 0 };
        let mut advanced = false;
        for k in -10..main + tail + 22 {
            let mut rows = crate::arm::demo_tail(
                t,
                i,
                k,
                main,
                tail,
                step,
                16.,
                14.66667,
                if step == 0 { mode } else { DemoTail::Static },
            );
            if i == 184
                && let Some(delta) = continuity_fault
            {
                // Leave the first sequence valid so the fixture submission
                // accepts the batch. The real capture checks each pair.
                rows[1].sequence = (rows[1].sequence as i64 + delta) as u64;
            }
            i += 1;
            let at = rows[0].received;
            feed.push(rows);
            f.ui.motion.wizard.tick(at, Some(77));
            if feed.cancelled() {
                if continuity_fault.is_some() {
                    assert_eq!(i, 185, "bad pair must stop at the injected batch");
                }
                break 'outer;
            }

            // Do not feed the next turn until the real Wizard has accepted
            // this one. Retry also says "Return to face up", but does not
            // have the Prepare headline.
            let expected = ["Return to face up", "Face the watch toward you"];
            if step < 2
                && f.ui.arm_status() == "Set the starting position"
                && f.ui.arm_feedback(at).2 == expected[step]
            {
                advanced = true;
                break;
            }
        }
        if continuity_fault.is_some() || !matches!(mode, DemoTail::StepBias) {
            break;
        }
        if step < 2 {
            assert!(
                advanced,
                "turn {step} never advanced: {}",
                f.ui.arm_status()
            );
        }
    }
}

#[test]
fn wrist_logs_step_bias_recovered_only_after_confirmed_stop() {
    use crate::arm::DemoTail;
    use crate::diagnostics::{EventKind as E, MetricKind, Phase, Quality as Q, Reason, testing};
    for verified in [true, false] {
        let events = testing(|| {
            let mut f = enter(1.25).unwrap();
            let feed = launch(&mut f);
            drive_epoch_tail(&mut f, &feed, DemoTail::StepBias, None);
            assert!(
                feed.cancelled(),
                "the third accepted turn must request both Stops"
            );
            assert_eq!(f.ui.arm_status(), "Stopping both sensors");
            assert!(matches!(f.local(810., 625.), UiAction::None));
            assert!(
                f.ui.arm_export_state().is_none(),
                "must not save before Stop"
            );
            if verified {
                feed.finish(true);
                f.settle();
                assert!(matches!(
                    f.ui.arm_status(),
                    "Three turns checked" | "Sensor fit only"
                ));
            } else {
                // Fixture receives the accelerometer Stop but not the gyro Stop.
                feed.missed_stop(false);
                f.settle();
                assert_eq!(f.ui.arm_status(), "Stop not verified");
                assert!(matches!(f.local(810., 625.), UiAction::None));
                assert!(
                    f.ui.arm_export_state().is_none(),
                    "must not save on one ACK"
                );
            }
        });
        let original = events
            .iter()
            .find(|e| e.reason == Reason::from_code("F3"))
            .unwrap_or_else(|| panic!("missing original residual: {events:#?}"));
        let rescued = events
            .iter()
            .find(|e| e.reason == Reason::from_code("F4"))
            .unwrap_or_else(|| panic!("missing fallback result: {events:#?}"));
        assert_eq!(original.step, Some(1));
        assert_eq!(rescued.step, Some(1));
        let m = original.metric.expect("original positive drift comparison");
        assert_eq!(m.kind, MetricKind::Percent);
        assert!(m.value > 8.4 && m.value < 8.9, "{m:?}");
        assert_eq!(m.threshold, Some(1.));
        assert!(original.elapsed.as_secs_f64() >= 16., "{original:?}");
        let m = rescued.metric.expect("recovered drift comparison");
        assert_eq!(m.kind, MetricKind::Percent);
        assert_eq!(m.threshold, Some(1.));
        assert!((0. ..1.).contains(&m.value), "{m:?}");
        let accepted: Vec<_> = events
            .iter()
            .filter(|e| e.kind == E::Accept)
            .map(|e| e.step.unwrap())
            .collect();
        assert_eq!(accepted, [1, 2, 3]);
        let stop = events.iter().position(|e| e.kind == E::Stop).unwrap();
        assert_eq!(
            events[stop].quality,
            if verified { Q::Verified } else { Q::Unverified }
        );
        let complete = events.iter().position(|e| e.phase == Phase::Complete);
        if verified {
            assert!(complete.is_some_and(|p| p > stop));
        } else {
            assert!(complete.is_none(), "one ACK exposed a result: {events:#?}");
        }
    }
}

#[test]
fn wrist_logs_true_yaw_does_not_use_epoch_bias_rescue() {
    use crate::arm::DemoTail;
    use crate::diagnostics::{EventKind as E, Reason, testing};
    let events = testing(|| {
        let mut f = enter(1.).unwrap();
        let feed = launch(&mut f);
        drive_epoch_tail(&mut f, &feed, DemoTail::TrueYaw, None);
        assert!(
            !feed.cancelled(),
            "a local turn rejection is not a new radio action"
        );
        f.ui.window_blur();
        assert!(feed.cancelled(), "blur must still request Stop");
        feed.finish(true);
        f.settle();
        assert_eq!(f.ui.arm_status(), "Calibration cancelled");
    });
    for code in ["R7d", "F8", "BLUR"] {
        assert!(
            events.iter().any(|e| e.reason == Reason::from_code(code)),
            "missing {code}: {events:#?}"
        );
    }
    assert!(events.iter().any(|e| e.kind == E::Stop));
    assert!(
        !events
            .iter()
            .any(|e| e.kind == E::Accept || e.reason == Reason::from_code("F4")),
        "yaw leaked an accepted turn: {events:#?}"
    );
}

#[test]
fn wrist_logs_epoch_bias_rescue_cannot_hide_duplicate_or_gap() {
    use crate::arm::DemoTail;
    use crate::diagnostics::{EventKind as E, Phase, Reason, testing};
    for delta in [-1, 1] {
        let events = testing(|| {
            let mut f = enter(1.).unwrap();
            let feed = launch(&mut f);
            drive_epoch_tail(&mut f, &feed, DemoTail::StepBias, Some(delta));
            assert!(feed.cancelled(), "duplicate/gap did not request Stop");
            assert_eq!(f.ui.arm_status(), "Stopping both sensors");
            assert!(
                f.ui.arm_stop_source()
                    .is_some_and(|s| s.starts_with("The sample sequence changed"))
            );
            feed.finish(true);
            f.settle();
            assert_eq!(f.ui.arm_status(), "Calibration incomplete");
            assert!(matches!(f.local(810., 625.), UiAction::None));
            assert!(f.ui.arm_export_state().is_none());
        });
        assert!(events.iter().any(|e| e.kind == E::Stop));
        assert!(!events.iter().any(|e| {
            e.kind == E::Accept || e.phase == Phase::Complete || e.reason == Reason::from_code("F4")
        }));
    }
}

fn drive_peak(f: &mut Surface, feed: &Feed, mode: crate::arm::DemoRate) {
    use crate::arm::DemoRate;
    let mut i = 0u64;
    let accepts = mode == DemoRate::Isolated;
    // The real Stop button syncs at wall time; finish non-accepted virtual
    // traces at that instant instead of jumping 8.2s backwards on a click.
    let t = if accepts {
        Instant::now()
    } else {
        Instant::now() - std::time::Duration::from_millis(81 * 1015 / 10)
    };
    'outer: for step in 0..3 {
        let mut advanced = false;
        for k in -12..70 {
            let mode = if step == 0 { mode } else { DemoRate::Quiet };
            let rows = crate::arm::demo_rate(t, i, k, step, mode);
            i += 1;
            let at = rows[0].received;
            feed.push(rows);
            f.ui.motion.wizard.tick(at, Some(77));
            if feed.cancelled() {
                assert!(accepts && step == 2, "{mode:?} stopped on step {step}");
                break 'outer;
            }

            // Retry can also ask to return face up. Only Prepare at the new
            // step proves the previous movement was accepted.
            let expected = ["Return to face up", "Face the watch toward you"];
            if step < 2
                && f.ui.arm_status() == "Set the starting position"
                && f.ui.arm_feedback(at).2 == expected[step]
            {
                advanced = true;
                break;
            }
        }
        if !accepts {
            assert_eq!(step, 0);
            assert!(!advanced, "{mode:?} incorrectly accepted the first turn");
            break;
        }
        assert!(
            step < 2 && advanced,
            "step {step} never advanced: {}",
            f.ui.arm_status()
        );
    }
}

fn peak_wizard_events(
    mode: crate::arm::DemoRate,
    verified: bool,
) -> Vec<crate::diagnostics::Event> {
    use crate::arm::DemoRate;
    crate::diagnostics::testing(|| {
        let mut f = enter(1.25).unwrap();
        let feed = launch(&mut f);
        drive_peak(&mut f, &feed, mode);
        if mode == DemoRate::Isolated {
            assert!(feed.cancelled(), "the third turn did not request Stop");
        } else {
            assert!(
                !feed.cancelled(),
                "a local rejection must not change the radio request"
            );
            // User cancels via the same Stop button used by the real wizard.
            assert!(matches!(f.local(800., 550.), UiAction::None));
            assert!(feed.cancelled(), "Stop was not forwarded");
        }
        assert_eq!(f.ui.arm_status(), "Stopping both sensors");
        assert!(matches!(f.local(810., 625.), UiAction::None));
        assert!(f.ui.arm_export_state().is_none());

        if verified {
            feed.finish(true);
        } else {
            // Accelerometer confirms Stop; gyro does not.
            feed.missed_stop(false);
        }
        f.settle();
        if !verified {
            assert_eq!(f.ui.arm_status(), "Stop not verified");
        } else if mode == DemoRate::Isolated {
            assert!(matches!(
                f.ui.arm_status(),
                "Three turns checked" | "Sensor fit only"
            ));
        } else {
            assert_eq!(f.ui.arm_status(), "Calibration cancelled");
        }
        if !verified || mode != DemoRate::Isolated {
            assert!(matches!(f.local(810., 625.), UiAction::None));
            assert!(f.ui.arm_export_state().is_none());
        }
    })
}

#[test]
fn wrist_logs_isolated_rest_peak_recovered_only_after_confirmed_stop() {
    use crate::arm::DemoRate;
    use crate::diagnostics::{EventKind as E, MetricKind, Phase, Quality as Q, Reason};
    for verified in [true, false] {
        let events = peak_wizard_events(DemoRate::Isolated, verified);
        assert!(
            events
                .iter()
                .any(|e| e.step == Some(1) && e.reason == Reason::from_code("H4p"))
        );
        let before = events
            .iter()
            .position(|e| e.reason == Reason::from_code("V1"))
            .unwrap_or_else(|| panic!("missing original peak: {events:#?}"));
        let after = events
            .iter()
            .position(|e| e.reason == Reason::from_code("V2"))
            .unwrap_or_else(|| panic!("missing recovered peak: {events:#?}"));
        assert!(before < after);
        assert_eq!(events[before].step, Some(1));
        assert_eq!(events[after].step, Some(1));
        let original = events[before].metric.expect("original rest peak");
        let effective = events[after].metric.expect("effective rest peak");
        for m in [original, effective] {
            assert_eq!(m.kind, MetricKind::RadiansPerSecond);
            assert_eq!(m.threshold, Some(0.05));
        }
        assert!(
            original.value > 0.05 && (0.075..0.115).contains(&original.value),
            "{original:?}"
        );
        assert!((0. ..=0.05).contains(&effective.value), "{effective:?}");
        let accepted: Vec<_> = events
            .iter()
            .filter(|e| e.kind == E::Accept)
            .map(|e| e.step.unwrap())
            .collect();
        assert_eq!(accepted, [1, 2, 3]);
        let stop = events.iter().position(|e| e.kind == E::Stop).unwrap();
        assert_eq!(
            events[stop].quality,
            if verified { Q::Verified } else { Q::Unverified }
        );
        let complete = events.iter().position(|e| e.phase == Phase::Complete);
        if verified {
            assert!(complete.is_some_and(|p| p > stop));
        } else {
            assert!(complete.is_none(), "one ACK exposed a result: {events:#?}");
        }
    }
}

#[test]
fn wrist_logs_real_yaw_and_tremor_cannot_use_isolated_peak_rescue() {
    use crate::arm::DemoRate;
    use crate::diagnostics::{EventKind as E, Phase, Quality as Q, Reason};
    for mode in [DemoRate::LongYaw, DemoRate::SparseYaw, DemoRate::Tremor] {
        let events = peak_wizard_events(mode, true);
        assert!(
            events
                .iter()
                .any(|e| e.kind == E::Stop && e.quality == Q::Verified)
        );
        assert!(
            !events.iter().any(|e| {
                e.kind == E::Accept
                    || e.phase == Phase::Complete
                    || e.reason == Reason::from_code("V2")
            }),
            "{mode:?} exposed a rescued turn or export: {events:#?}"
        );
    }
}
