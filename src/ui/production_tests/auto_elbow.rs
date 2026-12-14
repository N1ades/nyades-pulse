//! Windows renderer → control hit tests → real preview reducer → paired fixture.
//! No calls to Runtime, OpenVR, watch, app profile or network.
use super::*;
use crate::{
    elbow::tests::{path, rows},
    vr_source::{Fault, Pose},
    watch::arm_api::fixture::{self, Feed},
};
fn vr(f: &Surface, value: Result<Pose, Fault>) {
    f.ui.motion.auto.sim.as_ref().unwrap().push(value);
}
fn tick(f: &mut Surface, now: Instant) -> UiAction {
    f.frame_at(-5., -5., false, false, now)
}
fn enter(scale: f32) -> Result<Surface, String> {
    let mut f = setup(scale)?;
    let _ = f.local(580., 625.);
    assert!(f.ui.motion.auto.open);
    assert!(!f.ui.motion.wizard.open);
    let _ = f.local(824., 153.);
    assert!(!f.ui.motion.auto.dirty(), "must choose the hand first");
    let _ = f.local(648., 153.);
    let a = f.local(824., 153.);
    assert!(matches!(a, UiAction::None));
    assert!(f.ui.authorize_auto(true));
    assert!(f.ui.motion.auto.dirty());
    Ok(f)
}
fn grant(action: UiAction) -> crate::ui::PreviewGrant {
    let UiAction::PreviewArm(grant) = action else { panic!("no preview grant") };
    assert_eq!(grant.session, 77);
    grant
}
fn agree(f: &mut Surface, t: Instant) -> Feed {
    let (mut p, _) = path(0);
    p.at = t;
    vr(f, Ok(p));
    let ticket = grant(tick(f, t));
    let (r, feed) = fixture::start(77);
    f.ui.connect_auto(ticket, t, |key| {
        assert_eq!(key, 77);
        Ok(r)
    });
    // One checkout per deliberate request; a duplicate cannot start a second reader.
    f.ui.connect_auto(ticket, t, |_| panic!("duplicate reader"));
    feed
}
fn move_at(f: &mut Surface, feed: &Feed, t: Instant, i: u64) {
    let (mut p, g) = path(i);
    p.at = t;
    vr(f, Ok(p));
    feed.push(rows(t, i, g, if i % 7 == 0 { 80 } else { 0 }));
    assert!(matches!(tick(f, t), UiAction::None));
}
#[test]
fn starts_optical_first_waits_for_selected_hand_and_both_sensor_confirmations() -> Result<(), String>
{
    for scale in [1., 1.25, 1.5, 2.] {
        let mut f = enter(scale)?;
        let t = Instant::now();
        for fault in [Fault::Missing, Fault::Starting, Fault::Head, Fault::Hand] {
            vr(&f, Err(fault));
            assert!(matches!(tick(&mut f, t), UiAction::None));
            assert!(f.ui.motion.auto.frame.is_none());
            assert!(f.ui.motion.auto.dirty());
        }
        let feed = agree(&mut f, t);
        move_at(&mut f, &feed, t, 0);
        let v = f.ui.motion.auto.frame.unwrap();
        assert!(v.hypotheses.is_none());
        assert!(!feed.cancelled());
        let _ = f.local(824., 153.);
        assert!(feed.cancelled());
        assert!(f.ui.motion.auto.frame.is_none());
        feed.finish(true);
        assert!(matches!(tick(&mut f, t), UiAction::None));
        assert!(!f.ui.motion.auto.dirty());
        assert_eq!(f.ui.motion.auto.status(), "Both sensors stopped");
    }
    Ok(())
}
#[test]
fn natural_motion_produces_two_branches_not_a_virtual_tracker_then_loss_withdraws()
-> Result<(), String> {
    let mut f = enter(1.)?;
    let t = Instant::now();
    let feed = agree(&mut f, t);
    for i in 0..49 {
        let at = t + Duration::from_millis(i * 203 / 2);
        move_at(&mut f, &feed, at, i);
    }
    let b = f.ui.motion.auto.frame.unwrap().hypotheses.unwrap();
    let (a, c) = b.branches(0.5);
    assert_ne!(a, c);
    vr(&f, Err(Fault::Hand));
    let lost = t + Duration::from_secs(5);
    let _ = tick(&mut f, lost);
    assert!(f.ui.motion.auto.frame.is_none() && feed.cancelled());
    feed.missed_stop(false);
    let _ = tick(&mut f, lost);
    assert_eq!(f.ui.motion.auto.status(), "Stop not verified");
    let _ = f.local(824., 153.);
    assert!(!f.ui.motion.auto.dirty());
    let w = f.snap.watch.link.connected_mut().unwrap();
    w.layout_session += 1;
    w.motion_link += 1;
    let _ = tick(&mut f, lost);
    assert!(!f.ui.motion.auto.dirty());
    assert!(f.ui.motion.auto.frame.is_none());
    assert_ne!(f.ui.motion.auto.status(), "Stop not verified");
    Ok(())
}
#[test]
fn stale_epoch_or_blur_retires_authority_even_if_a_pose_returns() -> Result<(), String> {
    for case in 0..8 {
        let mut f = enter(1.)?;
        let t = Instant::now();
        let feed = agree(&mut f, t);
        move_at(&mut f, &feed, t, 0);
        let mut at = t + Duration::from_millis(8);
        let mut p = path(1).0;
        match case {
            0 => f.ui.window_blur(),
            1 => vr(&f, Err(Fault::Changed)),
            2 => vr(&f, Err(Fault::Missing)),
            3 => at = t + Duration::from_millis(105),
            4 => {
                at = t + Duration::from_millis(285);
                p.at = at;
                vr(&f, Ok(p));
            }
            5 => {
                p.epoch += 1;
                p.at = at;
                vr(&f, Ok(p));
            }
            6 => {
                f.snap.watch.link.connected_mut().unwrap().layout_session += 1;
            }
            _ => {
                let _ = f.ui.on_key(Key::Escape, None);
            }
        }
        let _ = tick(&mut f, at);
        assert!(
            feed.cancelled() && f.ui.motion.auto.frame.is_none(),
            "case {case}"
        );
        p.at = at;
        vr(&f, Ok(p));
        feed.finish(true);
        assert!(matches!(tick(&mut f, at), UiAction::None));
        assert!(!f.ui.motion.auto.dirty());
    }
    Ok(())
}
#[test]
fn disabled_while_offline_no_click_through_after_connection() -> Result<(), String> {
    let mut f = setup(1.)?;
    let _ = f.local(580., 625.);
    let _ = f.local(648., 153.);
    let connected = std::mem::take(&mut f.snap.watch.link);
    let _ = f.frame(RAIL + 824., 153., true, false);
    f.snap.watch.link = connected;
    let _ = f.frame(RAIL + 824., 153., false, true);
    assert!(!f.ui.motion.auto.dirty());
    Ok(())
}

