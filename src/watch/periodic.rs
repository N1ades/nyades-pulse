//! One opt-in plan per authorized link. No timer thread, no request backlog.
//! The worker owns both the 19/01 exchange and its release. UI requests can
//! invalidate a plan while the worker is waiting for its reply.
use super::{
    ConnectedWatch, Ctx, HrStreamMode, LiveHrGate, LiveHrRelease, PERIODIC_INTERVALS, Packet,
    PeriodicHr, Session, d3, live,
};
use crate::history::{Batch, Source};
use std::sync::{Mutex, atomic::Ordering};
use std::time::{Duration, Instant};

const REPORT_WINDOW: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Plan {
    session: u64,
    epoch: u64,
    serial: u64,
    interval: Duration,
}

#[derive(Default, Debug)]
pub(super) struct Control {
    slot: Mutex<(u64, Option<Plan>)>,
}

fn available(w: &ConnectedWatch) -> bool {
    w.periodic_supported
        && !w.bg_hr_active
        && !w.live_hr_needs_reconnect
        && matches!(
            w.live_hr_release,
            LiveHrRelease::Idle | LiveHrRelease::Acknowledged
        )
}

impl LiveHrGate {
    /// Caller holds the settings and current watch snapshot locks. The target
    /// must belong to an idle, authorized D3 on the current link.
    pub(crate) fn request_periodic(&self, w: &ConnectedWatch, session: u64, seconds: u64) -> bool {
        if session == 0
            || w.layout_session != session
            || !available(w)
            || w.periodic_hr != PeriodicHr::Off
            || !PERIODIC_INTERVALS.contains(&seconds)
        {
            return false;
        }
        let Ok(mut slot) = self.periodic.slot.lock() else {
            return false;
        };
        let Some(epoch) = self.off_generation() else {
            return false;
        };
        if slot.1.is_some() {
            return false;
        }
        slot.0 = slot.0.wrapping_add(1);
        slot.1 = Some(Plan {
            session,
            epoch,
            serial: slot.0,
            interval: Duration::from_secs(seconds),
        });
        true
    }

    pub(crate) fn stop_periodic(&self, session: u64) {
        if let Ok(mut slot) = self.periodic.slot.lock()
            && slot.1.is_some_and(|p| p.session == session)
        {
            slot.1 = None;
        }
    }

    pub(crate) fn cancel_periodic(&self) {
        if let Ok(mut slot) = self.periodic.slot.lock() {
            slot.1 = None;
        }
    }

    fn desired(&self) -> Option<Plan> {
        self.periodic
            .slot
            .lock()
            .ok()?
            .1
            .filter(|p| Some(p.epoch) == self.off_generation())
    }

    fn discard(&self, plan: Option<Plan>) {
        if let Ok(mut slot) = self.periodic.slot.lock()
            && slot.1 == plan
        {
            slot.1 = None;
        }
    }

    pub(crate) fn admit_periodic(&self, serial: u64, record: impl FnOnce()) {
        // The small non-blocking enqueue completes before a concurrent Stop
        // returns. No sensor commands or database IO under this lock.
        if let Ok(slot) = self.periodic.slot.lock()
            && slot
                .1
                .is_some_and(|p| p.serial == serial && Some(p.epoch) == self.off_generation())
        {
            record();
        }
    }
}

#[derive(Default)]
pub(super) struct Schedule {
    pub(super) phase: PeriodicHr,
    plan: Option<Plan>,
    next_start: Option<Instant>,
    deadline: Option<Instant>,
    requested_at: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Open,
    Release,
    Hold,
    Pass,
}

impl Schedule {
    pub(super) fn seconds(&self) -> u64 {
        self.plan.map_or(0, |p| p.interval.as_secs())
    }

    pub(super) fn in_flight(&self) -> bool {
        matches!(
            self.phase,
            PeriodicHr::Starting | PeriodicHr::Waiting | PeriodicHr::Stopping
        )
    }

    fn decide(&mut self, now: Instant, wanted: Option<Plan>, may_start: bool) -> Action {
        match self.phase {
            PeriodicHr::Paused | PeriodicHr::Starting => return Action::Hold,
            PeriodicHr::Stopping => return Action::Release,
            PeriodicHr::Waiting => {
                if self.plan != wanted || self.deadline.is_none_or(|t| now >= t) {
                    self.phase = PeriodicHr::Stopping;
                    return Action::Release;
                }
                return Action::Hold;
            }
            PeriodicHr::Sleeping if self.plan != wanted => {
                *self = Self::default();
                return Action::Pass;
            }
            PeriodicHr::Off | PeriodicHr::Sleeping => {}
        }
        let Some(plan) = wanted else {
            return Action::Pass;
        };
        if !may_start || self.next_start.is_some_and(|next| now < next) {
            return Action::Hold;
        }
        self.plan = Some(plan);
        self.phase = PeriodicHr::Starting;
        self.next_start = Some(now + plan.interval);
        self.deadline = None;
        Action::Open
    }

