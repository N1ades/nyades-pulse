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
        s.dispatch_received_at(vec![], Instant::now() + Duration::from_secs(1));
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

fn isolated_control() -> (
    crate::watch::WatchControl,
    std::sync::mpsc::Receiver<crate::watch::WatchCmd>,
) {
    use crate::watch::WatchControl;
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
    (control, rx)
}
#[test]
fn arm_cadence_disconnect_revokes_owner_before_radio_loop_runs() {
    use crate::watch::WatchCmd;
    let (control, rx) = isolated_control();
    let reader = control.start_arm(91).unwrap();
    let WatchCmd::StartArm(q) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert!(q.lease.claim());
    control.send(WatchCmd::Disconnect);
    assert!(control.cancel_connect.load(Ordering::Acquire));
    assert!(q.lease.cancelled());
    assert!(matches!(rx.try_recv(), Ok(WatchCmd::Disconnect)));
    assert!(reader.drain(Instant::now()).is_empty());
}
#[test]
fn arm_prod_manual_gate_cancels_pending_and_rejects_all_overlap_without_radio() {
    use crate::watch::WatchCmd;
    let (control, rx) = isolated_control();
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
        s.dispatch_received_at(vec![], Instant::now() + Duration::from_secs(1));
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

#[cfg(feature = "arm-calibration")]
#[test]
fn arm_prod_protected_pair_to_three_tilts_to_correlated_cleanup() {
    // All values are invented. The timing follows the measured UTC mean
    // and maximum inter-sensor skew, not any captured physical motion.
    scenario(false, |s, ctx| {
        let r = open(s, ctx);
        let t = Instant::now() + Duration::from_millis(500);
        s.motion_packet(result(20000, 200), t);
        s.motion_packet(result(20001, 200), t);
        let v = r.view(t);
        assert_eq!(v.start_ack, [true; 2]);
        let mut trial = crate::arm::Capture::new((v.session, v.stream));
        let mut finished = None;
        for i in 0..=243 {
            let fake = crate::arm::demo(t, if i >= 164 { i + 3 } else { i }, 0);
            let ms = i * 1015 / 10;
            let at = t + Duration::from_millis(ms + (i * 17) % 30);
            r.mark_foreground(at);
            for slot in if i % 2 == 0 { [32, 71] } else { [71, 32] } {
                let mut bytes = vec![slot];
                let stamp = 1_800_000_000_000 + ms + u64::from(slot == 32 && i % 17 == 0);
                bytes.extend_from_slice(&(ms + u64::from(slot) * 1000).to_be_bytes());
                bytes.extend_from_slice(&stamp.to_be_bytes());
                for row in &fake {
                    for axis in if slot == 71 { row.acc } else { row.gyro } {
                        bytes.extend_from_slice(&axis.to_le_bytes());
                    }
                }
                s.motion_packet(packet(1, bytes), at);
            }
            s.drive_motion_at(ctx, true, at);
            let rows = r.drain(at);
            assert_eq!(rows.len(), 10);
            finished = trial.ingest(at, &rows).unwrap();
            assert_eq!(finished.is_some(), i == 243);
        }
        let done = t + Duration::from_millis(24_700);
        assert!(finished.unwrap().max_error < 0.25);
        assert_eq!(r.view(done).pairs, 2440);
        r.stop();
        s.drive_motion_at(ctx, false, done);
        assert_stops(s);
        s.motion_packet(result(20003, 200), done);
        s.motion_packet(result(20002, 200), done);
        s.dispatch_received_at(vec![], done + Duration::from_millis(500));
        s.drive_motion_at(ctx, false, done + Duration::from_millis(500));
        assert_eq!(r.view(done).stop_ack, [true; 2]);
        assert_eq!(r.view(done).phase, ArmPhase::Stopped);
        assert!(r.drain(done).is_empty());
    });
}

#[test]
fn arm_cadence_cancel_is_serviced_before_unrelated_queued_icon_reply() {
    scenario(false, |s, ctx| {
        let r = open(s, ctx);
        two_acks_and_data(s);
        s.p2p_icon_inbox.push_back(vec![17, 18]);
        r.stop();
        assert_eq!(
            s.wait_p2p_icon_reply(Duration::from_secs(1), ctx),
            Some(vec![17, 18])
        );
        assert_stops(s);
    });
}

#[test]
fn arm_cadence_complete_catalogue_without_gyro_does_not_disable_acc() {
    scenario(false, |s, ctx| {
        let r = ArmRequest::new(91);
        s.begin_arm(r.submit(), ctx);
        let mut responses = list();
        responses[1] = packet(2, descriptor(32, 7));
        enqueue(s, responses);
        s.pump().unwrap();
        s.drive_motion_at(ctx, true, Instant::now() + Duration::from_secs(1));
        assert_eq!(r.view(Instant::now()).phase, ArmPhase::Unavailable);
        assert!(command(s, 1).is_none());
        let next = Request::new(91);
        s.begin_motion(next.clone(), ctx);
        assert!(!next.done());
        assert_eq!(command(s, 1).unwrap().get(1).unwrap().len(), 16);
    });
}

#[test]
fn arm_stop_boundary_protected_read_dispatches_all_before_completion() {
    for mode in 0..5 {
        scenario(false, |s, ctx| {
            let r = open(s, ctx);
            two_acks_and_data(s);
            r.stop();
            s.drive_motion(ctx, false);
            assert_stops(s);
            let t = Instant::now();
            let at = t + Duration::from_millis(450);
            s.dispatch_received_at(vec![result(20002, 200), result(20003, 200)], t);
            assert_eq!(r.view(t).phase, ArmPhase::Tail);
            s.drive_motion_at(ctx, false, at);
            assert_eq!(r.view(at).phase, ArmPhase::Tail, "a tick is not a read");
            let reply = Packet::new(25, 1, &Tlv::new().u32(127, 100000).serialize());
            match mode {
                0 => {
                    assert!(s.dispatch_received_at(vec![], at).is_empty());
                }
                1 => {
                    let others = s.dispatch_received_at(
                        vec![reply, result(20000, 200), packet(1, data(32, 106))],
                        at,
                    );
                    assert_eq!(others.len(), 1);
                    assert_eq!(others[0].sid, 25);
                }
                2 => {
                    assert!(s.pump().is_err());
                }
                3 => {
                    s.dispatch_received_at(vec![reply, result(20002, 200)], at);
                }
                4 => {
                    s.dispatch_received_at(vec![reply, Packet::new(48, 1, b"bad")], at);
                }
                _ => unreachable!(),
            }
            let v = r.view(at);
            assert_eq!(
                v.phase,
                if mode == 0 {
                    ArmPhase::Stopped
                } else {
                    ArmPhase::Unverified
                }
            );
            assert_eq!(v.clean_stop, mode == 0);
            assert_eq!(s.arm.blocked, mode != 0);
            assert_eq!(s.motion_snapshot().can_start(), mode == 0);
            assert_eq!(v.stop_detail.lost, mode == 2);
            assert_eq!(v.stop_detail.sensors[1].in_tail, u32::from(mode == 1));
            assert_eq!(v.stop_detail.sensors[1].duplicates, u16::from(mode == 3));
            if mode == 4 {
                assert!(v.note.contains("protected"));
            }
            assert_stops(s);
        });
    }
}

#[cfg(all(
    feature = "arm-calibration",
    feature = "rust-glass-ui",
    not(feature = "study")
))]
#[test]
fn arm_stop_protected_session_and_ui_25s_focus_loss_or_normal_completion() {
    // Measured control timing; all sensor values below are invented.
    // Split each authenticated message across synthetic RFCOMM chunks
    // and share the same dispatcher with unrelated HR/notification replies.
    fn deliver(s: &mut Session, pkts: Vec<Packet>, at: Instant) -> Vec<Packet> {
        let mut bytes = Vec::new();
        for p in pkts {
            assert!(p.is_encrypted());
            let body = p.tlv.unwrap().serialize();
            for frame in crate::proto::serialize_sliced(p.sid, p.cid, &body, 64) {
                bytes.extend_from_slice(&frame);
            }
        }
        let mut decoded = Vec::new();
        for part in bytes.chunks(37) {
            decoded.extend(s.parser.feed(part));
        }
        s.dispatch_received_at(decoded, at)
    }
    let unrelated = |sid: u8| {
        let b =
            crate::proto::encrypt_body(&Tlv::new().u32(127, 100000).serialize(), &[0x42; 32], true)
                .unwrap();
        Packet::new(sid, 1, &b)
    };
    for mode in 0..6 {
        scenario(false, |s, ctx| {
            let reader = open(s, ctx);
            let ticket = reader.submit();
            let mut ui = crate::ui::UiState::arm_fixture_ui(reader);
            let start = Instant::now() + Duration::from_millis(500);
            let extra = deliver(
                s,
                vec![result(20000, 200), unrelated(25), result(20001, 200)],
                start,
            );
            assert_eq!(extra.len(), 1);
            assert_eq!(extra[0].result_code(), Some(100000));
            let cancel = mode == 1 || mode == 5;
            let last = match mode {
                1 => 239,
                5 => 98,
                _ => 243,
            };
            for i in 0..=last {
                let ms = i * 1015 / 10;
                let at = start + Duration::from_millis(ms + (i * 17) % 30);
                let mut events = Vec::new();
                let batch = if mode >= 4 {
                    // Same protected, fragmented wire. Pause at halfway for
                    // eight seconds, then continue or blur before resuming.
                    match i {
                        0..=29 => crate::arm::demo_tilt(start, i, 0, i as i64 - 10, 40, 93.04),
                        30..=109 => crate::arm::demo_tilt(start, i, 0, 40, 40, 46.52),
                        110..=135 => crate::arm::demo_tilt(start, i, 0, i as i64 - 90, 40, 93.04),
                        136..=218 => crate::arm::demo_tilt(start, i, 1, i as i64 - 144, 69, 72.),
                        _ => crate::arm::demo_tilt(start, i, 2, i as i64 - 228, 10, 81.),
                    }
                } else if mode == 0 {
                    let step = (i / 82).min(2);
                    let k = i as i64 - [50, 132, 228][step as usize];
                    crate::arm::demo_tilt(start, i, step, k, 10, [93.04, 72., 81.][step as usize])
                } else {
                    crate::arm::demo(start, if i >= 164 { i + 3 } else { i }, 0)
                };
                for slot in if i % 2 == 0 { [71, 32] } else { [32, 71] } {
                    let mut b = vec![slot];
                    let stamp = 1_800_000_000_000 + ms + u64::from(slot == 32 && i % 17 == 0);
                    b.extend_from_slice(&(ms + u64::from(slot) * 1000).to_be_bytes());
                    b.extend_from_slice(&stamp.to_be_bytes());
                    for p in &batch {
                        for value in if slot == 71 { p.acc } else { p.gyro } {
                            b.extend_from_slice(&value.to_le_bytes());
                        }
                    }
                    events.push(packet(1, b));
                }
                if i % 31 == 0 {
                    events.insert(1, unrelated(2));
                }
                let others = deliver(s, events, at);
                assert_eq!(others.len(), usize::from(i % 31 == 0));
                assert!(
                    others
                        .iter()
                        .all(|p| p.sid == 2 && p.result_code() == Some(100000))
                );
                s.drive_motion_at(ctx, true, at);
                ui.motion.wizard.tick(at, Some(91));
                if mode >= 4 && (40..=109).contains(&i) {
                    assert_eq!(ui.arm_status(), "Paused partway");
                    assert!(!ticket.lease.cancelled());
                }
                if i < last || cancel {
                    assert!(!ticket.lease.cancelled(), "{i}: {}", ui.arm_status());
                }
            }
            if cancel {
                ui.window_blur();
                ui.window_blur();
                assert_eq!(
                    ui.arm_stop_source(),
                    Some("The window changed or lost focus.")
                );
            }
            assert!(ticket.lease.cancelled(), "mode {mode}: {}", ui.arm_status());
            assert_eq!(ui.arm_status(), "Stopping both sensors");
            let out = start + Duration::from_millis(last * 1015 / 10 + 50);
            s.drive_motion_at(ctx, false, out);
            assert_stops(s);
            let reply = |ms| out + Duration::from_millis(ms);
            let others = deliver(
                s,
                vec![
                    packet(1, data(32, 26000)),
                    packet(1, data(71, 26000)),
                    unrelated(25),
                    result(20002, 200),
                ],
                reply(24),
            );
            assert_eq!(others.len(), 1);
            ui.motion.wizard.tick(reply(24), Some(91));
            assert_eq!(ui.arm_status(), "Stopping both sensors");
            deliver(s, vec![result(20003, 200)], reply(29));
            let check = reply(29 + 687);
            s.drive_motion_at(ctx, false, check);
            ui.motion.wizard.tick(check, Some(91));
            assert_eq!(ui.arm_status(), "Stopping both sensors");
            if mode == 2 {
                deliver(s, vec![unrelated(2), packet(1, data(71, 26102))], check);
            } else if mode == 3 {
                assert!(s.pump().is_err());
            } else {
                deliver(s, vec![], check);
            }
            ui.motion.wizard.tick(check, Some(91));
            assert_eq!(
                ui.arm_status(),
                match mode {
                    0 | 4 => "Three turns checked",
                    1 | 5 => "Calibration cancelled",
                    _ => "Stop not verified",
                }
            );
            assert_eq!(s.arm.blocked, matches!(mode, 2 | 3));
            if mode == 2 {
                assert_eq!(
                    ui.arm_stop_cause(),
                    Some("Data arrived after Stop acknowledgement.")
                );
            }
            if mode == 3 {
                assert_eq!(
                    ui.arm_stop_cause(),
                    Some("The connection ended before Stop was verified.")
                );
            }
            assert!(ticket.lease.done());
            assert!(!ui.arm_ready_for(91));
            assert_stops(s);
        });
    }
}

