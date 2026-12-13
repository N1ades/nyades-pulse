//! The same isolated GCM wire used by the single-sensor viewer tests.
//! No calls to real radio, desktop, network, history, settings or OSC.
use super::*;
use crate::watch::arm_api::{ArmPhase, ArmRequest};
fn result(n: u16, code: u16) -> Packet {
    packet(
        2,
        format!("\0\x02DMSDP/1.0 {code} Test\r\nCSeq: {n}\r\n\r\n\0").into_bytes(),
    )
}
fn expect(s: &Session, index: usize, slot: u8, on: bool, seq: u16) {
    let body = command(s, index).unwrap().get(1).unwrap().to_vec();
    let text = std::str::from_utf8(&body).unwrap();
    assert!(text.contains(&format!("DataSessionID: {slot}\r\n")));
    assert!(text.contains(&format!("CSeq: {seq}\r\n")));
    assert!(text.ends_with(if on {
        "method: ENABLE\0"
    } else {
        "method: DISABLE\0"
    }));
}
fn open(s: &mut Session, ctx: &mut Ctx<'_>) -> ArmRequest {
    let req = ArmRequest::new(91);
    s.begin_arm(req.submit(), ctx);
    assert_eq!(req.view(Instant::now()).phase, ArmPhase::Catalogue);
    assert_eq!(command(s, 0).unwrap().get(1).unwrap().len(), 16);
    enqueue(s, list());
    assert!(s.pump().unwrap().is_empty());
    let at = Instant::now() + Duration::from_millis(451);
    s.drive_motion_at(ctx, false, at);
    assert!(command(s, 1).is_none());
    s.drive_motion_at(ctx, true, at);
    expect(s, 1, 71, true, 20000);
    expect(s, 2, 32, true, 20001);
    req
}
fn two_acks_and_data(s: &mut Session) {
    enqueue(
        s,
        vec![
            result(20001, 200),
            result(20000, 200),
            packet(1, data(71, 4)),
            packet(1, data(32, 5)),
        ],
    );
    assert!(s.pump().unwrap().is_empty());
}
fn assert_stops(s: &Session) {
    expect(s, 3, 32, false, 20002);
    expect(s, 4, 71, false, 20003);
    assert!(command(s, 5).is_none());
}
#[test]
fn arm_prod_joint_strict_results_cancel_and_single_sensor_reuse_have_disjoint_sequences() {
    scenario(false, |s, ctx| {
        let r = open(s, ctx);
        let busy = Request::new(91);
        s.begin_motion(busy.clone(), ctx);
        assert!(busy.done());
        let overlap = ArmRequest::new(91);
        s.begin_arm(overlap.submit(), ctx);
        assert_eq!(overlap.view(Instant::now()).phase, ArmPhase::Unavailable);
        two_acks_and_data(s);
        let rows = r.drain(Instant::now());
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0].acc, [-17, 518, -959]);
        assert_eq!(
            (rows[0].utc_ms, rows[0].gyro_utc_ms),
            (1_800_000_000_004, 1_800_000_000_005)
        );
        assert!(ctx.snap.link.connected().unwrap().motion.axes.is_none());
        r.stop();
        assert!(r.drain(Instant::now()).is_empty());
        s.drive_motion(ctx, false);
        assert_stops(s);
        enqueue(s, vec![result(20003, 200), result(20002, 200)]);
        s.pump().unwrap();
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        assert_eq!(r.view(Instant::now()).phase, ArmPhase::Stopped);
        assert!(command(s, 5).is_none());
        let single = Request::new(91);
        s.begin_motion(single, ctx);
        assert_eq!(command(s, 5).unwrap().get(1).unwrap().len(), 16);
        enqueue(s, list());
        s.pump().unwrap();
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        expect(s, 6, 71, true, 20004);
    });
}
#[test]
fn arm_prod_shutdown_cancels_both_with_no_replay_after_unverified_stop() {
    for reason in 0..5 {
        scenario(false, |s, ctx| {
            let req = open(s, ctx);
            two_acks_and_data(s);
            match reason {
                0 => req.stop(),
                1 => ctx.stop.store(true, Ordering::Release),
                2 => ctx.cancel_connect.store(true, Ordering::Release),
                3 => {
                    s.end_motion(ctx);
                }
                _ => {
                    enqueue(
                        s,
                        vec![Packet::new(
                            48,
                            1,
                            &Tlv::new().add(1, data(71, 7)).serialize(),
                        )],
                    );
                    s.pump().unwrap();
                }
            }
            s.drive_motion(ctx, false);
            assert_stops(s);
            assert!(req.drain(Instant::now()).is_empty());
            s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(4));
            assert_eq!(req.view(Instant::now()).phase, ArmPhase::Unverified);
            let retry = ArmRequest::new(91);
            s.begin_arm(retry.submit(), ctx);
            assert_stops(s);
        });
    }
}
#[test]
fn arm_prod_respects_existing_stream_session_and_capability() {
    for reason in 0..7 {
        scenario(false, |s, ctx| {
            let req = ArmRequest::new(91);
            match reason {
                0 => s.motion_capable = false,
                1 => s.key = None,
                2 => s.negotiating = true,
                3 => ctx.snap.link.connected_mut().unwrap().layout_session = 42,
                4 => req.stop(),
                5 => {
                    s.begin_motion(Request::new(91), ctx);
                }
                _ => s.motion_packet(packet(1, data(71, 2)), Instant::now()),
            }
            s.begin_arm(req.submit(), ctx);
            assert_eq!(req.view(Instant::now()).phase, ArmPhase::Unavailable);
            assert!(command(s, usize::from(reason == 5)).is_none());
        });
    }
}
#[test]
fn arm_prod_drop_in_flight_serves_unrelated_hr_and_notification_acks() {
    scenario(false, |s, ctx| {
        let r = open(s, ctx);
        let reply = |sid: u8| Packet::new(sid, 1, &Tlv::new().u32(127, 100000).serialize());
        enqueue(
            s,
            vec![
                result(20000, 200),
                reply(25),
                result(20001, 200),
                packet(1, data(32, 43)),
                packet(1, data(71, 43)),
            ],
        );
        let hr = s
            .wait_for(25, 1, None, Duration::from_secs(1), ctx)
            .unwrap();
        assert_eq!(hr.result_code(), Some(100000));
        assert_eq!(r.drain(Instant::now()).len(), 10);
        drop(r);
        enqueue(s, vec![reply(2)]);
        assert_eq!(
            s.wait_for(2, 1, None, Duration::from_secs(1), ctx)
                .unwrap()
                .result_code(),
            Some(100000)
        );
        assert_stops(s);
    });
}

