//! In-memory ownership boundary. No I/O. Only a deliberate runtime request
//! creates a reader. The worker gets a separate, non-reading submission.
use super::acc_api::Request;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) const MAX_AGE: Duration = Duration::from_millis(250);
pub(crate) const MAX_QUEUED: usize = 64;

/// A local sequence is not a radio packet counter. Check the duration of
/// *both* batch streams independently. The midpoint between one and two
/// observed periods is ambiguous: stop instead of integrating across it.
/// No frequency or timestamp phase is assumed. The first interval can
/// itself be the long one, so retain both extremes.
#[derive(Default)]
pub(crate) struct Cadence {
    last: Option<[u64; 2]>,
    bounds: [Option<(u64, u64)>; 2],
}
impl Cadence {
    pub(crate) fn accept(&mut self, utc: [u64; 2]) -> bool {
        let Some(old) = self.last.replace(utc) else {
            return true;
        };
        for i in 0..2 {
            let Some(dt) = utc[i].checked_sub(old[i]) else {
                return false;
            };
            let (low, high) = self.bounds[i].get_or_insert((dt, dt));
            *low = (*low).min(dt);
            *high = (*high).max(dt);
            if 2 * u128::from(*high) >= 3 * u128::from(*low) {
                return false;
            }
        }
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub session: u64,
    pub stream: u64,
    pub sequence: u64,
    pub received: Instant,
    pub tick: u64,
    pub utc_ms: u64,
    pub gyro_tick: u64,
    pub gyro_utc_ms: u64,
    pub batch_index: u16,
    pub batch_count: u16,
    pub acc: [i16; 3],
    pub gyro: [i16; 3],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ArmPhase {
    #[default]
    Queued,
    Catalogue,
    Starting,
    Waiting,
    Streaming,
    Stopping,
    Tail,
    Stopped,
    Unavailable,
    Unverified,
}
/// Observer only: no wire payload, identifiers, wall clocks or sample values.
/// Stored on this request; never used to authorize another operation.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct StopLane {
    pub required: bool,
    pub tried: bool,
    pub written: bool,
    pub code: Option<u16>,
    pub elapsed_ms: u32,
    pub before_ack: u32,
    pub after_ack: u32,
    pub in_tail: u32,
    pub last_after_ms: u32,
    pub duplicates: u16,
    pub late_starts: u16,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct StopDetail {
    /// Index 0 = accelerometer; index 1 = gyroscope.
    pub sensors: [StopLane; 2],
    pub timed_out: bool,
    pub lost: bool,
    pub closed: bool,
    pub issue: &'static str,
    pub trigger: &'static str,
}
impl StopDetail {
    pub fn cause(self) -> &'static str {
        if !self.issue.is_empty() {
            return self.issue;
        }
        if self.lost {
            return "The connection ended before Stop was verified.";
        }
        let missing = self.sensors.map(|s| s.required && s.code.is_none());
        if self.timed_out {
            return match missing {
                [true, true] => "Neither sensor confirmed Stop within 3200 ms.",
                [true, false] => "Accelerometer Stop timed out after 3200 ms.",
                [false, true] => "Gyroscope Stop timed out after 3200 ms.",
                _ => "Stop verification timed out.",
            };
        }
        if self.closed {
            return "Stop acknowledged. No further samples in the quiet window.";
        }
        "Stop has not been verified."
    }
    pub fn lines(self) -> [String; 2] {
        std::array::from_fn(|i| {
            let name = ["ACC", "GYRO"][i];
            let s = self.sensors[i];
            let state = if !s.required {
                "not needed".into()
            } else if !s.tried {
                "not sent".into()
            } else if !s.written {
                "write failed".into()
            } else if let Some(code) = s.code {
                format!("{code} in {} ms", s.elapsed_ms)
            } else if self.timed_out {
                format!("not verified by {} ms", s.elapsed_ms)
            } else {
                format!("sent, reply not verified ({} ms)", s.elapsed_ms)
            };
            let mut line = format!(
                "{name}: {state} | data before/after ACK: {}/{} | tail: {}",
                s.before_ack, s.after_ack, s.in_tail
            );
            if s.after_ack > 0 {
                line.push_str(&format!(" (+{} ms)", s.last_after_ms));
            }
            if s.duplicates > 0 {
                line.push_str(&format!(" | duplicate: {}", s.duplicates));
            }
            if s.late_starts > 0 {
                line.push_str(&format!(" | late Start: {}", s.late_starts));
            }
            line
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ArmView {
    pub session: u64,
    pub stream: u64,
    pub phase: ArmPhase,
    pub pairs: u64,
    pub gaps: u64,
    pub fresh: bool,
    pub start_ack: [bool; 2],
    pub stop_ack: [bool; 2],
    pub stop_detail: StopDetail,
    /// A valid release after a stream fault is not a valid calibration.
    pub clean_stop: bool,
    pub note: &'static str,
}
#[derive(Default)]
struct Shared {
    view: ArmView,
    queue: VecDeque<Pair>,
    last: Option<Instant>,
    #[cfg(feature = "arm-calibration")]
    foreground_until: Option<Instant>,
}
#[derive(Clone)]
pub struct Submission {
    pub(in crate::watch) lease: Request,
    state: Arc<Mutex<Shared>>,
}
impl std::fmt::Debug for Submission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Arm submission")
    }
}
pub struct ArmRequest(Submission);
impl ArmRequest {
    pub(in crate::watch) fn new(session: u64) -> Self {
        let lease = Request::new(session);
        let view = ArmView {
            session,
            stream: lease.serial,
            ..Default::default()
        };
        Self(Submission {
            lease,
            state: Arc::new(Mutex::new(Shared {
                view,
                ..Default::default()
            })),
        })
    }
    pub(in crate::watch) fn submit(&self) -> Submission {
        self.0.clone()
    }

    pub fn view(&self, now: Instant) -> ArmView {
        let mut data = self.0.shared();
        data.expire(now);
        let mut v = data.view;
        if self.0.lease.done() && v.phase == ArmPhase::Queued {
            v.phase = ArmPhase::Unavailable;
            v.note = "The arm request did not start.";
        } else if self.0.lease.cancelled()
            && matches!(
                v.phase,
                ArmPhase::Catalogue | ArmPhase::Starting | ArmPhase::Waiting | ArmPhase::Streaming
            )
        {
            v.phase = ArmPhase::Stopping;
            v.note = "Closing the current sensor request.";
        }
        v.fresh = v.phase == ArmPhase::Streaming
            && data
                .last
                .is_some_and(|at| now.checked_duration_since(at).is_some_and(|d| d <= MAX_AGE));
        v
    }
    /// Non-blocking with respect to watch I/O. Only complete batches that
    /// are still fresh are returned. Break continuity on sequence gaps.
    pub fn drain(&self, now: Instant) -> Vec<Pair> {
        let mut data = self.0.shared();
        if self.0.lease.cancelled() || data.view.phase != ArmPhase::Streaming {
            data.clear();
            return Vec::new();
        }
        data.expire(now);
        let n = data.queue.iter().take_while(|r| r.received <= now).count();
        data.queue.drain(..n).collect()
    }
    #[cfg(feature = "arm-calibration")]
    pub(crate) fn mark_foreground(&self, now: Instant) {
        let mut data = self.0.shared();
        if self.0.lease.cancelled() || data.foreground_until.is_some_and(|until| now >= until) {
            self.0.lease.cancel();
            data.clear();
            return;
        }
        // The foreground reads at most 80 ms apart under normal load.
        // Expiry is terminal even if a delayed frame eventually arrives.
        data.foreground_until = Some(now + Duration::from_millis(750));
    }
    pub fn stop(&self) {
        let mut data = self.0.shared();
        self.0.lease.cancel();
        data.clear();
    }
}
impl Drop for ArmRequest {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Shared {
    fn clear(&mut self) {
        self.queue.clear();
        self.last = None;
    }
    fn drop_batch(&mut self) {
        if let Some(first) = self.queue.front() {
            let n = usize::from(first.batch_count).min(self.queue.len());
            self.queue.drain(..n);
            self.view.gaps = self.view.gaps.saturating_add(1);
        }
    }
    fn expire(&mut self, now: Instant) {
        while self
            .queue
            .front()
            .is_some_and(|p| now.saturating_duration_since(p.received) > MAX_AGE)
        {
            self.drop_batch();
        }
    }
}
impl Submission {
    #[cfg(feature = "arm-calibration")]
    pub(in crate::watch) fn expire_foreground(&self, now: Instant) {
        let mut d = self.shared();
        if d.foreground_until.is_some_and(|deadline| now >= deadline) {
            self.lease.cancel();
            d.clear();
        }
    }
    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.state.lock().unwrap_or_else(|poison| {
            self.lease.cancel();
            let mut data = poison.into_inner();
            data.clear();
            data
        })
    }
    #[cfg(test)]
    pub(in crate::watch) fn update(
        &self,
        phase: ArmPhase,
        starts: [bool; 2],
        stops: [bool; 2],
        note: &'static str,
        clean: bool,
    ) {
        self.publish_view(phase, starts, stops, note, clean, StopDetail::default())
    }
    pub(in crate::watch) fn publish_view(
        &self,
        phase: ArmPhase,
        starts: [bool; 2],
        stops: [bool; 2],
        note: &'static str,
        clean: bool,
        detail: StopDetail,
    ) {
        let mut data = self.shared();
        data.view.phase = phase;
        data.view.start_ack = starts;
        data.view.stop_ack = stops;
        data.view.stop_detail = detail;
        data.view.clean_stop = clean && phase == ArmPhase::Stopped;
        data.view.note = note;
        if phase != ArmPhase::Streaming {
            data.clear();
        }
    }
    pub(in crate::watch) fn push(&self, batch: &[Pair]) -> bool {
        let mut data = self.shared();
        let Some(first) = batch.first() else {
            return false;
        };
        if self.lease.cancelled()
            || !matches!(data.view.phase, ArmPhase::Waiting | ArmPhase::Streaming)
            || data.view.start_ack != [true; 2]
            || batch.len() > MAX_QUEUED
            || batch.len() != usize::from(first.batch_count)
            || data.view.pairs.checked_add(1) != Some(first.sequence)
            || first.session != self.lease.session
            || first.stream != self.lease.serial
        {
            data.clear();
            return false;
        }
        data.expire(first.received);
        while data.queue.len() + batch.len() > MAX_QUEUED {
            data.drop_batch();
        }
        data.queue.extend(batch.iter().copied());
        data.view.phase = ArmPhase::Streaming;
        data.last = Some(first.received);
        data.view.pairs = batch.last().map_or(0, |p| p.sequence);
        true
    }
}

#[cfg(all(test, feature = "arm-calibration"))]
pub(crate) mod fixture {
    use super::*;
    pub(crate) struct Feed(Submission);
    pub(crate) fn start(session: u64) -> (ArmRequest, Feed) {
        let req = ArmRequest::new(session);
        let s = req.submit();
        assert!(s.lease.claim());
        s.update(ArmPhase::Waiting, [true; 2], [false; 2], "", false);
        (req, Feed(s))
    }
    impl Feed {
        pub(crate) fn cancelled(&self) -> bool {
            self.0.lease.cancelled()
        }
        pub(crate) fn finish(&self, approved: bool) {
            self.0.update(
                if approved {
                    ArmPhase::Stopped
                } else {
                    ArmPhase::Unverified
                },
                [true; 2],
                [approved; 2],
                "",
                approved,
            );
            self.0.lease.finish();
        }
        pub(crate) fn missed_stop(&self, tail: bool) {
            let acc = StopLane {
                required: true,
                tried: true,
                written: true,
                code: Some(200),
                elapsed_ms: 36,
                before_ack: 1,
                ..Default::default()
            };
            let gyro = StopLane {
                code: tail.then_some(200),
                elapsed_ms: if tail { 15 } else { 3200 },
                after_ack: u32::from(tail),
                in_tail: u32::from(tail),
                last_after_ms: if tail { 90 } else { 0 },
                ..acc
            };
            let d = StopDetail {
                sensors: [acc, gyro],
                timed_out: !tail,
                trigger: "Requested stop.",
                issue: if tail {
                    "Data arrived after Stop acknowledgement."
                } else {
                    ""
                },
                ..Default::default()
            };
            self.0.publish_view(
                ArmPhase::Unverified,
                [true; 2],
                [true, tail],
                d.cause(),
                false,
                d,
            );
            self.0.lease.finish();
        }
        pub(crate) fn fault(&self) {
            self.0.update(
                ArmPhase::Stopped,
                [true; 2],
                [true; 2],
                "Sensor timestamps did not match.",
                false,
            );
            self.0.lease.finish();
        }
        pub(crate) fn push(&self, rows: Vec<Pair>) {
            assert!(self.try_push(rows));
        }
        pub(crate) fn try_push(&self, mut rows: Vec<Pair>) -> bool {
            for p in &mut rows {
                p.session = self.0.lease.session;
                p.stream = self.0.lease.serial;
            }
            self.0.push(&rows)
        }
    }
}
