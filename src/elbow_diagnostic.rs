//! Optional local diagnostics only. No path from this module writes a pose,
//! starts a watch stream, or opens SteamVR. The production flag is off.
#![cfg_attr(test, allow(dead_code))]

use crate::elbow::temporal::{Diagnostic, ViewState};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use wire::{Hand, Observation, Quality, Report};

#[path = "elbow_diagnostic/provision.rs"]
mod provision;
#[path = "elbow_diagnostic/windows.rs"]
mod windows;
#[path = "elbow_diagnostic/wire.rs"]
mod wire;

fn project(d: Diagnostic) -> Observation {
    let h = d.views[2];
    let quality = match h.state {
        ViewState::Unavailable | ViewState::NeedsWaist | ViewState::NoD3 => Quality::Missing,
        ViewState::Stale => Quality::Stale,
        ViewState::Ambiguous => Quality::Ambiguous,
        ViewState::Constrained | ViewState::Inferred => Quality::Candidate,
    };
    Observation {
        hand: if d.side { Hand::Left } else { Hand::Right },
        epoch: d.epoch,
        optical: d.pose.map(|p| (p.at, p.epoch)),
        watch: d.d3_at,
        oldest: h.oldest,
        quality,
    }
}

const CAPTURE_LIFE: Duration = Duration::from_millis(80);
const POLL: Duration = Duration::from_millis(25);
const PIPE_TIMEOUT_MS: u32 = 180;

#[derive(Clone, Copy)]
struct Sample {
    rev: u64,
    at: Instant,
    tick: u64,
    data: Option<Observation>,
}
struct Mailbox {
    issued: AtomicU64,
    last: Mutex<Option<Sample>>,
}
impl Mailbox {
    fn new() -> Self {
        Self {
            issued: AtomicU64::new(0),
            last: Mutex::new(None),
        }
    }
    fn update(&self, data: Option<Observation>, at: Instant, tick: u64) {
        // Revoke the previous ticket even if the worker has the short-lived
        // slot lock. There's no queue into which a late frame can be inserted.
        let Ok(rev) = self
            .issued
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
        else {
            return;
        };
        if let Ok(mut slot) = self.last.try_lock() {
            *slot = Some(Sample {
                rev: rev + 1,
                at,
                tick,
                data,
            });
        }
    }
    fn revoke(&self) {
        let _ = self
            .issued
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1));
    }
    fn latest(&self) -> Option<Sample> {
        let s = (*self.last.lock().ok()?)?;
        self.current(s).then_some(s)
    }
    fn current(&self, s: Sample) -> bool {
        self.issued.load(Ordering::Acquire) == s.rev
    }
}
static BROKER: OnceLock<Option<Broker>> = OnceLock::new();
struct Broker {
    box_: Arc<Mailbox>,
    clock: windows::Qpc,
}

