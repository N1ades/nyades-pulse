//! This page is a foreground viewer, not a sensor preference.
//! Never put this data in Settings, History or the OSC telemetry model.
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

#[derive(Debug, Clone)]
pub struct Request {
    pub session: u64,
    pub serial: u64,
    state: Arc<AtomicU8>,
}
impl Request {
    pub fn new(session: u64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            session,
            serial: NEXT.fetch_add(1, Ordering::Relaxed),
            state: Arc::default(),
        }
    }
    pub(in crate::watch) fn claim(&self) -> bool {
        self.state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn cancel(&self) {
        // The worker is the sole owner after the claim. An unclaimed request
        // is already safe; shutdown need not wait for an unopened stream.
        let _ = self
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |st| match st {
                0 => Some(3), // queued -> closed
                1 => Some(2), // owned -> request cancellation
                _ => None,
            });
    }
    pub fn cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) >= 2
    }
    pub fn done(&self) -> bool {
        self.state.load(Ordering::Acquire) == 3
    }
    pub fn finish(&self) {
        self.state.store(3, Ordering::Release);
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Unavailable,
    Ready,
    Catalogue,
    Starting,
    Live,
    Stopping,
    Tail,
    Stopped,
    Blocked,
    Unverified,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct View {
    pub phase: Phase,
    pub serial: u64,
    pub axes: Option<[i16; 3]>,
    pub rate_tenths: Option<u32>,
    pub count: u64,
    pub note: &'static str,
}
impl View {
    pub fn can_start(self) -> bool {
        matches!(self.phase, Phase::Ready | Phase::Stopped)
    }
    pub fn active(self) -> bool {
        matches!(
            self.phase,
            Phase::Catalogue | Phase::Starting | Phase::Live | Phase::Stopping | Phase::Tail
        )
    }
}
