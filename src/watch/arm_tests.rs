//! Private synthetic frames. No windows, radio, profile, DB or socket.
use super::super::tests::descriptor;
use super::*;
fn list() -> List {
    let mut list = List::default();
    for (slot, kind) in [(7, 1), (32, 4), (43, 5), (71, 3), (90, 6), (91, 8)] {
        list.ingest(&descriptor(slot, kind));
    }
    list
}
fn frame(slot: u8, stamp: u64, n: usize) -> Vec<u8> {
    let mut p = vec![slot];
    p.extend_from_slice(&(stamp + u64::from(slot) * 1000).to_be_bytes());
    p.extend_from_slice(&stamp.to_be_bytes());
    for i in 0..n as i16 {
        let xyz = if slot == 71 {
            [-122 + i, 0, 1000 - i]
        } else {
            [i16::MIN + i, 17, i16::MAX - i]
        };
        for axis in xyz {
            p.extend_from_slice(&axis.to_le_bytes());
        }
    }
    p
}
fn reader() -> (ArmRequest, Submission) {
    let r = ArmRequest::new(901);
    let s = r.submit();
    assert!(s.lease.claim());
    s.update(ArmPhase::Streaming, [true; 2], [false; 2], "", false);
    (r, s)
}
#[test]
fn arm_slots_require_unique_pairs_and_complete_current_catalogue() {
    let l = list();
    assert_eq!(slots(&l), Some([71, 32]));
    for k in 0..8 {
        let mut l = list();
        match k {
            0 => l.rows[0].kind = 3,
            1 => l.rows[0].kind = 4,
            2 => l.rows[1].utc = None,
            3 => l.rows[3].freq = true,
            4 => l.conflict = true,
            5 => l.rows[1].id = 71,
            6 => l.rows[1].res = f64::NAN,
            _ => l.unknown = 1,
        }
        assert!(slots(&l).is_none());
    }
}
#[test]
fn arm_synthetic_18_acc_17_gyro_preserves_common_batch_timestamps_and_observed_skew() {
    let mut j = Join::default();
    let (r, s) = reader();
    let now = Instant::now();
    for i in 0..17u64 {
        let t = now + Duration::from_millis(i * 102);
        let utc = 1_800_000_000_000 + i * 102;
        let delta = u64::from(i == 6);
        let a = frame(71, utc, 10);
        let b = frame(32, utc + delta, 10);
        let (first, second) = if i % 2 == 0 { (&a, &b) } else { (&b, &a) };
        assert!(j.add(&s, [71, 32], first, t));
        assert!(r.drain(t).is_empty());
        let received = t + Duration::from_millis(2);
        assert!(j.add(&s, [71, 32], second, received));
        let out = r.drain(received);
        assert_eq!(out.len(), 10);
        for (k, v) in out.iter().enumerate() {
            assert_eq!(v.sequence, 1 + i * 10 + k as u64);
            assert_eq!((v.session, v.stream), (901, s.lease.serial));
            assert_eq!((v.batch_index, v.batch_count), (k as u16, 10));
            assert_eq!((v.utc_ms, v.gyro_utc_ms), (utc, utc + delta));
            assert_eq!((v.tick, v.gyro_tick), (utc + 71000, utc + delta + 32000));
            assert_eq!(v.received, received);
            assert_eq!(v.acc, [-122 + k as i16, 0, 1000 - k as i16]);
            assert_eq!(v.gyro, [i16::MIN + k as i16, 17, i16::MAX - k as i16]);
        }
        assert!(r.drain(received).is_empty());
    }
    let final_t = now + Duration::from_millis(17 * 102);
    assert!(j.add(&s, [71, 32], &frame(71, 1_800_000_001_734, 10), final_t));
    assert!(r.drain(final_t).is_empty());
    assert_eq!(r.view(final_t).pairs, 170);
}
#[test]
fn arm_stop_drop_and_freshness_clear_cache_before_next_worker_turn() {
    for mode in 0..3 {
        let mut j = Join::default();
        let (r, s) = reader();
        let t = Instant::now();
        for slot in [71, 32] {
            assert!(j.add(&s, [71, 32], &frame(slot, 1000, 10), t));
        }
        assert!(r.view(t).fresh);
        match mode {
            0 => {
                r.stop();
                assert!(!r.view(t).fresh);
                assert!(r.drain(t).is_empty());
            }
            1 => drop(r),
            _ => {
                let late = t + MAX_AGE + Duration::from_millis(1);
                assert!(r.drain(late).is_empty());
                assert!(!r.view(late).fresh);
                continue;
            }
        }
        assert!(s.lease.cancelled());
    }
}
#[test]
fn arm_slow_consumer_never_gets_a_partial_or_old_batch() {
    let mut j = Join::default();
    let (r, s) = reader();
    let t = Instant::now();
    for k in 0..32 {
        for slot in [71, 32] {
            assert!(j.add(&s, [71, 32], &frame(slot, 10 + k * 10, 10), t));
        }
    }
    let out = r.drain(t);
    assert!(out.len() <= MAX_QUEUED && !out.is_empty() && out.len() % 10 == 0);
    assert_eq!(out[0].batch_index, 0);
    assert_eq!(out.last().unwrap().sequence, 320);
    assert!(r.view(t).gaps > 0);
}