#[test]
fn arm_stop_boundary_fragment_must_be_accounted_for_before_success() {
    for mode in 0..3 {
        scenario(false, |s, ctx| {
            let r = open(s, ctx);
            two_acks_and_data(s);
            r.stop();
            s.drive_motion(ctx, false);
            let t = Instant::now();
            let at = t + Duration::from_millis(450);
            s.dispatch_received_at(vec![result(20002, 200), result(20003, 200)], t);
            let partial = if mode == 0 {
                packet(1, data(32, 106))
            } else {
                let b = crate::proto::encrypt_body(
                    &Tlv::new().u32(127, 100000).serialize(),
                    &[0x42; 32],
                    true,
                )
                .unwrap();
                Packet::new(25, 1, &b)
            };
            let b = partial.tlv.as_ref().unwrap().serialize();
            let fragments = crate::proto::serialize_sliced(partial.sid, partial.cid, &b, 64);
            let bytes = fragments.concat();
            let cut = if mode == 0 { fragments[0].len() } else { 3 };
            let packets = s.parser.feed(&bytes[..cut]);
            assert!(packets.is_empty());
            s.dispatch_received_at(packets, at);
            assert_eq!(r.view(at).phase, ArmPhase::Tail);
            let next = if mode == 2 {
                at + Duration::from_millis(260)
            } else {
                at + Duration::from_millis(2)
            };
            let packets = if mode == 2 {
                vec![]
            } else {
                s.parser.feed(&bytes[cut..])
            };
            let others = s.dispatch_received_at(packets, next);
            assert_eq!(others.len(), usize::from(mode == 1));
            let v = r.view(next);
            assert_eq!(
                v.phase,
                if mode == 1 {
                    ArmPhase::Stopped
                } else {
                    ArmPhase::Unverified
                }
            );
            assert_eq!(v.stop_detail.sensors[1].in_tail, u32::from(mode == 0));
            assert_eq!(v.clean_stop, mode == 1);
            if mode == 2 {
                assert!(v.note.contains("incomplete"));
            }
            assert_stops(s);
        })
    }
}

