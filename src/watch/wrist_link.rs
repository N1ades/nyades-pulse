//! Bridge between the transport-independent gate and Pulse's two existing
//! stream owners. The UI snapshot number can change on an ordinary refresh;
//! it is not the lifetime of an authenticated transport.
use super::wrist::{Position, Purpose};
use super::{ConnectedWatch, Ctx, HrStreamMode, LiveHrRelease, Packet, Session, WearState, d3};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub(super) fn new_session() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Session {
    pub(super) fn bind_wrist(&self, ctx: &mut Ctx<'_>) {
        ctx.wrist.bind(self.wrist_session);
        // Keep only the user-resume interlock across reconnects; the new
        // physical state is unknown, not an inherited Off report.
        ctx.paused_ticket = ctx.live_hr.ticket();
    }
    pub(super) fn wrist_revoked(&self, ctx: &Ctx<'_>) -> bool {
        self.wrist_ticket
            .is_some_and(|ticket| ctx.wrist.should_release(ticket))
    }
    pub(super) fn latch_wrist(&mut self, packet: &Packet, ctx: &mut Ctx<'_>) {
        if !self.authenticated_d3_endpoint
            || !ctx.wrist.current(self.wrist_session)
            || self.negotiating
            || self.reset_link
            || packet.is_encrypted()
            || d3::check_d3_code(packet).is_err()
        {
            return;
        }
        let Some(tlv) = packet.tlv.as_ref() else {
            return;
        };
        let signal = super::wrist::evidence(packet.sid, packet.cid, &tlv.items);
        if !ctx
            .wrist
            .observe(self.wrist_session, signal, Instant::now())
        {
            return;
        }
        if ctx.wrist.manual_live_resume() {
            // The same ticket, a replayed setting, or a reconnect is not
            // a new Live request. A later explicit Off -> On is.
            ctx.paused_ticket = ctx.live_hr.ticket();
        }
        if signal == Some(Position::Off) {
            self.hr_ticket = None;
            self.last_bpm_03 = None;
            self.last_hr_beat = None;
        }
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.wear = position(ctx.wrist.position());
        }
        // Never start a nested 19/01 exchange in the packet handler.
        self.publish_live_state(ctx);
    }
    pub(super) fn snapshot_wrist(&self, w: &mut ConnectedWatch, ctx: &Ctx<'_>) {
        w.off_wrist = ctx.wrist.position() == Some(Position::Off);
        w.live_wrist_paused = ctx.wrist.manual_live_resume();
        w.wrist_epoch = ctx.wrist.interruption();
        w.wear = ctx
            .snap
            .link
            .connected()
            .map_or_else(|| position(ctx.wrist.position()), |prev| prev.wear);
        w.live_hr_needs_reconnect |=
            w.live_wrist_paused && self.hr_stream.release == LiveHrRelease::Unverified;
    }
    pub(super) fn settle_wrist(&mut self, ctx: &mut Ctx<'_>) {
        if self.reset_link
            || !self.authenticated_d3_endpoint
            || self.negotiating
            || !self.wrist_revoked(ctx)
        {
            return;
        }
        if self.periodic.in_flight() {
            self.finish_periodic(ctx);
        } else if self.hr_stream.mode() != HrStreamMode::Off {
            self.close_hr_stream(ctx);
        }
    }
    pub(super) fn resume_live_from_ui(
        &mut self,
        ctx: &mut Ctx<'_>,
        session: u64,
        interruption: u64,
    ) {
        if self.reset_link
            || !self.authenticated_d3_endpoint
            || self.negotiating
            || self.periodic.phase != super::PeriodicHr::Off
            || self.hr_stream.mode() != HrStreamMode::Off
            || !matches!(
                self.hr_stream.release,
                LiveHrRelease::Idle | LiveHrRelease::Acknowledged
            )
            || ctx.snap.link.check_contact_session(session).is_err()
            || !ctx.wrist.manual_live_resume()
            || ctx.wrist.interruption() != interruption
            || ctx.live_hr.ticket().is_none()
            || ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
            || !ctx.wrist.resume_live(self.wrist_session)
        {
            return;
        }
        self.publish_live_state(ctx);
        // No inline radio command: normal admission still applies.
    }

    pub(super) fn live_request(&self, ctx: &mut Ctx<'_>) -> Option<u64> {
        let ticket = ctx.live_hr.ticket()?;
        if ctx.wrist.manual_live_resume() {
            if ctx.wrist.position() == Some(Position::Off) {
                ctx.paused_ticket = Some(ticket);
                return None;
            }
            if ctx.paused_ticket == Some(ticket)
                || self.hr_stream.release == LiveHrRelease::Unverified
                || !ctx.wrist.resume_live(self.wrist_session)
            {
                return None;
            }
            self.publish_live_state(ctx);
        }
        ctx.wrist
            .permit(self.wrist_session, Purpose::Live)
            .map(|_| ticket)
    }
}
pub(super) fn position(state: Option<Position>) -> WearState {
    match state {
        Some(Position::On) => WearState::OnWrist,
        Some(Position::Off) => WearState::OffWrist,
        None => WearState::Unknown,
    }
}