fn status(seq: u16, code: u16) -> Vec<u8> {
    format!("\0\x02DMSDP/1.0 {code} Test\r\nCSeq: {seq}\r\n\r\n\0").into_bytes()
}
fn command(e: &mut Engine, at: Instant) -> Vec<u8> {
    let bytes = e.step(at, true).expect("one sensor command").serialize();
    assert!(!e.permits(&[1, 2, 3]));
    assert!(e.permits(&bytes));
    assert!(!e.permits(&bytes));
    Tlv::parse(&bytes).unwrap().get(1).unwrap().to_vec()
}
fn discover() -> (Engine, ArmRequest, Instant) {
    let mut e = Engine::default();
    let r = ArmRequest::new(407);
    let at = Instant::now();
    assert!(e.begin(r.submit(), 20000, at));
    assert_eq!(command(&mut e, at), super::super::SYNC);
    e.sent(true, at);
    for (slot, kind) in [(7, 1), (32, 4), (43, 5), (71, 3), (90, 6), (91, 8)] {
        e.input(2, &descriptor(slot, kind), at);
    }
    assert!(e.step(at + Duration::from_millis(449), true).is_none());
    let t = at + Duration::from_millis(450);
    assert!(e.step(t, false).is_none());
    (e, r, t)
}
fn expect_op(e: &mut Engine, at: Instant, op: usize, ok: bool) {
    let slot = [71, 32, 32, 71][op];
    assert_eq!(
        command(e, at),
        super::super::method(slot, op < 2, 20000 + op as u16)
    );
    e.sent(ok, at);
}
fn launched() -> (Engine, ArmRequest, Instant) {
    let (mut e, r, t) = discover();
    expect_op(&mut e, t, 0, true);
    expect_op(&mut e, t, 1, true);
    assert!(e.step(t, true).is_none());
    (e, r, t)
}
fn live() -> (Engine, ArmRequest, Instant) {
    let (mut e, r, t) = launched();
    e.input(2, &status(20001, 200), t);
    for slot in [71, 32] {
        e.input(1, &frame(slot, 10, 10), t);
    }
    assert!(r.drain(t).is_empty());
    e.input(2, &status(20000, 200), t);
    assert_eq!(r.view(t).phase, ArmPhase::Waiting);
    for slot in [71, 32] {
        e.input(1, &frame(slot, 112, 10), t);
    }
    assert_eq!(r.view(t).phase, ArmPhase::Streaming);
    assert_eq!(r.view(t).pairs, 10);
    (e, r, t)
}
fn close(e: &mut Engine, t: Instant) {
    expect_op(e, t, 2, true);
    expect_op(e, t, 3, true);
    assert!(e.step(t, true).is_none());
}
#[test]
fn arm_publishes_only_after_both_start_results_and_forgets_all_before_both_stops() {
    let (mut e, r, t) = live();
    r.stop();
    assert!(r.drain(t).is_empty());
    close(&mut e, t);
    e.input(2, &status(20001, 200), t); // late GYRO Start is never a Stop
    e.input(2, &status(20003, 200), t);
    assert_eq!(r.view(t).stop_ack, [true, false]);
    assert!(e.step(t, true).is_none());
    e.input(2, &status(20002, 200), t);
    assert_eq!(r.view(t).phase, ArmPhase::Tail);
    assert!(e.step(t + Duration::from_millis(449), true).is_none());
    assert!(e.active());
    e.end_read(t + Duration::from_millis(450), true, false);
    assert!(e.step(t + Duration::from_millis(450), true).is_none());
    assert_eq!(r.view(t).phase, ArmPhase::Stopped);
    assert!(!e.active());
}
#[test]
fn arm_late_missing_bad_or_crossed_start_ack_never_publishes_and_stops_both() {
    for mode in 0..7 {
        let (mut e, r, t) = launched();
        e.input(2, &status(20000, 200), t);
        let at = t + Duration::from_millis(if mode < 2 { 1051 } else { 1 });
        match mode {
            0 => {}
            1 => e.input(2, &status(20001, 200), at),
            2 => e.input(2, &status(20001, 503), at),
            3 => e.input(2, &status(20000, 200), at),
            4 => e.input(
                2,
                b"\0\x02DMSDP/1.0 200 OK\r\nDataSessionID: 71\r\nCSeq: 20001\r\n\r\n\0",
                at,
            ),
            5 => e.input(
                2,
                b"\0\x02DMSDP/1.0 200 OK\r\nCSeq: 20001\r\nCSeq: 20000\r\n\r\n\0",
                at,
            ),
            _ => e.input(2, &status(20002, 200), at),
        }
        for slot in [71, 32] {
            e.input(1, &frame(slot, 10, 10), at);
        }
        assert!(r.drain(at).is_empty());
        close(&mut e, at);
        e.input(2, &status(20002, 200), at);
        e.step(at + Duration::from_millis(3201), true);
        assert_eq!(r.view(at).phase, ArmPhase::Unverified);
        assert!(!e.active() && r.drain(at).is_empty());
    }
}
#[test]
fn arm_failed_second_enable_and_failed_first_stop_still_attempt_acc_stop_once() {
    let (mut e, r, t) = discover();
    expect_op(&mut e, t, 0, true);
    expect_op(&mut e, t, 1, false);
    expect_op(&mut e, t, 2, false);
    expect_op(&mut e, t, 3, true);
    e.input(2, &status(20003, 200), t);
    e.step(t + Duration::from_secs(4), true);
    assert_eq!(r.view(t).phase, ArmPhase::Unverified);
    for _ in 0..3 {
        assert!(e.step(t, true).is_none());
    }
}
#[test]
fn arm_cancel_between_enables_only_releases_the_single_touched_slot() {
    let (mut e, r, t) = discover();
    expect_op(&mut e, t, 0, true);
    r.stop();
    expect_op(&mut e, t, 3, true);
    assert!(e.step(t, true).is_none());
    assert!(r.drain(t).is_empty());
}
#[test]
fn arm_no_output_after_disconnect_bad_frame_one_sided_stream_or_late_data() {
    for mode in 0..7 {
        let (mut e, r, t) = live();
        let at = t + Duration::from_millis(1);
        match mode {
            0 => {
                e.disconnected();
                assert_eq!(r.view(at).phase, ArmPhase::Unverified);
                assert!(r.drain(at).is_empty());
                continue;
            }
            1 => e.input(1, &frame(71, 112, 10), at),
            2 => {
                e.input(1, &frame(71, 214, 10), at);
                e.input(1, &frame(32, 218, 10), at);
            }
            3 => {
                e.input(1, &frame(71, 214, 10), at);
                e.input(1, &frame(32, 214, 9), at);
            }
            4 => e.input(1, &frame(33, 214, 10), at),
            5 => e.input(1, &[126, 59, 59], at),
            _ => {
                e.input(1, &frame(71, 214, 10), at);
            }
        }
        let closing = if mode == 6 {
            t + Duration::from_millis(300)
        } else {
            at
        };
        close(&mut e, closing);
        assert!(r.drain(closing).is_empty());
        e.input(2, &status(20002, 200), closing);
        e.input(1, &frame(32, 314, 10), closing);
        e.input(2, &status(20003, 200), closing);
        e.end_read(closing + Duration::from_secs(1), true, false);
        e.step(closing + Duration::from_secs(1), true);
        assert_eq!(r.view(closing).phase, ArmPhase::Unverified);
    }
}
#[test]
fn arm_aggregate_accepts_one_unambiguous_delimiter_and_both_sensor_ids_only() {
    let mut combined = vec![0x7e];
    combined.extend(frame(32, 214, 10));
    combined.extend([59, 59]);
    combined.extend(frame(71, 214, 10));
    assert!(records([71, 32], &combined).is_some());
    let (mut e, r, t) = live();
    e.input(1, &combined, t);
    assert_eq!(r.drain(t).len(), 20);
    let mut duplicate = combined.clone();
    duplicate[1] = 71;
    assert!(records([71, 32], &duplicate).is_none());
    combined[23] = 59;
    combined[24] = 59;
    assert!(records([71, 32], &combined).is_none());
}