#[test]
fn arm_prod_manual_gate_cancels_pending_and_rejects_all_overlap_without_radio() {
    use crate::watch::{WatchCmd, WatchControl};
    let (tx, rx) = std::sync::mpsc::channel();
    let control = WatchControl {
        motion: Default::default(),
        tx,
        stop: Arc::default(),
        cancel_transfer: Arc::default(),
        cancel_connect: Arc::default(),
        pair_pending: Arc::default(),
        pulse: Default::default(),
    };
    assert!(control.start_arm(0).is_err());
    assert!(rx.try_recv().is_err());
    let first = control.start_arm(91).unwrap();
    assert!(control.motion_pending());
    assert!(control.start_arm(91).is_err());
    let acc = Request::new(91);
    control.send(WatchCmd::StartMotion(acc.clone()));
    assert!(acc.done());
    first.stop();
    assert!(!control.motion_pending());
    let WatchCmd::StartArm(old) = rx.try_recv().unwrap() else {
        panic!()
    };
    scenario(false, |s, ctx| {
        s.begin_arm(old, ctx);
        assert!(command(s, 0).is_none());
        let next = control.start_arm(91).unwrap();
        let WatchCmd::StartArm(q) = rx.try_recv().unwrap() else {
            panic!()
        };
        s.begin_arm(q.clone(), ctx);
        assert_eq!(next.view(Instant::now()).phase, ArmPhase::Catalogue);
        // Even a replay of the same queue item must not finish the active lease.
        s.begin_arm(q, ctx);
        assert!(control.motion_pending());
        assert!(command(s, 1).is_none());
        assert!(control.start_arm(91).is_err());
        control.stop();
        assert_eq!(next.view(Instant::now()).phase, ArmPhase::Stopping);
        s.drive_motion(ctx, false);
        assert!(!s.sensor_active());
        assert!(!control.motion_pending());
        assert!(control.start_arm(91).is_err());
        assert!(rx.try_recv().is_err());
    });
}
#[test]
fn arm_prod_reader_failure_revokes_data_and_attempts_only_both_stops_on_old_channel() {
    scenario(false, |s, ctx| {
        let r = open(s, ctx);
        two_acks_and_data(s);
        assert!(r.view(Instant::now()).fresh);
        // End of input while an unrelated request may be waiting.
        assert!(s.pump().is_err());
        assert!(!r.view(Instant::now()).fresh);
        assert!(r.drain(Instant::now()).is_empty());
        assert_stops(s);
        assert_eq!(r.view(Instant::now()).phase, ArmPhase::Unverified);
        assert!(s.pump().is_err());
        s.drive_motion(ctx, true);
        assert_stops(s);
    });
}
#[test]
fn arm_prod_reopen_same_session_rejects_previous_packet_even_after_new_acks() {
    scenario(false, |s, ctx| {
        let first = open(s, ctx);
        two_acks_and_data(s);
        first.stop();
        s.drive_motion(ctx, false);
        enqueue(s, vec![result(20002, 200), result(20003, 200)]);
        s.pump().unwrap();
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        assert_eq!(first.view(Instant::now()).phase, ArmPhase::Stopped);
        let next = ArmRequest::new(91);
        s.begin_arm(next.submit(), ctx);
        enqueue(s, list());
        s.pump().unwrap();
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        expect(s, 6, 71, true, 20004);
        expect(s, 7, 32, true, 20005);
        enqueue(
            s,
            vec![
                result(20004, 200),
                result(20005, 200),
                packet(1, data(71, 4)),
                packet(1, data(32, 5)),
            ],
        );
        s.pump().unwrap();
        assert!(next.drain(Instant::now()).is_empty());
        s.drive_motion(ctx, false);
        expect(s, 8, 32, false, 20006);
        expect(s, 9, 71, false, 20007);
        assert!(command(s, 10).is_none());
    });
}
#[test]
fn arm_prod_off_wrist_still_closes_only_its_hr_stream_during_paired_reads() {
    scenario(true, |s, ctx| {
        let r = open(s, ctx);
        two_acks_and_data(s);
        let protect = |sid: u8, cid: u8, body: Tlv| {
            let enc = crate::proto::encrypt_body(&body.serialize(), &[0x42; 32], true).unwrap();
            Packet::new(sid, cid, &enc)
        };
        let ok = || protect(25, 1, Tlv::new().u32(127, 100000));
        enqueue(s, vec![ok()]);
        s.maintain_bg_hr(ctx);
        assert!(ctx.snap.link.connected().unwrap().bg_hr_active);
        let event = protect(
            0x34,
            1,
            Tlv::new()
                .u8(1, 2)
                .u16(2, 7)
                .str(3, "com.huawei.BatteryEventMgr")
                .str(4, "offline")
                .str(7, r#"{"type":"battery","wearingStatus":"OFF"}"#),
        );
        enqueue(s, vec![packet(1, data(71, 106)), event]);
        for packet in s.pump().unwrap() {
            s.on_unsolicited(packet, ctx);
        }
        enqueue(s, vec![ok(), packet(1, data(32, 107))]);
        s.settle_wrist(ctx);
        let w = ctx.snap.link.connected().unwrap();
        assert!(w.off_wrist && !w.bg_hr_active && w.motion.axes.is_none());
        assert_eq!(w.live_hr_release, crate::watch::LiveHrRelease::Acknowledged);
        assert_eq!(r.drain(Instant::now()).len(), 20);
        r.stop();
        s.drive_motion(ctx, false);
        let sent = s.motion_wire.as_ref().unwrap().writes.borrow();
        let hr = sent
            .iter()
            .filter(|(sid, _, _)| *sid == 25)
            .map(|(_, _, body)| Tlv::parse(body).unwrap().get_u64(1).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(hr, [1, 2]);
        assert_eq!(sent.iter().filter(|(sid, _, _)| *sid == 48).count(), 5);
    });
}
