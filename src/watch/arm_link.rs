//! Worker-side bridge, compiled only with the explicit arm-source feature.
//! Do not add a reader thread. Radio I/O, cleanup, and all other watch
//! consumers continue to use the one authenticated dispatcher.
use super::{
    Ctx, Instant, Ordering, Packet, Session, WatchCmd, WatchControl,
    arm_api::{ArmRequest, Submission},
    d3,
};
fn send_one(
    frames: &[Vec<u8>],
    end: Instant,
    now: impl FnMut() -> Instant,
    mut cancelled: impl FnMut() -> bool,
    mut put: impl FnMut(&[u8]) -> Result<usize, ()>,
    wait: impl FnMut(std::time::Duration) -> Result<(), ()>,
) -> Result<bool, ()> {
    // Before the first byte a cancellation revokes the entire command.
    // Once a fragment is accepted, finish this single message within the
    // same deadline. Then the next worker check can release every attempted
    // subscription without trying to write across a torn frame boundary.
    let started = std::cell::Cell::new(false);
    super::pulse_worker::send_until(
        frames,
        end,
        now,
        || !started.get() && cancelled(),
        |b| {
            let n = put(b)?;
            if n > 0 {
                started.set(true);
            }
            Ok(n)
        },
        wait,
    )
}
impl WatchControl {
    pub(crate) fn start_arm(&self, session: u64) -> Result<ArmRequest, &'static str> {
        if session == 0 {
            return Err("No active watch session.");
        }
        let request = ArmRequest::new(session);
        #[cfg(feature = "arm-calibration")]
        request.mark_foreground(Instant::now());
        let submission = request.submit();
        self.send(WatchCmd::StartArm(submission.clone()));
        if submission.lease.done() {
            return Err("Another sensor request is active or the watch is unavailable.");
        }
        Ok(request)
    }
}
impl Session {
    pub(super) fn begin_arm(&mut self, s: Submission, ctx: &mut Ctx<'_>) {
        if self.arm.owns(&s) {
            return;
        }
        if !self.motion_allowed()
            || s.lease.cancelled()
            || ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
            || self.arm.active()
            || self.arm.blocked
            || self.call_timer.active().is_some()
            || ctx
                .snap
                .link
                .check_contact_session(s.lease.session)
                .is_err()
        {
            s.lease.finish();
            return;
        }
        let Some(first) = self.motion.reserve_dual() else {
            s.lease.finish();
            return;
        };
        if self.arm.begin(s, first, Instant::now()) {
            self.drive_motion(ctx, true);
        }
    }
    pub(super) fn arm_packet(&mut self, p: Packet, now: Instant) {
        let Ok(pkt) = d3::verified_reply(p, self.key.as_deref(), self.link.uses_gcm(), None) else {
            self.arm
                .invalid(now, "Could not verify the protected sensor reply.");
            return;
        };
        let Some(t) = pkt.tlv.as_ref() else {
            self.arm.invalid(now, "No sensor data was present.");
            return;
        };
        let mut found = false;
        for (_, v) in t.items.iter().filter(|(k, _)| *k == 1) {
            found = true;
            self.arm.input(pkt.cid, v, now);
        }
        if !found {
            self.arm.invalid(now, "No sensor data was present.");
        }
    }
    pub(super) fn drive_arm(&mut self, ctx: &mut Ctx<'_>, allow_open: bool, now: Instant) {
        if !self.motion_allowed() {
            self.arm.disconnected();
            return;
        }
        if ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
            || self.call_timer.active().is_some()
            || ctx.snap.link.contact_target().is_err()
            || ctx
                .snap
                .link
                .connected()
                .is_none_or(|w| !self.arm.bound(w.layout_session))
        {
            self.arm.cancel();
        }
        self.flush_arm(allow_open, now);
    }
    pub(super) fn arm_on_read_error(&mut self) {
        if !self.arm.active() {
            return;
        }
        self.arm.cancel();
        if self.motion_allowed() && !self.motion.transport_lost {
            // Best effort on the same connection only. A failed read is
            // never a Stop ACK and must also revoke the reader immediately.
            self.flush_arm(false, Instant::now());
        }
        self.arm.disconnected();
        self.motion.transport_lost = true;
        self.reset_link = true;
    }
    pub(super) fn write_arm_frames(&self, frames: &[Vec<u8>]) -> Result<(), String> {
        // Bound each control write; two cleanup attempts + the existing
        // quiet/ACK budget fit inside Runtime's foreground shutdown wait.
        let result = send_one(
            frames,
            Instant::now() + std::time::Duration::from_millis(300),
            Instant::now,
            || self.arm.abort_before_write(),
            |part| self.rfcomm.try_call_write(part),
            |budget| self.rfcomm.call_writable(budget),
        );
        self.arm.write_outcome(result)
    }
    fn flush_arm(&mut self, allow_open: bool, now: Instant) {
        // A maximum of two ENABLEs followed immediately by two DISABLEs on
        // failure or cancellation. No waits, retries or ACK processing here.
        for _ in 0..4 {
            let at = now.max(Instant::now());
            let Some(cmd) = self.arm.step(at, allow_open) else {
                break;
            };
            let ok = self.send(48, 2, &cmd, true, true).is_ok();
            self.arm.sent(ok, at.max(Instant::now()));
            if self.arm.torn() {
                self.arm.disconnected();
                self.motion.transport_lost = true;
                self.reset_link = true;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, time::Duration};
    #[test]
    fn arm_cadence_queued_cancel_is_not_a_failure_after_an_accepted_fragment() {
        let frames = vec![vec![1, 2], vec![3, 4, 5]];
        let t = Instant::now();
        for case in 0..4 {
            let cancelled = Cell::new(case == 0);
            let accepted = Cell::new(0);
            let clock = Cell::new(t);
            let r = send_one(
                &frames,
                t + Duration::from_millis(300),
                || clock.get(),
                || cancelled.get(),
                |b| {
                    if accepted.get() > 0 && case == 2 {
                        return Err(());
                    }
                    if accepted.get() > 0 && case == 3 {
                        return Ok(0);
                    }
                    accepted.set(accepted.get() + b.len().min(1));
                    cancelled.set(true);
                    Ok(1)
                },
                |duration| {
                    clock.set(clock.get() + duration);
                    Ok(())
                },
            );
            match case {
                0 => assert_eq!((r, accepted.get()), (Ok(false), 0)),
                1 => assert_eq!((r, accepted.get()), (Ok(true), 5)),
                _ => assert_eq!((r, accepted.get()), (Err(()), 1)),
            }
        }
    }
}