#[test]
fn arm_sequence_limit_never_wraps_or_reuses_a_command_on_existing_link() {
    let mut m = Motion::default();
    m.supported();
    m.next = 29_996;
    assert_eq!(m.reserve_dual(), Some(29_996));
    assert_eq!(m.reserve_dual(), None);
    assert_eq!(m.next, 30_000);
    m.next = 29_997;
    assert_eq!(m.reserve_dual(), None);
    assert_eq!(m.next, 29_997);
}
#[test]
fn arm_synthetic_long_run_reversed_arrivals_are_bounded_and_continuous() {
    let (r, s) = reader();
    let mut j = Join::default();
    let origin = Instant::now();
    let mut count = 0;
    for k in 0u64..10_000 {
        let t = origin + Duration::from_millis(k * 102);
        let a = frame(71, 1_800_000_000_000 + k * 102, 10);
        let g = frame(32, 1_800_000_000_000 + k * 102 + k % 2, 10);
        for p in if k % 2 == 0 { [&a, &g] } else { [&g, &a] } {
            assert!(j.add(&s, [71, 32], p, t));
        }
        if k % 3 == 2 || k == 9999 {
            let data = r.drain(t);
            assert!(data.len() <= MAX_QUEUED);
            assert_eq!(data.len() % 10, 0);
            for row in data {
                count += 1;
                assert_eq!(row.sequence, count);
                assert_eq!(u64::from(row.batch_index), (count - 1) % 10);
                assert_eq!(row.batch_count, 10);
                assert!(row.utc_ms.abs_diff(row.gyro_utc_ms) <= 1);
            }
        }
        assert!(j.pending.iter().all(VecDeque::is_empty));
    }
    assert_eq!(count, 100_000);
    assert_eq!(r.view(origin + Duration::from_millis(10_000 * 102)).gaps, 0);
}