#[cfg(test)]
pub(crate) fn offer(_: Option<Diagnostic>) {}
#[cfg(not(test))]
pub(crate) fn offer(input: Option<Diagnostic>) {
    // Do not touch the user's config, crypto store, IPC or watch when off.
    if !crate::Launch::current().is_ok_and(|v| v.elbow_diagnostic) {
        return;
    }
    if input.is_none() && BROKER.get().is_none() {
        return;
    }
    let Some(b) = BROKER.get_or_init(Broker::start) else {
        return;
    };
    let now = Instant::now();
    if let Some(tick) = b.clock.now() {
        b.box_.update(input.map(project), now, tick);
    } else {
        b.box_.revoke();
    }
}
impl Broker {
    fn start() -> Option<Self> {
        let clock = windows::Qpc::get()?;
        let box_ = Arc::new(Mailbox::new());
        let feed = Arc::clone(&box_);
        std::thread::Builder::new()
            .name("elbow-diagnostic".to_owned())
            .spawn(move || drive(feed, clock))
            .ok()?;
        Some(Self { box_, clock })
    }
}
struct Connection {
    pipe: windows::Pipe,
    peer: provision::Peer,
    wire: wire::Session,
    last_sent: Instant,
    binding: Option<(Hand, u64)>,
}
impl Connection {
    fn establish(path: &str, p: &provision::Policy, session: u32) -> Option<Self> {
        let pipe = windows::Pipe::open(path)?;
        let peer = p.verify_peer(&pipe, session)?;
        let wire = wire::Session::new(pipe.read::<{ wire::CHALLENGE_BYTES }>(PIPE_TIMEOUT_MS)?)?;
        if !peer.valid(&pipe) {
            return None;
        }
        Some(Self {
            pipe,
            peer,
            wire,
            last_sent: Instant::now(),
            binding: None,
        })
    }
    fn send(&mut self, report: Report, s: Sample, key: &provision::Signer, feed: &Mailbox) -> bool {
        if !feed.current(s) || s.at.elapsed() >= CAPTURE_LIFE || !self.peer.valid(&self.pipe) {
            return false;
        }
        let Some(p) = self.wire.packet(report, s.tick, |bytes| key.sign(bytes)) else {
            return false;
        };
        // Peer or UI source can disappear during CNG. Never retry this nonce,
        // frame or sequence after a timeout or superseding publication.
        if !feed.current(s)
            || s.at.elapsed() >= CAPTURE_LIFE
            || !self.peer.valid(&self.pipe)
            || !self.pipe.write(&p, PIPE_TIMEOUT_MS)
        {
            return false;
        }
        self.last_sent = Instant::now();
        true
    }
}
fn drive(feed: Arc<Mailbox>, clock: windows::Qpc) {
    let Some((policy, signer)) = provision::Policy::approved() else {
        return;
    };
    let Some(id) = windows::session_id(std::process::id()) else {
        return;
    };
    let path = windows::prod_pipe(id);
    let mut last_attempt = 0;
    let mut connected: Option<Connection> = None;
    loop {
        if connected
            .as_ref()
            .is_some_and(|c| c.last_sent.elapsed() >= CAPTURE_LIFE || !c.peer.valid(&c.pipe))
        {
            connected = None
        }
        let snapshot = feed.latest();
        if snapshot.is_none() {
            connected = None
        }
        if let Some(s) = snapshot.filter(|s| s.rev > last_attempt) {
            last_attempt = s.rev;
            let report = wire::observe(s.data, s.at);
            let new_binding = report.binding();
            if connected
                .as_ref()
                .and_then(|c| c.binding)
                .is_some_and(|b| new_binding.is_some_and(|new| new != b))
            {
                // Independent connect, nonce and sequence for every new hand
                // or optical epoch; never carry a prior connection across it.
                connected = None;
            }
            if !report.is_stop() && s.at.elapsed() < CAPTURE_LIFE && connected.is_none() {
                connected = Connection::establish(&path, &policy, id);
            }
            if let Some(c) = connected.as_mut() {
                if !c.send(report, s, &signer, &feed) || report.is_stop() {
                    connected = None
                } else if new_binding.is_some() {
                    c.binding = new_binding;
                }
            }
        }
        // If a discontinuity invalidated the active channel and no later UI
        // message arrived, a closed pipe is an explicit terminal event.
        if clock.now().is_none() {
            return;
        }
        std::thread::park_timeout(POLL);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn superseding_or_contended_observations_retire_old_ticket() {
        let m = Mailbox::new();
        let now = Instant::now();
        m.update(None, now, 1);
        let old = m.latest().unwrap();
        assert_eq!(old.tick, 1);
        let lock = m.last.lock().unwrap();
        m.update(None, now, 2);
        assert!(!m.current(old));
        drop(lock);
        assert!(m.latest().is_none());
        m.update(None, now, 3);
        assert_eq!(m.latest().unwrap().tick, 3);
    }
    #[test]
    fn feature_build_has_no_activation_without_the_flag() {
        assert!(
            !crate::Launch::parse(std::iter::empty::<&str>())
                .unwrap()
                .elbow_diagnostic
        );
        assert!(
            crate::Launch::parse(["--elbow-diagnostic-transport"])
                .unwrap()
                .elbow_diagnostic
        );
    }
}
