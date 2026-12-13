//! In-memory ownership boundary. No I/O. Only a deliberate runtime request
//! creates a reader. The worker gets a separate, non-reading submission.
use super::acc_api::Request;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) const MAX_AGE: Duration = Duration::from_millis(250);
pub(crate) const MAX_QUEUED: usize = 64;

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
    pub note: &'static str,
}
#[derive(Default)]
struct Shared {
    view: ArmView,
    queue: VecDeque<Pair>,
    last: Option<Instant>,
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
    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.state.lock().unwrap_or_else(|poison| {
            self.lease.cancel();
            let mut data = poison.into_inner();
            data.clear();
            data
        })
    }
    pub(in crate::watch) fn update(
        &self,
        phase: ArmPhase,
        starts: [bool; 2],
        stops: [bool; 2],
        note: &'static str,
    ) {
        let mut data = self.shared();
        data.view.phase = phase;
        data.view.start_ack = starts;
        data.view.stop_ack = stops;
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