#[test]
fn arm_unwritten_enable_does_not_authorize_gyro_stop_and_partial_breaks_the_channel() {
    let (mut e, r, t) = discover();
    expect_op(&mut e, t, 0, true);
    let _ = command(&mut e, t);
    assert!(e.write_outcome(Ok(false)).is_err()); // no GYRO bytes accepted
    assert!(!e.torn());
    e.sent(false, t);
    expect_op(&mut e, t, 3, true); // ACC only
    assert!(e.step(t, true).is_none());
    e.input(2, &status(20003, 200), t);
    e.end_read(t + Duration::from_secs(1), true, false);
    e.step(t + Duration::from_secs(1), true);
    assert_eq!(r.view(t).phase, ArmPhase::Stopped);
    assert_eq!(r.view(t).stop_ack, [true, false]);
    let (mut e, r, t) = discover();
    let _ = command(&mut e, t);
    assert!(e.write_outcome(Err(())).is_err());
    e.sent(false, t);
    assert!(e.torn());
    e.disconnected(); // the dispatcher may not start a new frame
    assert!(e.step(t, true).is_none());
    assert_eq!(r.view(t).phase, ArmPhase::Unverified);
}

#[cfg(feature = "arm-calibration")]
#[test]
fn arm_calibration_never_keeps_running_after_viewer_stops_pumping_even_with_fresh_data() {
    let (mut e, r, t) = live();
    r.mark_foreground(t);
    for i in 1u64..=11 {
        let now = t + Duration::from_millis(i * 100);
        for id in [71, 32] {
            e.input(1, &frame(id, 112 + 100 * i, 10), now);
        }
        if i == 4 {
            r.mark_foreground(now);
        }
        if i == 9 {
            assert!(r.view(now).fresh);
        }
    }
    let at = t + Duration::from_millis(1200);
    r.mark_foreground(at); // a stale UI ping must not extend an expired lease
    close(&mut e, at);
    assert!(r.drain(at).is_empty());
}

