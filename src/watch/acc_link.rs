//! One RFCOMM owner. No secondary reader or timer thread, and no stream
//! admission during pairing, startup, reconnect, or capability discovery.
use super::{
    Ctx, Duration, Instant, Ordering, Packet, Session,
    acc_api::{Phase, Request},
    d3,
};

impl Session {
    pub(super) fn permit_sensor(&self, raw: &[u8]) -> bool {
        #[cfg(feature = "arm-source")]
        if self.arm.active() {
            return self.arm.permits(raw);
        }
        self.motion.permits(raw)
    }
    pub(super) fn sensor_active(&self) -> bool {
        #[cfg(feature = "arm-source")]
        if self.arm.active() {
            return true;
        }
        self.motion.view.active()
    }
    pub(super) fn sensors_disconnected(&mut self) {
        #[cfg(feature = "arm-source")]
        self.arm.disconnected();
        self.motion.link_lost();
    }
    pub(super) fn motion_allowed(&self) -> bool {
        self.authenticated_d3_endpoint
            && !self.negotiating
            && !self.reset_link
            && self.key.is_some()
            && self.motion_capable
            && self.verified_info.is_d3_product()
    }
    pub(super) fn begin_motion(&mut self, req: Request, ctx: &mut Ctx<'_>) {
        #[cfg(feature = "arm-source")]
        if self.arm.active() || self.arm.blocked {
            req.finish();
            return;
        }
        if !self.motion_allowed()
            || ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
            || self.call_timer.active().is_some()
            || ctx.snap.link.check_contact_session(req.session).is_err()
        {
            req.finish();
            return;
        }
        if self.motion.begin(req, Instant::now()) {
            self.drive_motion(ctx, true);
        }
    }
    pub(super) fn motion_packet(&mut self, p: Packet, now: Instant) {
        if !self.motion_allowed() {
            return;
        }
        #[cfg(feature = "arm-source")]
        if self.arm.active() {
            return self.arm_packet(p, now);
        }
        if !self.motion.view.active() {
            // Never take over an already running device or other client.
            if p.cid == 1 && self.motion.view.can_start() {
                self.motion.view.phase = Phase::Blocked;
                self.motion.view.note =
                    "A sensor stream was already running. Reconnect before trying again.";
            }
            return;
        }
        let Ok(pkt) = d3::verified_reply(p, self.key.as_deref(), self.link.uses_gcm(), None) else {
            self.motion
                .invalid("Could not verify a protected sensor reply.");
            return;
        };
        let Some(t) = pkt.tlv.as_ref() else {
            self.motion.invalid("Unreadable sensor reply.");
            return;
        };
        let count = t.items.iter().filter(|(k, _)| *k == 1).count();
        if count == 0 || (pkt.cid == 2 && self.motion.view.phase != Phase::Catalogue && count != 1)
        {
            self.motion.invalid("Ambiguous sensor reply.");
            return;
        }
        for (_, v) in t.items.iter().filter(|(k, _)| *k == 1) {
            self.motion.input(pkt.cid, v, now);
        }
    }
    pub(super) fn motion_snapshot(&self) -> super::acc_api::View {
        let view = self.motion.view;
        #[cfg(feature = "arm-source")]
        let view = if self.arm.active() || self.arm.blocked {
            super::acc_api::View {
                phase: Phase::Blocked,
                note: if self.arm.blocked {
                    "Check the watch and reconnect before starting another sensor stream."
                } else {
                    "Stop arm tracking before opening the accelerometer viewer."
                },
                ..Default::default()
            }
        } else {
            view
        };
        view
    }
    fn publish_motion(&self, ctx: &mut Ctx<'_>) {
        let view = self.motion_snapshot();
        if let Some(w) = ctx.snap.link.connected_mut()
            && w.motion != view
        {
            // Log only a transition, never the received coordinates.
            if view.phase != w.motion.phase {
                use crate::diagnostics::{Operation as Op, Outcome as Out, Subsystem, record};
                let event = match view.phase {
                    Phase::Catalogue => Some((Op::Query, Out::Started)),
                    Phase::Starting => Some((Op::Start, Out::Started)),
                    Phase::Live => Some((Op::Start, Out::Acknowledged)),
                    Phase::Stopping => Some((Op::Stop, Out::Started)),
                    Phase::Tail => Some((Op::Stop, Out::Acknowledged)),
                    Phase::Unverified => Some((Op::Stop, Out::Unverified)),
                    Phase::Stopped => Some((Op::Stop, Out::Complete)),
                    _ => None,
                };
                if let Some((op, result)) = event {
                    record(Subsystem::Accelerometer, op, result);
                }
            }
            w.motion = view;
            ctx.push();
        }
    }
    pub(super) fn drive_motion(&mut self, ctx: &mut Ctx<'_>, allow_open: bool) {
        self.drive_motion_at(ctx, allow_open, Instant::now());
    }
    fn drive_motion_at(&mut self, ctx: &mut Ctx<'_>, allow_open: bool, now: Instant) {
        #[cfg(feature = "arm-source")]
        if self.arm.active() {
            self.drive_arm(ctx, allow_open, now);
            self.publish_motion(ctx);
            return;
        }
        if self.motion.view.active() {
            if !self.motion_allowed() {
                self.motion.link_lost();
            } else {
                let target = ctx.snap.link.connected().map(|w| w.layout_session);
                if ctx.stop.load(Ordering::Acquire)
                    || ctx.cancel_connect.load(Ordering::Acquire)
                    || target.is_none_or(|session| !self.motion.bound_to(session))
                {
                    self.motion.cancel();
                }
                let discovering = self.motion.view.phase == Phase::Catalogue;
                if discovering && ctx.snap.link.contact_target().is_err() {
                    self.motion.cancel();
                }
                if (!discovering || allow_open || self.motion.cancelled())
                    && let Some(cmd) = self.motion.step(now)
                {
                    // Sequencing and type are checked again by send_raw.
                    if !self.motion.withdraw_before_write()
                        && self.send(48, 2, &cmd, true, true).is_err()
                    {
                        // A partial RFCOMM write is not a new message boundary.
                        // Never retry Start or claim that Stop succeeded.
                        self.motion.link_lost();
                        self.reset_link = true;
                        self.motion.transport_lost = true;
                    }
                }
            }
        }
        self.publish_motion(ctx);
    }
    /// Only for an exclusive operation or a closing link. During ordinary
    /// viewing the worker keeps its regular event loop and never waits here.
    pub(super) fn end_motion(&mut self, ctx: &mut Ctx<'_>) {
        if !self.sensor_active() {
            return;
        }
        #[cfg(feature = "arm-source")]
        self.arm.cancel();
        self.motion.cancel();
        self.drive_motion(ctx, false);
        let until = Instant::now() + Duration::from_millis(4200);
        while self.sensor_active() && Instant::now() < until {
            let Ok(frames) = self.pump() else {
                break;
            };
            if !ctx.stop.load(Ordering::Acquire) {
                for p in frames {
                    self.on_unsolicited(p, ctx);
                }
            }
            self.drive_motion(ctx, false);
        }
        if self.sensor_active() {
            self.sensors_disconnected();
            self.publish_motion(ctx);
        }
    }
}

#[cfg(test)]
#[path = "acc_link_tests.rs"]
pub(super) mod tests;