#[test]
fn arm_stop_boundary_lost_frame_does_not_count_as_quiet() {
    for mode in 0..4 {
        scenario(false, |s, ctx| {
            let r = open(s, ctx);
            two_acks_and_data(s);
            r.stop();
            s.drive_motion(ctx, false);
            let t = Instant::now();
            let at = t + Duration::from_millis(450);
            s.dispatch_received_at(vec![result(20002, 200), result(20003, 200)], t);
            let p = packet(1, data(32, 106));
            let mut raw = crate::proto::serialize_unsliced(48, 1, &p.tlv.unwrap().serialize());
            let cut = if mode == 0 { 5 } else { 0 };
            if cut > 0 {
                let half = s.parser.feed(&raw[..cut]);
                s.dispatch_received_at(half, at);
                assert_eq!(r.view(at).phase, ArmPhase::Tail);
            }
            *raw.last_mut().unwrap() ^= 0x40;
            let mut bad = match mode {
                0 | 1 => raw[cut..].to_vec(), // CRC
                2 => vec![0x5a, 0, 0],        // invalid length
                3 => vec![0xf1, 0x04, 0xc0],  // discarded prefix
                _ => unreachable!(),
            };
            let ok = crate::proto::encrypt_body(
                &Tlv::new().u32(127, 100000).serialize(),
                &[0x42; 32],
                true,
            )
            .unwrap();
            let valid = crate::proto::serialize_unsliced(25, 1, &ok);
            if mode != 2 {
                bad.extend_from_slice(&valid);
            }
            let frames = s.parser.feed(&bad);
            let when = if mode == 1 {
                t + Duration::from_millis(50)
            } else {
                at + Duration::from_millis(1)
            };
            let outs = s.dispatch_received_at(frames, when);
            if mode != 2 {
                assert_eq!(outs.len(), 1);
                assert_eq!(outs[0].result_code(), Some(100000));
            }
            if mode == 1 {
                s.dispatch_received_at(vec![], at);
            }
            let v = r.view(at + Duration::from_millis(5));
            assert_eq!(v.phase, ArmPhase::Unverified);
            assert!(s.arm.blocked && !v.clean_stop && v.note.contains("discarded"));
            assert_stops(s);
        })
    }
}