#[cfg(feature = "arm-calibration")]
#[test]
fn arm_calibration_worker_closes_without_any_more_foreground_pings() {
    let (mut e, r, t) = live();
    r.mark_foreground(t);
    for i in 1u64..=8 {
        for id in [71, 32] {
            e.input(
                1,
                &frame(id, 112 + 100 * i, 10),
                t + Duration::from_millis(i * 100),
            );
        }
    }
    assert!(r.drain(t + Duration::from_millis(800)).is_empty());
    close(&mut e, t + Duration::from_millis(800));
}

#[test]
fn arm_cadence_detects_both_slots_lost_before_or_after_lock() {
    for gap in [1u64, 8, 14] {
        let mut j = Join::default();
        let (r, s) = reader();
        let t = Instant::now();
        let mut rejected = false;
        for i in 0..17 {
            if i == gap {
                continue;
            }
            let at = t + Duration::from_millis(i * 100);
            let mut ok = true;
            for k in [32, 71] {
                ok &= j.add(&s, [71, 32], &frame(k, 5000 + i * 100, 10), at);
            }
            if !ok {
                rejected = true;
                break;
            }
            r.drain(at);
        }
        assert!(rejected);
    }
}
#[test]
fn arm_cadence_late_stop_dispatch_gets_its_full_ack_window() {
    let (mut e, r, t) = live();
    r.stop();
    e.input(1, &frame(71, 214, 10), t);
    // Simulate cancellation noticed before a blocked operation yields the link.
    let at = t + Duration::from_secs(5);
    close(&mut e, at);
    assert_eq!(r.view(at).phase, ArmPhase::Stopping);
    let stamp = at + Duration::from_millis(3100);
    e.input(2, &status(20002, 200), stamp);
    e.input(2, &status(20003, 200), stamp);
    e.end_read(stamp + Duration::from_millis(500), true, false);
    e.step(stamp + Duration::from_millis(500), false);
    assert_eq!(r.view(stamp).phase, ArmPhase::Stopped);
}

#[test]
fn arm_clock_wire_rejects_bad_pairs_by_specific_reason_while_host_times_may_coincide() {
    let now = Instant::now();
    for (mode, reason) in ["T01", "T02", "B06", "U02", "U08", "U09", "H06", "U07", "OK"]
        .into_iter()
        .enumerate()
    {
        let mut j = Join::default();
        let (_r, s) = reader();
        let both = |a: &[u8], g: &[u8], j: &mut Join| j.merge(&s, [Some(a), Some(g)], now);
        both(&frame(71, 1000, 10), &frame(32, 1001, 10), &mut j).unwrap();
        both(&frame(71, 1101, 10), &frame(32, 1102, 10), &mut j).unwrap();
        let mut a = frame(71, 1203, 10);
        let mut g = frame(32, 1203, 10);
        let mut delayed = false;
        match mode {
            0 => a[1..9].copy_from_slice(&72101u64.to_be_bytes()),
            1 => g[1..9].copy_from_slice(&33101u64.to_be_bytes()),
            2 => g = frame(32, 1203, 9),
            3 => g = frame(32, 1205, 10),
            4 => a[9..17].copy_from_slice(&1103u64.to_be_bytes()),
            5 => g[9..17].copy_from_slice(&1104u64.to_be_bytes()),
            6 => delayed = true,
            7 => {
                a = frame(71, 1304, 10);
                g = frame(32, 1304, 10);
            }
            _ => {}
        }
        let r = if delayed {
            j.merge(&s, [Some(&a), None], now).unwrap();
            j.merge(
                &s,
                [None, Some(&g)],
                now + MAX_AGE + Duration::from_millis(1),
            )
        } else {
            both(&a, &g, &mut j)
        };
        if mode == 8 {
            assert!(r.is_ok());
        } else {
            assert!(r.unwrap_err().starts_with(reason), "{mode}");
        }
    }
}