#[test]
#[ignore = "Synthetic wire replay and event file require an isolated LOCALAPPDATA"]
fn auto_elbow_wire_replay_and_event_proof() {
    let path = crate::diagnostics::with_auto_log(|| {
        for late in [false, true] {
            let mut f = enter(1.).unwrap();
            let start = Instant::now();
            let update = |f: &mut Surface, at: Instant| {
                let mut pose = path(42).0;
                pose.at = at;
                vr(f, Ok(pose));
                tick(f, at)
            };
            vr(&f, Err(Fault::Missing));
            assert!(matches!(tick(&mut f, start), UiAction::None));
            let ticket = grant(update(&mut f, start));
            let (mut replay, r) = crate::watch::AutoReplay::begin(77, start);
            f.ui.connect_auto(ticket, start, |_| Ok(r));
            let t = start + Duration::from_millis(450);
            replay.enable(t);
            let _ = update(&mut f, t);
            assert!(
                f.ui.motion.auto.frame.is_none(),
                "one Start ACK cannot grant a pose"
            );
            replay.second_ack(t);
            for i in 0..35 {
                let now = t + Duration::from_millis(i * 203 / 2);
                replay.batch(now, i, if i == 34 { 9 } else { 10 });
                assert!(matches!(update(&mut f, now), UiAction::None));
                let v =
                    f.ui.motion
                        .auto
                        .frame
                        .expect("entire 10..9 packets are accepted");
                assert!(v.hypotheses.is_none());
            }
            let t = t + Duration::from_millis(17 * 203 + 1);
            let _ = f.frame_at(RAIL + 824., 153., true, false, t);
            let _ = f.frame_at(RAIL + 824., 153., false, true, t);
            assert!(f.ui.motion.auto.frame.is_none());
            replay.disable(t);
            let _ = tick(&mut f, t);
            assert_eq!(
                f.ui.motion.auto.status(),
                "Stopping both sensors",
                "one Stop ACK and late Start"
            );
            replay.acknowledge(t);
            let _ = tick(&mut f, t);
            assert_eq!(
                f.ui.motion.auto.status(),
                "Stopping both sensors",
                "still in quiet tail"
            );
            let done = t + Duration::from_millis(450);
            replay.quiet(done, late);
            let _ = tick(&mut f, done);
            assert_eq!(
                f.ui.motion.auto.status(),
                if late {
                    "Stop not verified"
                } else {
                    "Both sensors stopped"
                }
            );
            assert!(!f.ui.motion.auto.dirty() && f.ui.motion.auto.frame.is_none());
        }
    });
    let text = std::fs::read_to_string(path).unwrap();
    for (op, out) in [
        ("SteamVR", "Unavailable"),
        ("SteamVR", "Ok"),
        ("WatchStream", "Pending"),
        ("IkPreview", "Ok"),
        ("Stop", "Acknowledged"),
        ("Stop", "Unverified"),
    ] {
        assert!(
            text.contains(&format!(
                r#""subsystem":"AutoElbow","operation":"{op}","outcome":"{out}""#
            )),
            "expected {op}/{out}: {text}"
        );
    }
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(v.as_object().unwrap().keys().all(|k| matches!(
            k.as_str(),
            "schema"
                | "version"
                | "utc_unix_ms"
                | "elapsed_ms"
                | "subsystem"
                | "operation"
                | "outcome"
                | "level"
        )));
    }
    assert_eq!(
        crate::watch::SIM_WATCH_SPAWNS.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    eprintln!(
        "Windows entry → VR mailbox → two real engine Start ACKs → 34 x 10 + 1 x 9 → two Stop ACKs → quiet vs late data; real_watch_worker=0, OpenVR loader excluded at compile time."
    );
}
#[test]
fn segment_reset_reacquires_but_no_pose_survives_a_silent_gap() -> Result<(), String> {
    let mut f = enter(1.)?;
    let t = Instant::now();
    let feed = agree(&mut f, t);
    move_at(&mut f, &feed, t, 0);
    for i in [1u64, 2, 3] {
        let at = t + Duration::from_millis(i * 203 / 2);
        let (mut p, g) = path(i);
        p.at = at;
        vr(&f, Ok(p));
        let mut batch = rows(at, i, g, 0);
        if i != 2 {
            batch[5].acc[1] = i16::MIN;
        }
        feed.push(batch);
        let _ = tick(&mut f, at);
        assert_eq!(f.ui.motion.auto.frame.is_some(), i == 2);
        assert!(!feed.cancelled());
    }
    let at = t + Duration::from_millis(610);
    let mut p = path(4).0;
    p.at = at;
    vr(&f, Ok(p));
    let _ = tick(&mut f, at);
    assert!(f.ui.motion.auto.frame.is_none() && feed.cancelled());
    Ok(())
}
#[test]
fn stop_before_attach_and_pending_role_loss_never_dispatch_to_d3() -> Result<(), String> {
    for lost_before in [true, false] {
        let mut f = enter(1.)?;
        let t = Instant::now();
        let mut p = path(0).0;
        p.at = t;
        vr(&f, Ok(p));
        let ticket = grant(tick(&mut f, t));
        if lost_before {
            f.ui.window_blur();
        } else {
            vr(&f, Err(Fault::Changed));
        }
        f.ui.connect_auto(ticket, t, |_| panic!("lost authorization"));
        assert!(!f.ui.motion.auto.dirty());
    }
    Ok(())
}

