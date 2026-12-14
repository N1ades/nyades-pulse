//! One opt-in plan per authorized link. No timer thread, no request backlog.
//! The worker owns both the 19/01 exchange and its release. UI requests can
//! invalidate a plan while the worker is waiting for its reply.
use super::{
    ConnectedWatch, Ctx, HrStreamMode, LiveHrGate, LiveHrRelease, Packet, PeriodicHr, Session, d3,
    live,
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
        && !w.off_wrist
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
            || !super::valid_interval(seconds)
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
    InvalidTimer,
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
        // A busy watch delays an Open. Keep the plan and the user's Stop
        // control visible. Do not recover missed periods as a burst.
        self.plan = Some(plan);
        if !may_start || self.next_start.is_some_and(|next| now < next) {
            self.phase = PeriodicHr::Sleeping;
            return Action::Hold;
        }
        let Some(next) = now.checked_add(plan.interval) else {
            *self = Self::default();
            return Action::InvalidTimer;
        };
        self.phase = PeriodicHr::Starting;
        self.next_start = Some(next);
        self.deadline = None;
        Action::Open
    }

    fn start_reply(
        &mut self,
        stream: &mut live::Stream,
        reply: Option<&Packet>,
        wanted: Option<Plan>,
    ) {
        // wait_for can see the ACK and the first report in the same read.
        // On return from request_ok, never reopen that completed window.
        if self.phase != PeriodicHr::Starting {
            return;
        }
        stream.start_result(HrStreamMode::SilentBpm, reply);
        self.opened(
            Instant::now(),
            stream.mode() == HrStreamMode::SilentBpm,
            wanted,
        );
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
            // Start-to-start spacing is a lower bound. If a cycle takes
            // longer, only one new cycle can become due, after this ACK.
            self.next_start = Some(self.next_start.map_or(now, |due| due.max(now)));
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
        // A transfer can temporarily make contact_target unavailable.
        // Session identity, cancellation and ownership still apply.
        let w = ctx.snap.link.connected()?;
        ctx.live_hr
            .desired()
            .filter(|p| p.session == w.layout_session)
    }

    pub(super) fn periodic_start_reply(&mut self, reply: Option<&Packet>, ctx: &Ctx<'_>) {
        let wanted = self.wanted_periodic(ctx);
        self.periodic
            .start_reply(&mut self.hr_stream, reply, wanted);
    }

    pub(super) fn receive_periodic(&mut self, packet: &Packet, ctx: &Ctx<'_>) {
        if self.wrist_revoked(ctx)
            || packet.is_encrypted()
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
        let removed = self.wrist_revoked(ctx);
        let original_due = self.periodic.next_start;
        let owned = self.hr_stream.mode() == HrStreamMode::SilentBpm;
        if owned {
            self.close_hr_stream(ctx);
        }
        let confirmed = owned && self.hr_stream.release == LiveHrRelease::Acknowledged;
        let wanted = self.wanted_periodic(ctx);
        self.periodic.released(Instant::now(), confirmed, wanted);
        if removed && confirmed && self.periodic.phase == PeriodicHr::Sleeping {
            // Stopping can take longer than a short interval. Do not lose
            // the start-to-start grid while a user is off wrist.
            self.periodic.next_start = original_due;
        }
        if !confirmed {
            if !owned { super::record(super::Sub::Interval, super::Op::Stop, super::Out::Unverified); }
            ctx.live_hr.discard(self.periodic.plan);
            ctx.notice("Interval paused. Release not verified. Reconnect before trying again.");
        }
        self.publish_live_state(ctx);
    }

    /// Return true while this session owns the schedule. The automatic live
    /// path must never take ownership of an interval request or retry it.
    pub(super) fn service_periodic(&mut self, ctx: &mut Ctx<'_>, may_start: bool) -> bool {
        if self.periodic.in_flight() && self.wrist_revoked(ctx) {
            self.finish_periodic(ctx);
            return true;
        }
        let wanted = self.wanted_periodic(ctx);
        let permit = ctx
            .wrist
            .permit(self.wrist_session, super::wrist::Purpose::Interval);
        let now = Instant::now();
        if let Some(plan) = wanted
            && matches!(self.periodic.phase, PeriodicHr::Off | PeriodicHr::Sleeping)
            && (self.periodic.plan == wanted || self.periodic.plan.is_none())
        {
            // A request queued just before removal has no previous target
            // time. Give it its first ordinary slot instead of starting on ON.
            let adjusted = match (self.periodic.next_start, permit) {
                (Some(due), Some(_)) => Some(ctx.wrist.interval_due(
                    self.wrist_session,
                    due,
                    plan.interval.as_secs(),
                )),
                (None, None) => Some(now.checked_add(plan.interval)),
                _ => None,
            };
            if let Some(Some(due)) = adjusted {
                self.periodic.next_start = Some(due);
            } else if adjusted.is_some() {
                ctx.live_hr.discard(wanted);
                self.periodic = Schedule::default();
                self.publish_live_state(ctx);
                ctx.notice("This timer interval is too large. Enter a shorter one.");
                return true;
            }
        }
        let ready = may_start
            && permit.is_some()
            && ctx.snap.link.contact_target().is_ok()
            && self.hr_stream.mode() == HrStreamMode::Off
            && matches!(
                self.hr_stream.release,
                LiveHrRelease::Idle | LiveHrRelease::Acknowledged
            );
        let old_phase = self.periodic.phase;
        match self.periodic.decide(now, wanted, ready) {
            Action::Pass => {
                if old_phase != self.periodic.phase {
                    self.publish_live_state(ctx);
                }
                return false;
            }
            Action::InvalidTimer => {
                ctx.live_hr.discard(wanted);
                self.publish_live_state(ctx);
                ctx.notice("This timer interval is too large. Enter a shorter one.");
                return true;
            }
            Action::Hold => {
                if old_phase != self.periodic.phase {
                    self.publish_live_state(ctx);
                }
                return true;
            }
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
        if self.wanted_periodic(ctx) != wanted || ctx.snap.link.contact_target().is_err() {
            self.periodic = Schedule::default();
            self.publish_live_state(ctx);
            return true;
        }
        self.wrist_ticket = permit;
        self.passive_epoch = None;
        self.periodic.requested_at = u32::try_from(super::unix_secs()).ok();
        super::record(super::Sub::Interval, super::Op::Start, super::Out::Started);
        let reply = self.request_ok(
            0x19,
            0x01,
            &live::silent_start(),
            false,
            Duration::from_secs(4),
            ctx,
        );
        self.periodic_start_reply(reply.as_ref().ok(), ctx);
        super::diagnostics::exchange((super::Sub::Interval, super::Op::Start), &reply, false);
        if self.periodic.phase == PeriodicHr::Paused {
            self.wrist_ticket = None;
            ctx.live_hr.discard(wanted);
            ctx.notice("Interval paused. Start not verified. Reconnect before trying again.");
        } else if self.wrist_revoked(ctx)
            || self.periodic.phase == PeriodicHr::Stopping
            || self.wanted_periodic(ctx) != wanted
        {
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
        for (session, secs) in [(0, 60), (2, 60), (3, 0), (3, u64::MAX)] {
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
        for secs in super::super::PERIODIC_INTERVALS
            .into_iter()
            .chain([1, 7, 59, 61, 7200])
        {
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
        let second = t + Duration::from_secs(60);
        s.opened(second, true, desired);
        assert_eq!(
            s.decide(second + REPORT_WINDOW, desired, true),
            Action::Release
        );
        assert!(s.accept_one(second + REPORT_WINDOW, desired).is_none());
        let late = t + Duration::from_secs(400);
        s.released(late, true, desired);
        assert_eq!(s.decide(late, desired, true), Action::Open);
        assert_eq!(s.decide(late, desired, true), Action::Hold);
    }

    #[test]
    fn periodic_custom_seconds_wait_for_ack_and_keep_stop_visible_while_busy() {
        let gate = LiveHrGate::new(false);
        let mut s = Schedule::default();
        let now = Instant::now();
        assert!(gate.request_periodic(&watch(), 3, 1));
        let plan = gate.desired();
        assert_eq!(s.decide(now, plan, false), Action::Hold);
        assert_eq!((s.phase, s.seconds()), (Sleeping, 1));
        assert_eq!(s.decide(now, plan, true), Action::Open);
        s.opened(now, true, plan);
        let report = now + Duration::from_secs(4);
        assert_eq!(s.decide(report, plan, true), Action::Hold);
        assert!(s.accept_one(report, plan).is_some());
        assert_eq!(s.decide(report, plan, true), Action::Release);
        let ack = report + Duration::from_secs(2);
        s.released(ack, true, plan);
        assert_eq!(s.decide(ack, plan, false), Action::Hold);
        assert_eq!((s.phase, s.seconds()), (Sleeping, 1));
        gate.stop_periodic(3);
        assert_eq!(s.decide(ack, gate.desired(), false), Action::Pass);
        assert_eq!((s.phase, s.seconds()), (Off, 0));
        assert_eq!(s.decide(ack, gate.desired(), true), Action::Pass);
    }

    #[test]
    fn periodic_timer_rechecks_platform_overflow_before_every_start() {
        let (_, mut schedule, now) = new_plan();
        let mut plan = Plan {
            session: 3,
            epoch: 0,
            serial: 4,
            interval: Duration::MAX,
        };
        assert_eq!(schedule.decide(now, Some(plan), true), Action::InvalidTimer);
        assert_eq!(schedule.phase, Off);
        plan.interval = Duration::from_secs(59);
        assert_eq!(schedule.decide(now, Some(plan), true), Action::Open);
    }

    #[test]
    fn periodic_coalesced_start_and_first_report_cannot_reopen_the_window() {
        for success in [true, false] {
            let (gate, mut schedule, now) = new_plan();
            let wanted = gate.desired();
            let mut stream = live::Stream::default();
            let reply = Packet::new(0x19, 1, &[0x7f, 1, if success { 0 } else { 42 }]);
            assert_eq!(schedule.decide(now, wanted, true), Action::Open);
            assert!(schedule.accept_one(now, wanted).is_none());
            schedule.start_reply(&mut stream, Some(&reply), wanted);
            assert_eq!(schedule.accept_one(now, wanted).is_some(), success);
            schedule.start_reply(&mut stream, Some(&reply), wanted);
            assert!(schedule.accept_one(now, wanted).is_none());
            assert_eq!(schedule.phase, if success { Stopping } else { Paused });
            assert_eq!(stream.begin_stop().is_some(), success);
            assert!(stream.begin_stop().is_none());
        }
    }

    #[test]
    fn periodic_busy_keeps_the_original_deadline_or_stops_if_cancelled() {
        for cancel in [false, true] {
            let (gate, mut s, t) = new_plan();
            let at = |seconds| t + Duration::from_secs(seconds);
            let plan = gate.desired();
            assert_eq!(s.decide(t, plan, true), Action::Open);
            s.opened(t, true, plan);
            assert!(s.accept_one(t, plan).is_some());
            assert_eq!(s.decide(t, plan, true), Action::Release);
            s.released(at(1), true, plan);
            assert_eq!(s.decide(at(3), plan, false), Action::Hold);
            assert_eq!((s.phase, s.seconds()), (Sleeping, 60));
            if cancel {
                gate.stop_periodic(3);
                assert_eq!(s.decide(at(4), gate.desired(), false), Action::Pass);
                assert_eq!(s.phase, Off);
            }
            for n in 5..60 {
                let action = s.decide(at(n), gate.desired(), true);
                assert_eq!(action, if cancel { Action::Pass } else { Action::Hold });
            }
            let due = s.decide(at(60), gate.desired(), true);
            assert_eq!(due, if cancel { Action::Pass } else { Action::Open });
        }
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