#[test]
fn arm_stop_report_does_not_conflate_missing_and_declined() {
    let mut notes = Vec::new();
    for missing in [true, false] {
        let (mut e, r, t) = live();
        r.stop();
        close(&mut e, t);
        e.input(2, &status(20003, 200), t);
        if !missing {
            e.input(2, &status(20002, 503), t);
        }
        e.step(t + STOP_BUDGET, false);
        let v = r.view(t + STOP_BUDGET);
        assert!(e.blocked && v.phase == ArmPhase::Unverified);
        notes.push(v.note);
    }
    assert_ne!(
        notes[0], notes[1],
        "a negative reply must not be reported as a timeout"
    );
}

#[test]
fn arm_stop_report_does_not_conflate_duplicate_and_tail_data() {
    let mut notes = Vec::new();
    for packet in [false, true] {
        let (mut e, r, t) = live();
        r.stop();
        close(&mut e, t);
        e.input(2, &status(20003, 200), t);
        e.input(2, &status(20002, 200), t);
        if packet {
            e.input(1, &frame(71, 214, 10), t);
        } else {
            e.input(2, &status(20002, 200), t);
        }
        e.end_read(t + QUIET, true, false);
        e.step(t + QUIET, false);
        let v = r.view(t + QUIET);
        assert!(e.blocked && v.phase == ArmPhase::Unverified);
        notes.push(v.note);
    }
    assert_ne!(notes[0], notes[1], "a duplicate is not a data frame");
}

