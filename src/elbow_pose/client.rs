//! Windows transport for an already-approved source and an already-pinned peer.
//! Losing either endpoint, failing the signer, or stale data closes the pipe;
//! there is no queued sample, automatic rearm, or fallback diagnostic channel.
use super::windows::{Pipe, Qpc};
use super::wire::{
    ACK_BYTES, BODY_BYTES, CHALLENGE_BYTES, COMMAND_AGE, Lease, PACKET_BYTES, RawUpperArm, Session,
    within,
};

const HANDSHAKE_TIMEOUT_MS: u32 = 300;
const WRITE_TIMEOUT_MS: u32 = 25;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error {
    Peer,
    Handshake,
    Rejected,
    Io,
    NoClock,
}

pub(super) struct Client<Peer> {
    inner: Option<(Pipe, Session)>,
    clock: Qpc,
    // Approval owns process/image pins and any qualification revocation state.
    peer: Peer,
}

impl<Peer: Fn(&Pipe) -> bool> Client<Peer> {
    pub(super) fn arm(
        pipe: Pipe,
        lease: Lease,
        clock: Qpc,
        peer: Peer,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Result<Self, Error> {
        require_peer(&pipe, &peer)?;
        let challenge = pipe
            .read::<CHALLENGE_BYTES>(HANDSHAKE_TIMEOUT_MS)
            .ok_or(Error::Handshake)?;
        let mut session = Session::new(lease, challenge).ok_or(Error::Handshake)?;
        require_peer(&pipe, &peer)?;
        let now = clock.now().ok_or(Error::NoClock)?;
        let arm = session.arm(now, sign).ok_or(Error::Rejected)?;
        checked_write(&pipe, &peer, clock, &arm, now, None)?;
        let ack = pipe
            .read::<ACK_BYTES>(HANDSHAKE_TIMEOUT_MS)
            .ok_or(Error::Handshake)?;
        require_peer(&pipe, &peer)?;
        if !session.accept_ack(ack, clock.now().ok_or(Error::NoClock)?) {
            return Err(Error::Handshake);
        }
        Ok(Self {
            inner: Some((pipe, session)),
            clock,
            peer,
        })
    }

    pub(super) fn offer(
        &mut self,
        f: RawUpperArm,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Result<(), Error> {
        // Do not retain the old pipe or session on ANY failed attempt.
        let (pipe, mut session) = self.inner.take().ok_or(Error::Rejected)?;
        require_peer(&pipe, &self.peer)?;
        let now = self.clock.now().ok_or(Error::NoClock)?;
        let bytes = session.pose(f, now, sign).ok_or(Error::Rejected)?;
        checked_write(&pipe, &self.peer, self.clock, &bytes, now, Some(f))?;
        self.inner = Some((pipe, session));
        Ok(())
    }

    pub(super) fn stop(
        mut self,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Result<(), Error> {
        let (pipe, mut session) = self.inner.take().ok_or(Error::Rejected)?;
        require_peer(&pipe, &self.peer)?;
        let now = self.clock.now().ok_or(Error::NoClock)?;
        let bytes = session.stop(now, sign).ok_or(Error::Rejected)?;
        checked_write(&pipe, &self.peer, self.clock, &bytes, now, None)
    }
}

fn require_peer(pipe: &Pipe, peer: &impl Fn(&Pipe) -> bool) -> Result<(), Error> {
    if peer(pipe) { Ok(()) } else { Err(Error::Peer) }
}

fn checked_write(
    pipe: &Pipe,
    peer: &impl Fn(&Pipe) -> bool,
    clock: Qpc,
    bytes: &[u8; PACKET_BYTES],
    emitted: u64,
    pose: Option<RawUpperArm>,
) -> Result<(), Error> {
    // Signing or peer attestation may take time. Do not mask elapsed time by
    // rewriting the signed timestamp or reusing the packet.
    require_peer(pipe, peer)?;
    let now = clock.now().ok_or(Error::NoClock)?;
    if !within(now, emitted, COMMAND_AGE) || pose.is_some_and(|p| !p.fresh(now)) {
        return Err(Error::Rejected);
    }
    if !pipe.write(bytes, WRITE_TIMEOUT_MS) {
        return Err(Error::Io);
    }
    Ok(())
}