    fn opened(&mut self, now: Instant, confirmed: bool, wanted: Option<Plan>) {
        self.phase = if !confirmed {
            PeriodicHr::Paused
        } else if self.plan != wanted {
            PeriodicHr::Stopping
        } else {
            self.deadline = Some(now + REPORT_WINDOW);
            PeriodicHr::Waiting
        };
    }

    fn accept_one(&mut self, now: Instant, wanted: Option<Plan>) -> Option<u64> {
        let plan = self.plan?;
        if self.phase != PeriodicHr::Waiting
            || Some(plan) != wanted
            || self.deadline.is_none_or(|end| now >= end)
        {
            return None;
        }
        self.phase = PeriodicHr::Stopping;
        Some(plan.serial)
    }

    fn released(&mut self, now: Instant, confirmed: bool, wanted: Option<Plan>) {
        self.deadline = None;
        if !confirmed {
            self.phase = PeriodicHr::Paused;
        } else if let Some(plan) = self.plan
            && Some(plan) == wanted
        {
            self.phase = PeriodicHr::Sleeping;
            if self.next_start.is_none_or(|t| now >= t) {
                // A long operation does not authorize an immediate extra request.
                self.next_start = Some(now + plan.interval);
            }
        } else {
            *self = Self::default();
        }
    }
}

impl Session {
    fn wanted_periodic(&self, ctx: &Ctx<'_>) -> Option<Plan> {
        if !self.authenticated_d3_endpoint
            || self.negotiating
            || self.reset_link
            || !self.periodic_supported
            || ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
        {
            return None;
        }
        let w = ctx.snap.link.contact_target().ok()?;
        ctx.live_hr
            .desired()
            .filter(|p| p.session == w.layout_session)
    }

    pub(super) fn receive_periodic(&mut self, packet: &Packet, ctx: &Ctx<'_>) {
        if packet.is_encrypted()
            || d3::check_d3_code(packet).is_err()
            || self.hr_stream.mode() != HrStreamMode::SilentBpm
        {
            return;
        }
        let Some(data) = packet.tlv.as_ref() else {
            return;
        };
        let (readings, bpm) = Batch::reported(
            &self.mac_str,
            data,
            Source::Periodic,
            self.periodic.requested_at,
        );
        if bpm.is_none() {
            return;
        }
        let wanted = self.wanted_periodic(ctx);
        if let Some(serial) = self.periodic.accept_one(Instant::now(), wanted) {
            (ctx.emit)(super::WatchEvent::Periodic { serial, readings });
        }
        // Never nest a 19/01 exchange inside another packet's reply handler.
        // The worker drains this batch, then releases the subscription.
    }

    pub(super) fn finish_periodic(&mut self, ctx: &mut Ctx<'_>) {
        if !self.periodic.in_flight() {
            return;
        }
        self.periodic.phase = PeriodicHr::Stopping;
        let owned = self.hr_stream.mode() == HrStreamMode::SilentBpm;
        if owned {
            self.close_hr_stream(ctx);
        }
        let confirmed = owned && self.hr_stream.release == LiveHrRelease::Acknowledged;
        let wanted = self.wanted_periodic(ctx);
        self.periodic.released(Instant::now(), confirmed, wanted);
        if !confirmed {
            ctx.live_hr.discard(self.periodic.plan);
            ctx.notice("Interval paused. Release not verified. Reconnect before trying again.");
        }
        self.publish_live_state(ctx);
    }