#[test]
fn arm_stop_report_is_observational_for_order_cancel_and_timing() {
    for mode in 0..15 {
        let (mut e, r, t) = live();
        let at = |ms| t + Duration::from_millis(ms);
        r.stop();
        r.stop(); // repeated focus and window signals cannot send a third command
        close(&mut e, t);
        e.input(1, &frame(71, 214, 10), at(4));
        e.input(1, &frame(32, 215, 10), at(4));
        e.input(2, &status(20000, 200), at(8)); // late Start is not Stop
        e.input(2, &status(20002, 200), at(12));
        let phase = r.view(at(12));
        assert_eq!(phase.phase, ArmPhase::Stopping);
        assert_eq!(phase.stop_ack, [false, true]);
        assert!(!phase.fresh && r.drain(at(12)).is_empty());
        match mode {
            0 => e.input(1, &frame(71, 316, 10), at(16)), // pending ACC only
            1 => e.input(1, &frame(32, 316, 10), at(16)), // after own ACK, before both
            2 => e.input(2, &status(20002, 200), at(16)),
            3 => e.input(2, &status(20100, 200), at(16)),
            4 => e.input(2, &status(20003, 403), at(16)),
            5 => e.disconnected(),
            6 => e.input(2, b"bad envelope", at(16)),
            7 => e.input(
                2,
                b"\x00\x02DMSDP/1.0 200 OK\r\nCSeq: 20003\r\nDataSessionID: 32\r\n\r\n",
                at(16),
            ),
            8 => e.invalid(at(16), "Could not verify the protected sensor reply."),
            9 => e.input(1, &frame(90, 316, 10), at(16)),
            10 => e.input(2, &status(20003, 200), at(3200)), // deadline, cannot verify
            11 => e.input(2, &status(20003, 200), at(3199)), // just before
            12..=14 => (),
            _ => unreachable!(),
        }
        if !matches!(mode, 4 | 5 | 10 | 11 | 14) {
            e.input(2, &status(20003, 200), at(24));
        }
        if mode == 12 {
            e.input(1, &frame(71, 317, 10), at(28));
        }
        if mode == 13 {
            e.input(1, &frame(32, 317, 10), at(28));
        }
        e.end_read(at(4000), true, false);
        assert!(e.step(at(4000), false).is_none());
        let v = r.view(at(4000));
        let d = v.stop_detail;
        assert!(!v.fresh);
        assert!(r.drain(at(4000)).is_empty());
        assert_eq!(v.phase == ArmPhase::Stopped, matches!(mode, 0 | 11));
        assert_eq!(d.closed, matches!(mode, 0 | 11));
        assert_eq!(e.blocked, !d.closed);
        assert_eq!(d.sensors[0].before_ack, if mode == 0 { 2 } else { 1 });
        assert_eq!(d.sensors[1].before_ack, 1);
        assert_eq!(d.sensors[0].late_starts, 1);
        assert_eq!(d.sensors[1].elapsed_ms, 12);
        assert_eq!(d.sensors[0].after_ack, u32::from(mode == 12));
        assert_eq!(d.sensors[1].after_ack, u32::from(matches!(mode, 1 | 13)));
        assert_eq!(d.sensors[1].in_tail, u32::from(mode == 13));
        assert_eq!(d.sensors[0].in_tail, u32::from(mode == 12));
        assert_eq!(d.sensors[1].duplicates, u16::from(mode == 2));
        assert_eq!(d.lost, mode == 5);
        assert_eq!(d.timed_out, matches!(mode, 4 | 10 | 14));
        match mode {
            1 => assert_eq!(d.sensors[1].last_after_ms, 4),
            2 => assert!(d.cause().contains("Repeated Stop")),
            3 => assert!(d.cause().contains("sequence")),
            4 => assert!(d.cause().contains("declined") && d.sensors[0].code == Some(403)),
            5 => assert!(d.cause().contains("connection")),
            6 => assert!(d.cause().contains("Unreadable")),
            7 => assert!(d.cause().contains("did not match the sensor")),
            8 => assert!(d.cause().contains("protected")),
            9 => assert!(d.cause().contains("Unrecognized")),
            10 | 14 => assert!(d.cause().contains("Accelerometer Stop timed out")),
            11 => assert_eq!(d.sensors[0].elapsed_ms, 3199),
            12 => assert_eq!(d.sensors[0].last_after_ms, 4),
            13 => assert_eq!(d.sensors[1].last_after_ms, 16),
            _ => (),
        }
        let text = d.lines().join(" ");
        for forbidden in [
            "20000", "20002", "20003", "session", "slot", "DMSDP", "CSeq",
        ] {
            assert!(!text.contains(forbidden));
        }
        assert!(!e.active());
        assert!(e.step(at(8000), true).is_none());
    }
}

#[test]
fn arm_stop_report_does_not_invent_release_for_untouched_sensor() {
    let (mut e, r, t) = discover();
    expect_op(&mut e, t, 0, true);
    r.stop();
    expect_op(&mut e, t, 3, true);
    e.input(2, &status(20003, 200), t);
    e.end_read(t + QUIET, true, false);
    e.step(t + QUIET, true);
    let v = r.view(t + QUIET);
    assert_eq!(v.stop_ack, [true, false]);
    assert!(v.stop_detail.closed);
    assert_eq!(v.stop_detail.sensors[0].code, Some(200));
    assert_eq!(v.stop_detail.sensors[1], Default::default());
}

// Boundary of the post-ACK window. A clock tick before the receive
// dispatch is not proof that the corresponding read was quiet.
fn quiet_edge() -> (Engine, ArmRequest, Instant) {
    let (mut e, r, t) = live();
    r.stop();
    close(&mut e, t);
    e.input(2, &status(20002, 200), t);
    e.input(2, &status(20003, 200), t);
    assert_eq!(r.view(t).phase, ArmPhase::Tail);
    (e, r, t + QUIET)
}