#[test]
fn start_loses_focus_before_dispatch_no_loader_and_no_stream() -> Result<(), String> {
    let mut f = setup(1.)?;
    let _ = f.local(580., 625.);
    let _ = f.local(648., 153.);
    let _ = f.local(824., 153.);
    assert!(
        f.ui.motion.auto.sim.is_none(),
        "must not open loader inside draw"
    );
    f.ui.authorize_auto(false);
    assert!(!f.ui.motion.auto.dirty());
    assert!(f.ui.motion.auto.sim.is_none());
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
fn controller_only() -> Result<Surface, String> {
    let mut f = setup(1.)?;
    let _ = f.local(580., 625.);
    f.snap.watch.link = Default::default();
    let _ = f.local(105., 193.);
    let _ = f.local(648., 153.);
    let _ = f.local(824., 153.);
    assert!(f.ui.authorize_auto(true));
    Ok(f)
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc31_first_loss_withdraws_both_views_until_new_same_epoch_sample() -> Result<(), String> {
    for fault in [Fault::Missing, Fault::Starting, Fault::Head, Fault::Hand] {
        let mut f = controller_only()?;
        let mut p = path(0).0;
        let t = Instant::now();
        p.at = t;
        vr(&f, Ok(p));
        let _ = tick(&mut f, t);
        assert!(f.ui.motion.auto.frame.is_some() && f.ui.motion.auto.diagnostic().is_some());
        vr(&f, Err(fault));
        for lag in [1, 1000, 2000] {
            let at = t + Duration::from_millis(lag);
            let _ = tick(&mut f, at);
            assert!(f.ui.motion.auto.frame.is_none(), "visible {fault:?} +{lag}ms");
            assert!(f.ui.motion.auto.diagnostic().is_none(), "diagnostic {fault:?}");
            assert!(f.ui.motion.auto.dirty(), "retry same input without rearming");
        }
        let at = t + Duration::from_millis(2001);
        for x in [233., 105.] {
            let _ = f.frame_at(RAIL + x, 193., true, false, at);
            let _ = f.frame_at(RAIL + x, 193., false, true, at);
            assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
        }
        p.at = at + Duration::from_millis(1);
        vr(&f, Ok(p));
        let _ = tick(&mut f, p.at);
        assert!(f.ui.motion.auto.frame.is_some() && f.ui.motion.auto.diagnostic().is_some());
        vr(&f, Err(fault));
        let _ = tick(&mut f, p.at + Duration::from_millis(1));
        // A pre-loss sample can still fit the TTL. It must not reappear.
        vr(&f, Ok(p));
        let _ = tick(&mut f, p.at + Duration::from_millis(2));
        assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
        p.epoch += 1;
        p.at += Duration::from_millis(3);
        vr(&f, Ok(p));
        let _ = tick(&mut f, p.at);
        assert!(!f.ui.motion.auto.dirty(), "changed epoch must require fresh authorization");
        assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc31_dashboard_release_never_skips_loss_or_delays_d3_stop() -> Result<(), String> {
    for watch in [false, true] {
        for fault in [Fault::Missing, Fault::Starting, Fault::Head, Fault::Hand,
                      Fault::Changed, Fault::Stale, Fault::Failed] {
            let mut f = if watch { enter(1.)? } else { controller_only()? };
            let t = Instant::now();
            let feed = if watch {
                let feed = agree(&mut f, t);
                move_at(&mut f, &feed, t, 0);
                Some(feed)
            } else {
                let mut p = path(0).0;
                p.at = t;
                vr(&f, Ok(p));
                let _ = tick(&mut f, t);
                None
            };
            let _ = f.frame_at(RAIL + 530., 193., true, false, t);
            assert!(f.ui.motion.auto.frame.is_some());
            vr(&f, Err(fault));
            let _ = f.frame_at(RAIL + 530., 193., false, true, t + Duration::from_millis(1));
            assert!(f.ui.motion.auto.frame.is_none(), "Dashboard {fault:?} D3={watch}");
            assert!(f.ui.motion.auto.diagnostic().is_none());
            if let Some(feed) = feed {
                assert!(feed.cancelled(), "cancel D3 on the same frame");
                feed.finish(true);
                let _ = tick(&mut f, t + Duration::from_millis(2));
            }
        }
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc31_dashboard_never_eats_or_duplicates_the_first_valid_arm_request() -> Result<(), String> {
    for fault_after_click in [false, true] {
        let mut f = enter(1.)?;
        let t = Instant::now();
        vr(&f, Err(Fault::Starting));
        let _ = f.frame_at(RAIL + 530., 193., true, false, t);
        let mut pose = path(0).0;
        pose.at = t;
        vr(&f, Ok(pose));
        let click = f.frame_at(RAIL + 530., 193., false, true, t);
        assert!(matches!(click, UiAction::Dashboard(true)));
        assert!(f.ui.motion.auto.pending_grant().is_none());
        if fault_after_click {
            vr(&f, Err(Fault::Head));
            assert!(matches!(tick(&mut f, t), UiAction::None));
            assert!(f.ui.motion.auto.frame.is_none());
            assert!(f.ui.motion.auto.pending_grant().is_none());
        } else {
            let _ = grant(tick(&mut f, t));
            assert!(matches!(tick(&mut f, t), UiAction::None));
        }
        f.ui.window_blur();
        assert!(!f.ui.motion.auto.dirty());
    }
    Ok(())
}

#[test]
fn rc31_unavailable_waist_has_explanation_and_cannot_arm_a_source() -> Result<(), String> {
    let mut f = setup(1.)?;
    let _ = f.local(580., 625.);
    let _ = f.local(233., 193.);
    let _ = f.local(648., 153.);
    let _ = f.local(824., 153.);
    assert!(!f.ui.motion.auto.dirty());
    assert_eq!(f.ui.motion.auto.status(), "Waist input unavailable");
    let _ = f.local(105., 193.);
    let _ = f.local(824., 153.);
    assert!(f.ui.authorize_auto(true));
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc32_stop_never_turns_into_start_or_keeps_keyboard_activation() -> Result<(), String> {
    for fault in [Fault::Stale, Fault::Changed, Fault::Failed] {
        for route in 0..4 {
            let mut f = controller_only()?;
            let mut p = path(0).0;
            let t = Instant::now();
            let at = |n| t + Duration::from_millis(n);
            p.at = t;
            vr(&f, Ok(p));
            let _ = tick(&mut f, t);
            let stop = Rect::new(722., 132., 200., 42.);
            if route == 1 {
                let _ = f.frame_at(RAIL + 824., 153., true, false, t);
            } else if route >= 2 {
                for _ in 0..48 {
                    if f.ui.focus.focused(stop) { break; }
                    let _ = f.ui.on_key(Key::Tab, None);
                    let _ = tick(&mut f, t);
                }
                assert!(f.ui.focus.focused(stop));
            }
            vr(&f, Err(fault));
            let _ = tick(&mut f, at(1));
            assert!(!f.ui.motion.auto.dirty());
            assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
            match route {
                0 => { let _ = f.frame_at(RAIL + 824., 153., true, false, at(4000)); }
                1 => {}
                _ => { let _ = f.ui.on_key(if route == 2 { Key::Enter } else { Key::Space }, None); }
            }
            let _ = f.frame_at(RAIL + 824., 153., false, route < 2, at(4010));
            assert!(!f.ui.motion.auto.dirty(), "old stop armed {fault:?} via route {route}");
            // Explicit recovery must remain reachable by a *new* action.
            let _ = f.frame_at(RAIL + 200., 502., true, false, at(4020));
            let _ = f.frame_at(RAIL + 200., 502., false, true, at(4030));
            assert!(f.ui.motion.auto.dirty() && f.ui.authorize_auto(true));
            f.ui.window_blur();
        }
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc32_switch_away_while_waiting_does_not_open_d3_later() -> Result<(), String> {
    for mode in [105., 233.] {
        for when in [0, 1, 2] {
            let mut f = enter(1.)?;
            let t = Instant::now();
            vr(&f, Err(Fault::Missing));
            let _ = tick(&mut f, t);
            let mut p = path(0).0;
            p.at = t;
            if when == 0 { vr(&f, Ok(p)); }
            assert!(matches!(f.frame_at(RAIL + mode, 193., true, false, t), UiAction::None));
            if when == 1 { vr(&f, Ok(p)); }
            assert!(matches!(f.frame_at(RAIL + mode, 193., false, true, t), UiAction::None));
            if when == 2 { vr(&f, Ok(p)); }
            assert!(matches!(tick(&mut f, t), UiAction::None));
            assert!(matches!(f.frame_at(RAIL + 361., 193., true, false, t), UiAction::None));
            assert!(matches!(f.frame_at(RAIL + 361., 193., false, true, t), UiAction::None));
            assert!(matches!(tick(&mut f, t), UiAction::None));
            f.ui.window_blur();
        }
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc32_leaving_active_watch_cancels_both_lanes_before_any_more_data() -> Result<(), String> {
    for mode in [105., 233.] {
        for clean in [true, false] {
            let mut f = enter(1.)?;
            let t = Instant::now();
            let feed = agree(&mut f, t);
            move_at(&mut f, &feed, t, 0);
            let _ = f.frame_at(RAIL + mode, 193., true, false, t);
            let _ = f.frame_at(RAIL + mode, 193., false, true, t);
            assert!(feed.cancelled() && f.ui.motion.auto.frame.is_none());
            assert!(f.ui.motion.auto.diagnostic().is_none());
            assert_eq!(f.ui.motion.auto.status(), "Stopping both sensors");
            assert!(!feed.try_push(rows(t, 1, [0., 1., 0.], 0)), "late data accepted");
            f.ui.window_blur();
            let _ = tick(&mut f, t);
            assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
            feed.finish(clean);
            let _ = tick(&mut f, t);
            assert!(!f.ui.motion.auto.dirty());
            if !clean { assert_eq!(f.ui.motion.auto.status(), "Stop not verified"); }
        }
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc32_a_late_grant_is_not_reusable_in_the_same_watch_session() -> Result<(), String> {
    for mode in [105., 233.] {
        let mut f = enter(1.)?;
        let t = Instant::now();
        let mut p = path(0).0;
        p.at = t;
        vr(&f, Ok(p));
        let old = grant(tick(&mut f, t));
        let _ = f.frame_at(RAIL + mode, 193., true, false, t);
        let _ = f.frame_at(RAIL + mode, 193., false, true, t);
        f.ui.connect_auto(old, t, |_| panic!("old checkout after changing mode"));
        // Optics can remain active, but cannot re-authorize either D3 lane.
        if f.ui.motion.auto.dirty() {
            let _ = f.frame_at(RAIL + 824., 153., true, false, t);
            let _ = f.frame_at(RAIL + 824., 153., false, true, t);
        }
        let _ = f.frame_at(RAIL + 361., 193., true, false, t);
        let _ = f.frame_at(RAIL + 361., 193., false, true, t);
        let _ = f.frame_at(RAIL + 200., 502., true, false, t);
        let _ = f.frame_at(RAIL + 200., 502., false, true, t);
        assert!(f.ui.motion.auto.dirty() && f.ui.authorize_auto(true));
        vr(&f, Ok(p));
        let new = grant(tick(&mut f, t));
        assert_ne!(old, new);
        f.ui.connect_auto(old, t, |_| panic!("stale grant consumed new checkout"));
        let (r, feed) = fixture::start(77);
        f.ui.connect_auto(new, t, |s| { assert_eq!(s, 77); Ok(r) });
        f.ui.connect_auto(new, t, |_| panic!("duplicate grant"));
        f.ui.window_blur();
        assert!(feed.cancelled());
        feed.finish(true);
        let _ = tick(&mut f, t);
        assert!(!f.ui.motion.auto.dirty());
    }
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
fn rc32_exit_during_start_late_ack_never_republishes_before_confirmed_stop() -> Result<(), String> {
    for via_mode in [false, true] {
        for late in [false, true] {
            let mut f = enter(1.)?;
            let start = Instant::now();
            let set_pose = |f: &Surface, at: Instant| {
                let mut p = path(0).0;
                p.at = at;
                vr(f, Ok(p));
            };
            set_pose(&f, start);
            let ticket = grant(tick(&mut f, start));
            let (mut wire, request) = crate::watch::AutoReplay::begin(77, start);
            f.ui.connect_auto(ticket, start, |_| Ok(request));
            let t = start + Duration::from_millis(450);
            wire.enable(t); // One Start ACK; the other is still pending.
            set_pose(&f, t);
            let _ = tick(&mut f, t);
            if via_mode {
                let _ = f.frame_at(RAIL + 105., 193., true, false, t);
                let _ = f.frame_at(RAIL + 105., 193., false, true, t);
            } else {
                f.ui.window_blur();
            }
            assert_eq!(f.ui.motion.auto.status(), "Stopping both sensors");
            assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
            wire.disable(t); // Observe both real Stop commands and one Stop response.
            wire.second_ack(t); // A delayed Start reply does not authorize anything.
            let _ = tick(&mut f, t);
            assert_eq!(f.ui.motion.auto.status(), "Stopping both sensors");
            wire.acknowledge(t);
            let _ = tick(&mut f, t);
            assert_eq!(f.ui.motion.auto.status(), "Stopping both sensors");
            let done = t + Duration::from_millis(450);
            wire.quiet(done, late);
            let _ = tick(&mut f, done);
            assert_eq!(f.ui.motion.auto.status(), if late { "Stop not verified" } else { "Both sensors stopped" });
            assert!(f.ui.motion.auto.frame.is_none() && f.ui.motion.auto.diagnostic().is_none());
            f.ui.connect_auto(ticket, done, |_| panic!("delayed checkout revived a retired D3"));
            assert!(!f.ui.motion.auto.dirty());
        }
    }
    Ok(())
}

#[test]
fn estimator_variants_are_preview_only_and_optical_can_run_without_a_watch() -> Result<(), String> {
    for scale in [1., 1.5] {
        let mut f = setup(scale)?;
        let _ = f.local(580., 625.);
        f.snap.watch.link = Default::default();
        let _ = f.local(105., 193.); // Baseline
        let _ = f.local(648., 153.); // Right
        let _ = f.local(824., 153.); // Start preview
        assert!(f.ui.authorize_auto(true));
        assert!(f.ui.motion.auto.dirty(), "a baseline needs no D3");
        let at = Instant::now();
        let mut p = path(0).0;
        p.at = at;
        vr(&f, Ok(p));
        assert!(matches!(tick(&mut f, at), UiAction::None));
        let base = f.ui.motion.auto.frame.expect("optical-only preview");
        assert!(base.hypotheses.is_none());
        let next = at + Duration::from_millis(9);
        let mut q = p;
        q.at = next;
        vr(&f, Ok(q));
        // Switching to Torso does not relabel an optical-only estimate.
        assert!(matches!(f.frame_at(RAIL + 233., 193., true, false, next), UiAction::None));
        assert!(matches!(f.frame_at(RAIL + 233., 193., false, true, next), UiAction::None));
        assert!(f.ui.motion.auto.frame.is_none(), "without waist, Torso is unavailable");
        // Choosing the Hybrid display cannot grant an arm lease. Only a
        // new deliberate Start after Stop may authorize Hybrid.
        assert!(matches!(f.frame_at(RAIL + 361., 193., true, false, next), UiAction::None));
        assert!(matches!(f.frame_at(RAIL + 361., 193., false, true, next), UiAction::None));
        assert!(f.ui.motion.auto.dirty());
        assert_eq!(f.ui.motion.auto.frame.unwrap().estimate, base.estimate);
        f.ui.window_blur();
        assert!(!f.ui.motion.auto.dirty());
        assert!(f.ui.motion.auto.frame.is_none());
    }
    Ok(())
}

#[cfg(feature="vr-dashboard")]
#[test]
fn dashboard_click_only_emits_opt_in_and_does_not_arm_d3() -> Result<(), String> {
    use crate::vr_dashboard::{Status,status,with_status};
    for scale in [1.,1.5] {
        let mut f=setup(scale)?;
        let _=f.local(580.,625.);
        assert!(f.ui.motion.auto.open);
        assert!(status()==Status::Off);
        assert!(!f.ui.motion.auto.dirty());
        assert!(matches!(f.local(530.,193.),UiAction::Dashboard(true)));
        assert!(status()==Status::Off, "paint only emits an opt-in action");
        with_status(Status::Unavailable,||assert!(matches!(f.local(530.,193.),UiAction::None)));
        with_status(Status::Closing,||assert!(matches!(f.local(530.,193.),UiAction::None)));
        with_status(Status::Enabled,||assert!(matches!(f.local(530.,193.),UiAction::Dashboard(false))));
        assert!(!f.ui.motion.auto.dirty(), "panel has no authority over D3");
        assert!(f.ui.motion.auto.sim.is_none());
        f.ui.window_blur();
        assert!(matches!(tick(&mut f,Instant::now()),UiAction::None));
    }
    Ok(())
}