    /// Return true while this session owns the schedule. The automatic live
    /// path must never take ownership of an interval request or retry it.
    pub(super) fn service_periodic(&mut self, ctx: &mut Ctx<'_>, may_start: bool) -> bool {
        let wanted = self.wanted_periodic(ctx);
        let ready = may_start
            && self.hr_stream.mode() == HrStreamMode::Off
            && matches!(
                self.hr_stream.release,
                LiveHrRelease::Idle | LiveHrRelease::Acknowledged
            );
        let old_phase = self.periodic.phase;
        match self.periodic.decide(Instant::now(), wanted, ready) {
            Action::Pass => {
                if old_phase != self.periodic.phase {
                    self.publish_live_state(ctx);
                }
                return false;
            }
            Action::Hold => return true,
            Action::Release => {
                self.finish_periodic(ctx);
                return true;
            }
            Action::Open => {}
        }
        self.hr_ticket = None;
        self.last_hr_beat = None;
        self.last_bpm_03 = None;
        self.publish_live_state(ctx);
        // Re-check the session immediately before send. A cancellation between
        // this check and the reply can release this session's own ACK once.
        if self.wanted_periodic(ctx) != wanted {
            self.periodic = Schedule::default();
            self.publish_live_state(ctx);
            return true;
        }
        self.passive_epoch = None;
        self.periodic.requested_at = u32::try_from(super::unix_secs()).ok();
        let reply = self.request_ok(
            0x19,
            0x01,
            &live::silent_start(),
            false,
            Duration::from_secs(4),
            ctx,
        );
        self.hr_stream
            .start_result(HrStreamMode::SilentBpm, reply.as_ref().ok());
        let confirmed = self.hr_stream.mode() == HrStreamMode::SilentBpm;
        let current = self.wanted_periodic(ctx);
        self.periodic.opened(Instant::now(), confirmed, current);
        if !confirmed {
            ctx.live_hr.discard(wanted);
            ctx.notice("Interval paused. Start not verified. Reconnect before trying again.");
        } else if self.periodic.phase == PeriodicHr::Stopping {
            self.finish_periodic(ctx);
        }
        self.publish_live_state(ctx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PeriodicHr::*;

    fn watch() -> ConnectedWatch {
        ConnectedWatch {
            layout_session: 3,
            periodic_supported: true,
            ..Default::default()
        }
    }

    fn new_plan() -> (LiveHrGate, Schedule, Instant) {
        let control = LiveHrGate::new(false);
        assert!(control.request_periodic(&watch(), 3, 60));
        (control, Schedule::default(), Instant::now())
    }

    #[test]
    fn periodic_requires_explicit_session_and_opt_in() {
        let mut w = watch();
        let gate = LiveHrGate::new(true);
        assert!(!gate.request_periodic(&w, 3, 60));
        gate.set(false);
        assert!(gate.desired().is_none());
        for (session, secs) in [(0, 60), (2, 60), (3, 0), (3, 59), (3, u64::MAX)] {
            assert!(!gate.request_periodic(&w, session, secs));
        }
        w.periodic_supported = false;
        assert!(!gate.request_periodic(&w, 3, 60));
        w.periodic_supported = true;
        w.live_hr_release = LiveHrRelease::Unverified;
        assert!(!gate.request_periodic(&w, 3, 60));
        w.live_hr_release = LiveHrRelease::Acknowledged;
        w.bg_hr_active = true;
        assert!(!gate.request_periodic(&w, 3, 60));
        w.bg_hr_active = false;
        for secs in PERIODIC_INTERVALS {
            assert!(gate.request_periodic(&w, 3, secs));
            assert!(!gate.request_periodic(&w, 3, secs));
            gate.stop_periodic(2);
            assert!(gate.desired().is_some());
            gate.stop_periodic(3);
            assert!(gate.desired().is_none());
        }
    }

    #[test]
    fn periodic_minimum_start_spacing_and_no_extra_reading() {
        let (gate, mut s, t) = new_plan();
        let desired = gate.desired();
        assert_eq!(s.decide(t, desired, false), Action::Hold);
        assert_eq!(s.decide(t, desired, true), Action::Open);
        assert_eq!(s.accept_one(t, desired), None);
        s.opened(t, true, desired);
        assert_eq!(s.phase, Waiting);
        assert!(s.accept_one(t, desired).is_some());
        assert!(s.accept_one(t, desired).is_none());
        assert_eq!(s.decide(t, desired, true), Action::Release);
        s.released(t + Duration::from_secs(8), true, desired);
        assert_eq!(s.phase, Sleeping);
        for n in 9..60 {
            let when = t + Duration::from_secs(n);
            assert_eq!(s.decide(when, desired, true), Action::Hold);
            assert!(s.accept_one(when, desired).is_none());
        }
        assert_eq!(
            s.decide(t + Duration::from_secs(60), desired, true),
            Action::Open
        );
        s.opened(t, true, desired);
        assert_eq!(s.decide(t + REPORT_WINDOW, desired, true), Action::Release);
        assert!(s.accept_one(t + REPORT_WINDOW, desired).is_none());
        s.released(t + Duration::from_secs(400), true, desired);
        assert_eq!(
            s.decide(t + Duration::from_secs(400), desired, true),
            Action::Hold
        );
    }

    #[test]
    fn periodic_unknown_start_or_stop_never_retries() {
        for start_confirmed in [false, true] {
            let (gate, mut s, t) = new_plan();
            let desired = gate.desired();
            assert_eq!(s.decide(t, desired, true), Action::Open);
            s.opened(t, start_confirmed, desired);
            if start_confirmed {
                assert_eq!(s.decide(t + REPORT_WINDOW, desired, true), Action::Release);
                s.released(t, false, desired);
            }
            assert_eq!(s.phase, Paused);
            for n in 1..10 {
                assert_eq!(
                    s.decide(t + Duration::from_secs(300 * n), desired, true),
                    Action::Hold
                );
            }
            assert!(s.accept_one(t, desired).is_none());
        }
    }

    #[test]
    fn periodic_late_ack_can_release_only_the_same_link_no_restart_or_stale_sample() {
        let (gate, mut old, t) = new_plan();
        let first = gate.desired().unwrap();
        assert_eq!(old.decide(t, Some(first), true), Action::Open);
        gate.stop_periodic(3);
        old.opened(t, true, gate.desired());
        assert_eq!(old.decide(t, gate.desired(), true), Action::Release);
        old.released(t, true, gate.desired());
        assert_eq!(old.phase, Off);
        assert_eq!(old.decide(t, gate.desired(), true), Action::Pass);
        assert!(gate.request_periodic(&watch(), 3, 300));
        gate.admit_periodic(first.serial, || panic!("old callback admitted"));
        gate.set(true);
        gate.set(false);
        let mut new_link = Schedule::default();
        assert_eq!(new_link.decide(t, gate.desired(), true), Action::Pass);
        assert!(new_link.accept_one(t, gate.desired()).is_none());
    }
}