#[test]
fn arm_stop_boundary_late_data_is_not_a_clean_stop() {
    for late in [0, 237] {
        let (mut e, r, t) = quiet_edge();
        let at = t + Duration::from_millis(late);
        e.input(1, &frame(32, 215, 10), at);
        e.end_read(at, true, false);
        assert!(e.step(at, false).is_none());
        let v = r.view(at);
        assert_eq!(v.phase, ArmPhase::Unverified);
        assert_eq!(v.stop_detail.sensors[1].in_tail, 1);
        assert!(e.blocked && !v.clean_stop && !v.stop_detail.closed);
        assert_eq!(v.stop_ack, [true, true]);
    }
}

#[test]
fn arm_stop_boundary_read_error_is_not_a_clean_stop() {
    let (mut e, r, at) = quiet_edge();
    // Exactly the order used by arm_on_read_error: cancel, flush, disconnect.
    e.cancel();
    assert!(e.step(at, false).is_none());
    e.disconnected();
    let v = r.view(at);
    assert_eq!(v.phase, ArmPhase::Unverified);
    assert!(e.blocked && v.stop_detail.lost && !v.clean_stop);
    assert_eq!(v.stop_ack, [true, true]);
}

#[test]
fn arm_stop_boundary_quiet_read_is_clean() {
    let (mut e, r, at) = quiet_edge();
    assert!(e.step(at, true).is_none());
    assert_eq!(r.view(at).phase, ArmPhase::Tail);
    e.end_read(at, true, false);
    let v = r.view(at);
    assert_eq!(v.phase, ArmPhase::Stopped);
    assert!(v.stop_detail.closed && v.clean_stop && !e.blocked);
}

/// Test-only physical-wire replay. Drives catalogue, both guarded writes,
/// reversed ACK order, complete dynamic-slot packets and the quiet tail through
/// the actual subscription engine. Does not instantiate a transport.
#[cfg(feature = "arm-calibration")]
pub(crate) struct AutoReplay(Engine);
#[cfg(feature = "arm-calibration")]
impl AutoReplay {
    pub(crate) fn begin(s: u64, t: Instant) -> (Self, ArmRequest) {
        let r = ArmRequest::new(s);
        let mut e = Engine::default();
        assert!(e.begin(r.submit(), 20000, t));
        assert_eq!(command(&mut e, t), super::super::SYNC);
        e.sent(true, t);
        for (slot, kind) in [(7, 1), (32, 4), (43, 5), (71, 3), (90, 6), (91, 8)] {
            e.input(2, &descriptor(slot, kind), t);
        }
        (Self(e), r)
    }
    pub(crate) fn enable(&mut self, now: Instant) {
        expect_op(&mut self.0, now, 0, true);
        expect_op(&mut self.0, now, 1, true);
        self.0.input(2, &status(20001, 200), now);
    }
    pub(crate) fn second_ack(&mut self, now: Instant) {
        self.0.input(2, &status(20000, 200), now);
    }
    pub(crate) fn batch(&mut self, now: Instant, i: u64, n: usize) {
        let base = 1000 + i * 203 / 2;
        for slot in [32, 71] {
            let mut p = frame(slot, base + u64::from(slot == 71 && i % 5 == 1), n);
            let xyz: [i16; 3] = if slot == 71 {
                [2, 1024, 3]
            } else {
                [13, -5, 9]
            };
            for axes in p[17..].chunks_exact_mut(6) {
                for (value, lane) in xyz.iter().zip(axes.chunks_exact_mut(2)) {
                    lane.copy_from_slice(&value.to_le_bytes());
                }
            }
            self.0.input(1, &p, now);
        }
    }
    pub(crate) fn disable(&mut self, t: Instant) {
        close(&mut self.0, t);
        self.0.input(2, &status(20001, 200), t);
        self.0.input(2, &status(20003, 200), t);
    }
    pub(crate) fn acknowledge(&mut self, t: Instant) {
        self.0.input(2, &status(20002, 200), t);
        assert!(self.0.active());
    }
    pub(crate) fn quiet(&mut self, t: Instant, late: bool) {
        if late {
            self.0.input(1, &frame(71, 5000, 10), t);
        }
        self.0.end_read(t, true, false);
        assert!(!self.0.active());
    }
}
