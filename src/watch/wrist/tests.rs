//! Synthetic scheduler exercising the adapter contract. No OS, database,
//! device transport, user profile, or background task is used here.

use super::{Position, Purpose, Ticket, WristGate};
use Position::{Off, On};
use std::time::{Duration, Instant};

const SESSION: u64 = 991;
const SOURCE: &[u8] = b"com.huawei.BatteryEventMgr";
const OFF: &[u8] =
    br#"{"type":"battery","wearingStatus":"OFF","chargingStatus":"OFF","powerValue":71}"#;
const ON: &[u8] =
    br#"{"type":"battery","wearingStatus":"ON","chargingStatus":"OFF","powerValue":71}"#;

fn tags(raw: &[u8]) -> Vec<(u8, Vec<u8>)> {
    vec![
        (1, vec![2]),
        (2, vec![0, 12]),
        (3, SOURCE.to_vec()),
        (7, raw.to_vec()),
    ]
}
fn evidence(raw: &[u8]) -> Option<Position> {
    super::evidence(0x34, 1, &tags(raw))
}
#[test]
fn strict_wrist_values_require_an_explicit_report() {
    assert_eq!(evidence(OFF), Some(Off));
    assert_eq!(evidence(ON), Some(On));
    assert_eq!(
        evidence(br#"{"type":"battery","wearingStatus":"OFF","chargingStatus":"ON"}"#),
        Some(Off)
    );
    assert_eq!(
        evidence(br#"{"type":"battery","wearingStatus":"ON"}"#),
        Some(On)
    );
    for json in [
        br#"{"type":"battery","chargingStatus":"ON","powerValue":87}"#.as_slice(),
        br#"{"type":"battery","powerValue":0}"#,
        br#"{"type":"battery","wearingStatus":"UNKNOWN"}"#,
        br#"{"type":"battery","wearingStatus":null}"#,
        br#"{"type":"battery","wearingStatus":false}"#,
        br#"{"type":"battery","wearingStatus":0}"#,
        br#"{"type":"battery","wearingStatus":"Off "}"#,
        br#"{"type":"battery","wearingStatus":"ON","chargingStatus":"ON"}"#,
        br#"{"type":"battery","wearingStatus":"ON","chargingStatus":""}"#,
        br#"{"type":"other","wearingStatus":"OFF"}"#,
        br#"{"wearingStatus":"OFF"}"#,
        br#"{"type":"battery","wearingStatus":"OFF","wearingStatus":"ON"}"#,
        br#"{"type":"battery","wearingStatus":"ON","wearing\u0053tatus":"OFF"}"#,
        br#"{"type":"battery","event":{"wearingStatus":"OFF"}}"#,
        br#"{"type":"battery","reason":"wearingStatus","next":"OFF"}"#,
        br#"{"type":"battery","wearingStatus":"OFF""#,
        br#"{"type":"battery","wearingStatus":"OFF"}{}"#,
        b"\xff",
    ] {
        assert_eq!(
            evidence(json),
            None,
            "malformed or non-wear battery message"
        );
    }
}

#[test]
fn no_other_service_no_nested_or_duplicated_fields() {
    let f = tags(OFF);
    for (s, c) in [
        (0x01, 8),
        (0x07, 0x0b),
        (0x19, 3),
        (0x19, 5),
        (0x34, 2),
        (2, 1),
    ] {
        assert_eq!(super::evidence(s, c, &f), None);
    }
    for i in [0, 2, 3] {
        let mut dup = f.clone();
        dup.push(dup[i].clone());
        assert_eq!(super::evidence(0x34, 1, &dup), None);
        let mut absent = f.clone();
        absent.remove(i);
        assert_eq!(super::evidence(0x34, 1, &absent), None);
    }
    for src in [
        b"Other.BatteryEventMgr".as_slice(),
        b"com.huawei.BatteryEventMgr.fake",
        b"com.huawei.BatteryEventMgr\0",
        b"com.huawei.NotificationAppIcon",
    ] {
        let mut foreign = f.clone();
        foreign[2].1 = src.to_vec();
        assert_eq!(super::evidence(0x34, 1, &foreign), None);
    }
    for wrong in [0, 1, 3, 4, 0xff] {
        let mut x = f.clone();
        x[0].1 = vec![wrong];
        assert_eq!(super::evidence(0x34, 1, &x), None);
    }
}

// Only the real Session may own or release a stream. The following
// mock models that existing boundary; it is NOT a second production
// scheduler. A positive ACK below means the existing strict validator
// attested a matching, decrypted 19/01 with an explicit success result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bpm,
    Rr,
    Interval,
}
use Kind::*;
impl Kind {
    fn purpose(self) -> Purpose {
        if self == Interval {
            Purpose::Interval
        } else {
            Purpose::Live
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResultCode {
    Accepted,
    Rejected,
    Missing,
    Timeout,
}
use ResultCode::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Opening(Ticket, Kind),
    Owned(Ticket, Kind),
    Stopping(Kind),
    Unverified,
}
use Phase::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    Start(Kind),
    Stop(Kind),
}
use Wire::*;
struct Worker {
    gate: WristGate,
    generation: u64,
    phase: Phase,
    wire: Vec<Wire>,
    due: Option<Instant>,
    base: Instant,
    busy: bool,
}
impl Worker {
    fn new() -> Self {
        let mut gate = WristGate::default();
        gate.bind(SESSION);
        Self {
            gate,
            generation: SESSION,
            phase: Idle,
            wire: vec![],
            due: None,
            base: Instant::now(),
            busy: false,
        }
    }
    fn at(&self, t: u64) -> Instant {
        self.base + Duration::from_secs(t)
    }
    fn event(&mut self, raw: &[u8], t: u64) {
        self.gate
            .observe(self.generation, evidence(raw), self.at(t));
    }
    fn dispatch(&mut self, old: Ticket, kind: Kind, t: u64) {
        if self.phase != Idle
            || self.busy
            || self.gate.permit(self.generation, kind.purpose()) != Some(old)
        {
            return;
        }
        self.phase = Opening(old, kind);
        self.wire.push(Start(kind));
        if kind == Interval {
            self.due = Some(self.at(t + 60));
        }
    }
    fn start(&mut self, kind: Kind, t: u64) {
        if let Some(ticket) = self.gate.permit(self.generation, kind.purpose()) {
            self.dispatch(ticket, kind, t)
        }
    }
    fn send_stop(&mut self) {
        if let Owned(_, k) = self.phase {
            self.phase = Stopping(k);
            self.wire.push(Stop(k));
        }
    }
    fn settle(&mut self) {
        if let Owned(ticket, _) = self.phase
            && self.gate.should_release(ticket)
        {
            self.send_stop()
        }
    }
    fn tick(&mut self, t: u64) {
        self.settle();
        if let Some(due) = self
            .due
            .and_then(|x| self.gate.interval_due(self.generation, x, 60))
            && self.at(t) >= due
        {
            self.start(Interval, t)
        }
    }
    fn start_result(&mut self, g: u64, result: ResultCode) {
        if self.generation != g {
            return;
        }
        if let Opening(t, k) = self.phase {
            self.phase = match result {
                Accepted => Owned(t, k),
                Rejected => Idle,
                Missing | Timeout => Unverified,
            };
            if result != Accepted {
                self.due = None
            }
            self.settle();
        }
    }
    fn stop_result(&mut self, g: u64, result: ResultCode) {
        if self.generation != g {
            return;
        }
        if let Stopping(_) = self.phase {
            self.phase = if result == Accepted { Idle } else { Unverified }
        }
    }
    fn bind(&mut self, g: u64) {
        self.phase = Idle;
        self.due = None;
        self.generation = g;
        self.gate.bind(g);
    }
}

#[test]
fn idle_report_does_not_open_or_close_or_write_settings() {
    let mut w = Worker::new();
    w.event(OFF, 1);
    for k in [Bpm, Rr, Interval] {
        w.start(k, 2)
    }
    assert!(!w.gate.resume_live(SESSION));
    w.event(br#"{"type":"battery","powerValue":0}"#, 3);
    assert_eq!(w.gate.position(), Some(Off));
    w.event(
        br#"{"type":"battery","wearingStatus":"ON","chargingStatus":"ON"}"#,
        4,
    );
    assert_eq!(w.gate.position(), Some(Off));
    w.event(ON, 5);
    w.tick(120);
    assert!(w.wire.is_empty());
}
#[test]
fn live_and_rr_release_once_only_and_do_not_restart_on_rewear() {
    for k in [Bpm, Rr] {
        let mut w = Worker::new();
        w.start(k, 0);
        w.start_result(SESSION, Accepted);
        w.event(OFF, 1);
        w.event(OFF, 1);
        // Never recurse into another request while handling a packet.
        assert_eq!(w.wire, [Start(k)]);
        w.settle();
        w.settle();
        w.event(OFF, 2);
        w.stop_result(SESSION, Accepted);
        w.start(k, 3);
        w.event(ON, 7);
        w.start(k, 8);
        assert_eq!(w.wire, [Start(k), Stop(k)]);
        assert!(w.gate.manual_live_resume());
        assert!(w.gate.resume_live(SESSION));
        w.start(k, 9);
        assert_eq!(w.wire, [Start(k), Stop(k), Start(k)]);
    }
}
#[test]
fn off_inside_start_before_ack_revokes_even_if_reworn_before_return() {
    for k in [Bpm, Rr, Interval] {
        for result in [Accepted, Rejected, Missing, Timeout] {
            for reworn in [false, true] {
                let mut w = Worker::new();
                w.start(k, 0);
                w.event(OFF, 1);
                w.settle();
                if reworn {
                    w.event(ON, 2)
                }
                assert_eq!(w.wire, [Start(k)]);
                w.start_result(SESSION, result);
                w.start_result(SESSION, result);
                if result == Accepted {
                    assert_eq!(w.wire, [Start(k), Stop(k)])
                } else {
                    assert_eq!(w.wire, [Start(k)])
                }
            }
        }
    }
}
#[test]
fn in_flight_stop_and_unconfirmed_stop_never_trigger_retries_or_reopen() {
    for k in [Bpm, Rr, Interval] {
        for failed in [Missing, Rejected, Timeout] {
            let mut w = Worker::new();
            w.start(k, 0);
            w.start_result(SESSION, Accepted);
            w.send_stop();
            w.event(OFF, 1);
            w.settle();
            w.stop_result(SESSION, failed);
            w.event(ON, 4);
            w.gate.resume_live(SESSION);
            for i in [9, 60, 90, 120, 600] {
                w.tick(i);
                w.start(k, i);
            }
            assert_eq!(w.phase, Unverified);
            assert_eq!(w.wire, [Start(k), Stop(k)]);
        }
    }
}
#[test]
fn interval_waits_for_confirmed_stop_and_original_grid_not_catch_up() {
    for (on, expected) in [(12, 60), (60, 60), (61, 120), (123, 180), (7201, 7260)] {
        let mut w = Worker::new();
        w.start(Interval, 0);
        w.start_result(SESSION, Accepted);
        w.event(OFF, 1);
        w.tick(1);
        w.stop_result(SESSION, Accepted);
        for i in 2..on {
            w.tick(i)
        }
        w.event(ON, on);
        for i in on..expected {
            w.tick(i)
        }
        assert_eq!(w.wire, [Start(Interval), Stop(Interval)]);
        w.tick(expected);
        assert_eq!(w.wire, [Start(Interval), Stop(Interval), Start(Interval)]);
        w.tick(expected);
        assert_eq!(w.wire.len(), 3);
    }
}
#[test]
fn paused_while_sleeping_does_not_resend_stop_or_start_during_busy() {
    let mut w = Worker::new();
    w.start(Interval, 0);
    w.start_result(SESSION, Accepted);
    w.send_stop();
    w.stop_result(SESSION, Accepted);
    w.event(OFF, 10);
    w.tick(60);
    w.event(ON, 65);
    w.tick(66);
    w.busy = true;
    w.tick(120);
    w.tick(121);
    assert_eq!(w.wire, [Start(Interval), Stop(Interval)]);
    w.busy = false;
    w.tick(130);
    assert_eq!(w.wire, [Start(Interval), Stop(Interval), Start(Interval)]);
    assert_eq!(w.due, Some(w.at(190)));
}
#[test]
fn reconnect_revokes_pending_work_and_does_not_inherit_old_off() {
    for k in [Bpm, Rr, Interval] {
        let mut w = Worker::new();
        w.start(k, 0);
        w.event(OFF, 1);
        w.bind(0);
        w.bind(SESSION + 1);
        assert_eq!(w.gate.position(), None);
        assert!(!w.gate.observe(SESSION, Some(Off), w.at(2)));
        assert!(!w.gate.resume_live(SESSION));
        w.start_result(SESSION, Accepted);
        w.stop_result(SESSION, Accepted);
        w.tick(120);
        w.start(Bpm, 121);
        assert_eq!(w.wire, [Start(k)]);
        assert!(w.gate.resume_live(SESSION + 1));
        w.start(Bpm, 122);
        w.start_result(SESSION + 1, Accepted);
        assert!(!w.gate.observe(SESSION, Some(Off), w.at(123)));
        w.settle();
        assert_eq!(w.wire, [Start(k), Start(Bpm)]);
    }
}
#[test]
fn late_queue_token_does_not_cross_removal_or_reconnect() {
    for k in [Bpm, Rr, Interval] {
        let mut w = Worker::new();
        let t = w.gate.permit(SESSION, k.purpose()).unwrap();
        w.event(OFF, 1);
        w.event(ON, 2);
        w.gate.resume_live(SESSION);
        w.dispatch(t, k, 3);
        w.bind(SESSION + 1);
        w.dispatch(t, k, 4);
        assert!(!w.gate.should_release(t));
        assert!(w.wire.is_empty());
    }
}
#[test]
fn missing_fields_history_bpm_zero_and_time_do_not_infer_wrist_state() {
    let mut w = Worker::new();
    w.event(ON, 0);
    w.start(Bpm, 0);
    w.start_result(SESSION, Accepted);
    w.event(br#"{"type":"battery","powerValue":5}"#, 1);
    let fake = tags(OFF);
    for (sid, cid) in [(0x01, 8), (0x07, 0x0b), (0x19, 3), (0x19, 5)] {
        assert!(
            !w.gate
                .observe(SESSION, super::evidence(sid, cid, &fake), w.at(2))
        );
    }
    for i in 0..100 {
        let _ = w.gate.position();
        w.tick(i);
    }
    assert_eq!(w.gate.position(), Some(On));
    assert_eq!(w.wire, [Start(Bpm)]);
}
#[test]
fn fractional_slot_is_skipped_and_overflow_never_becomes_a_due_now() {
    let mut w = Worker::new();
    w.event(OFF, 1);
    let just_after = w.at(60) + Duration::from_nanos(1);
    w.gate.observe(SESSION, Some(On), just_after);
    assert_eq!(w.gate.interval_due(SESSION, w.at(60), 60), Some(w.at(120)));
    assert_eq!(w.gate.interval_due(SESSION, w.at(60), 0), None);
    assert_eq!(w.gate.interval_due(SESSION, w.at(60), u64::MAX), None);
}

#[test]
fn refresh_is_not_reconnect_and_a_stale_on_cannot_resume() {
    let mut w = Worker::new();
    w.event(OFF, 1);
    w.gate.bind(SESSION); // The same Session can replace its UI snapshot.
    assert_eq!(w.gate.position(), Some(Off));
    assert!(!w.gate.observe(SESSION + 1, Some(On), w.at(2)));
    for k in [Bpm, Rr, Interval] {
        w.start(k, 3)
    }
    assert!(w.wire.is_empty());
    assert!(w.gate.manual_live_resume());
    w.bind(0);
    assert!(!w.gate.observe(0, Some(Off), w.at(4)));
    assert!(w.gate.permit(SESSION, Purpose::Live).is_none());
    assert!(w.gate.permit(0, Purpose::Interval).is_none());
}

#[test]
fn removal_at_idle_never_starts_an_interval_before_its_first_slot() {
    let mut w = Worker::new();
    w.busy = true;
    w.due = Some(w.at(3));
    w.tick(3);
    w.event(OFF, 5);
    w.busy = false;
    w.tick(6);
    w.event(ON, 8);
    w.tick(8);
    w.tick(62);
    assert!(w.wire.is_empty());
    w.tick(63);
    assert_eq!(w.wire, [Start(Interval)]);
}

#[test]
fn confirmed_off_releases_the_old_mode_not_a_changed_preference() {
    for k in [Bpm, Rr, Interval] {
        let mut w = Worker::new();
        w.start(k, 0);
        w.start_result(SESSION, Accepted);
        w.event(OFF, 1);
        w.event(ON, 2);
        // A regular preference tick and busy state cannot hand over the lease.
        w.busy = true;
        w.start(if k == Bpm { Rr } else { Bpm }, 2);
        w.settle();
        w.settle();
        assert_eq!(w.wire, [Start(k), Stop(k)]);
        w.stop_result(SESSION, Accepted);
        assert!(w.gate.manual_live_resume());
    }
}
