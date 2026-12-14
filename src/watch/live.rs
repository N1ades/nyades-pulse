//! Admission for live WATCH D3 reports only. This does not control daily HR.
//! The worker can be busy with pairing or an upload. Do not rely on the command
//! queue to inhibit an open at the end of that operation.

use super::{HrStreamMode, LiveHrRelease, Packet, Tlv, WatchFlags, d3};
use std::sync::atomic::{AtomicU64, Ordering};

/// Stored inside one RFCOMM Session. A start exchange is synchronous on that
/// session. Never carry ownership across a reconnect, or infer it from pushes.
#[derive(Debug, Default)]
pub(super) struct Stream {
    owned: HrStreamMode,
    pub(super) release: LiveHrRelease,
}

fn acknowledged(reply: Option<&Packet>) -> bool {
    reply.is_some_and(|p| {
        (p.sid, p.cid) == (0x19, 0x01)
            && !p.is_encrypted()
            && p.result_code().is_some()
            && d3::check_d3_code(p).is_ok()
    })
}

impl Stream {
    pub(super) fn mode(&self) -> HrStreamMode {
        self.owned
    }

    pub(super) fn start_result(&mut self, mode: HrStreamMode, reply: Option<&Packet>) {
        if acknowledged(reply) {
            self.owned = mode;
            self.release = LiveHrRelease::Idle;
        } else if self.owned == HrStreamMode::Off {
            // A timeout does not tell us whether the watch got the request.
            self.release = LiveHrRelease::Unverified;
        }
    }

    /// Take ownership before sending. Neither a timeout nor a late report
    /// permits a second stop, even during disconnect or shutdown.
    pub(super) fn begin_stop(&mut self) -> Option<Tlv> {
        let body = match std::mem::take(&mut self.owned) {
            HrStreamMode::Off => return None,
            HrStreamMode::SilentBpm => Tlv::new().u8(1, 2).u8(2, 2),
            HrStreamMode::ActiveRri => Tlv::new().u8(1, 4),
        };
        self.release = LiveHrRelease::Stopping;
        Some(body)
    }

    pub(super) fn stop_result(&mut self, reply: Option<&Packet>) {
        if self.release == LiveHrRelease::Stopping {
            self.release = if acknowledged(reply) {
                LiveHrRelease::Acknowledged
            } else {
                LiveHrRelease::Unverified
            };
        }
    }
}

/// Bit 0 enables the subscription. Each transition issues a new ticket so that
/// a delayed report cannot cross a quick Off / On boundary.
#[derive(Debug)]
pub(crate) struct LiveHrGate {
    generation: AtomicU64,
    pub(super) periodic: super::periodic::Control,
}

pub(super) fn silent_start() -> Tlv {
    Tlv::new().u8(1, 1).u8(2, 2)
}

impl LiveHrGate {
    pub(crate) fn new(enabled: bool) -> Self {
        Self { generation: AtomicU64::new(u64::from(enabled)), periodic: Default::default() }
    }

    /// The runtime settings write lock serializes changes.
    pub(crate) fn set(&self, enabled: bool) {
        if self.ticket().is_some() != enabled {
            self.cancel_periodic();
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub(crate) fn ticket(&self) -> Option<u64> {
        let n = self.generation.load(Ordering::Acquire);
        (n & 1 == 1).then_some(n)
    }

    pub(crate) fn off_generation(&self) -> Option<u64> {
        let n = self.generation.load(Ordering::Acquire);
        (n & 1 == 0).then_some(n)
    }

    pub(crate) fn accepts_unrequested(&self, initial_off: Option<u64>) -> bool {
        initial_off.is_some() && self.off_generation() == initial_off
    }

    pub(crate) fn accepts(&self, ticket: u64) -> bool {
        self.ticket() == Some(ticket)
    }

    /// Check the ticket again at the send boundary. A request that is already
    /// in flight can finish after pause. It must not enable an automatic retry.
    pub(super) fn open<T>(
        &self,
        ticket: Option<u64>,
        mode: HrStreamMode,
        exchange: impl FnOnce(u8, u8, &Tlv) -> T,
    ) -> Option<T> {
        let ticket = ticket?;
        let body = match mode {
            HrStreamMode::SilentBpm => silent_start(),
            HrStreamMode::ActiveRri => Tlv::new().u8(1, 3),
            HrStreamMode::Off => return None,
        };
        self.accepts(ticket).then(|| exchange(0x19, 0x01, &body))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
    Paused,
    Wait,
    Switch,
    Open(HrStreamMode),
}

/// The single decision point for initial open, mode change and silence retry.
/// Paused can release a confirmed stream. It never reconnects by itself.
pub(super) fn intent(
    ticket: Option<u64>,
    flags: WatchFlags,
    current: HrStreamMode,
    cooling: bool,
    silent: bool,
) -> Intent {
    if ticket.is_none() {
        return Intent::Paused;
    }
    let want = if flags.has(WatchFlags::HRV_RRI) {
        HrStreamMode::ActiveRri
    } else {
        HrStreamMode::SilentBpm
    };
    if current != HrStreamMode::Off && current != want {
        Intent::Switch
    } else if cooling || (current == want && !silent) {
        Intent::Wait
    } else {
        Intent::Open(want)
    }
}

#[cfg(test)]
mod live_hr_tests {
    use super::*;
    use HrStreamMode::{ActiveRri, Off, SilentBpm};

    fn ack(code: u32) -> Packet {
        Packet::new(0x19, 1, &Tlv::new().u32(0x7f, code).serialize())
    }

    #[test]
    fn pause_releases_only_this_sessions_confirmed_start_once_even_if_reply_is_late() {
        for (mode, stop) in [
            (SilentBpm, vec![1, 1, 2, 2, 1, 2]),
            (ActiveRri, vec![1, 1, 4]),
        ] {
            for late in [true, false] {
                let gate = LiveHrGate::new(true);
                let ticket = gate.ticket().unwrap();
                let mut first = Stream::default();
                let mut next = Stream::default();
                let reply = gate.open(Some(ticket), mode, |sid, cid, _| {
                    assert_eq!((sid, cid), (0x19, 1));
                    if late { gate.set(false); }
                    ack(100_000)
                }).unwrap();
                first.start_result(mode, Some(&reply));
                gate.set(false);
                assert!(!gate.accepts(ticket));
                assert_eq!(first.mode(), mode);
                let body = first.begin_stop().expect("confirmed mode on old session");
                assert_eq!(body.serialize(), stop);
                assert_eq!(first.mode(), Off);
                assert_eq!(first.release, LiveHrRelease::Stopping);
                first.stop_result(Some(&ack(0)));
                assert_eq!(first.release, LiveHrRelease::Acknowledged);
                for _ in 0..10 {
                    assert!(first.begin_stop().is_none());
                    assert!(next.begin_stop().is_none());
                    assert_eq!(next.release, LiveHrRelease::Idle);
                    assert!(gate.open(Some(ticket), mode, |_, _, _| panic!("retry")).is_none());
                }
            }
        }
    }

    #[test]
    fn missing_rejected_unrelated_and_malformed_replies_do_not_grant_ownership_or_confirm_stop() {
        let replies = [
            None,
            Some(ack(42)),
            Some(Packet::new(0x19, 1, &[])),
            Some(Packet::new(0x19, 1, &[0x7f, 0])),
            Some(Packet::new(0x19, 1, &[0x7f, 1, 0, 0x7f, 1, 0])),
            Some(Packet::new(0x19, 1, &[0x7c, 1, 1, 0x7f, 1, 0])),
            Some(Packet::new(0x19, 3, &[0x7f, 1, 0])),
            Some(Packet::new(7, 1, &[0x7f, 1, 0])),
        ];
        for mode in [SilentBpm, ActiveRri] {
            for reply in &replies {
                let mut stream = Stream::default();
                stream.start_result(mode, reply.as_ref());
                assert_eq!(stream.mode(), Off);
                assert!(stream.begin_stop().is_none());
                assert_eq!(stream.release, LiveHrRelease::Unverified);
                stream.start_result(mode, Some(&ack(0)));
                // A failed refresh does not cancel a prior successful open on this link.
                stream.start_result(mode, None);
                assert!(stream.begin_stop().is_some());
                stream.stop_result(reply.as_ref());
                assert_eq!(stream.release, LiveHrRelease::Unverified);
                assert!(stream.begin_stop().is_none());
                stream.stop_result(Some(&ack(0)));
                assert_eq!(stream.release, LiveHrRelease::Unverified);
            }
        }
    }

    #[test]
    fn mock_exchange_rejects_late_starts_and_late_replies() {
        let gate = LiveHrGate::new(false);
        let mut sends = 0;
        for (mode, body) in [
            (SilentBpm, vec![1, 1, 1, 2, 1, 2]),
            (ActiveRri, vec![1, 1, 3]),
        ] {
            for result in [Ok(()), Err("rejected"), Err("timeout")] {
                assert!(gate.open(None, mode, |_, _, _| panic!("paused")).is_none());
                gate.set(true);
                let ticket = gate.ticket();
                let observed = gate.open(ticket, mode, |sid, cid, tlv| {
                    sends += 1;
                    assert_eq!((sid, cid), (0x19, 0x01));
                    assert_eq!(tlv.serialize(), body);
                    gate.set(false); // The user paused during the exchange.
                    result
                });
                assert_eq!(observed, Some(result));
                assert!(gate.open(ticket, mode, |_, _, _| panic!("retry")).is_none());
                gate.set(true);
                assert!(gate.open(ticket, mode, |_, _, _| panic!("stale")).is_none());
                assert!(
                    gate.open(gate.ticket(), Off, |_, _, _| panic!("off"))
                        .is_none()
                );
                gate.set(false);
            }
        }
        assert_eq!(sends, 6);
    }

    #[test]
    fn only_a_fresh_off_session_can_supply_unsolicited_history() {
        let gate = LiveHrGate::new(false);
        let fresh = gate.off_generation();
        assert!(gate.accepts_unrequested(fresh));
        assert!(!gate.accepts_unrequested(None));
        gate.set(true);
        assert!(!gate.accepts_unrequested(fresh));
        let active = gate.ticket().unwrap_or_default();
        gate.set(false);
        assert!(!gate.accepts(active));
        assert!(!gate.accepts_unrequested(fresh));
        assert!(gate.accepts_unrequested(gate.off_generation()));
    }

    #[test]
    fn disabled_never_opens_switches_or_retries() {
        let gate = LiveHrGate::new(false);
        for flags in [0, WatchFlags::AUTO_HR, WatchFlags::HRV_RRI, u16::MAX] {
            for mode in [Off, SilentBpm, ActiveRri] {
                for cooling in [false, true] {
                    for silent in [false, true] {
                        assert_eq!(
                            intent(gate.ticket(), WatchFlags(flags), mode, cooling, silent),
                            Intent::Paused
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn enabled_retains_both_existing_modes_and_cooldowns() {
        let gate = LiveHrGate::new(true);
        let t = gate.ticket();
        for (flag, want, other) in [
            (0, SilentBpm, ActiveRri),
            (WatchFlags::HRV_RRI, ActiveRri, SilentBpm),
        ] {
            let flags = WatchFlags(flag);
            assert_eq!(intent(t, flags, Off, false, false), Intent::Open(want));
            assert_eq!(intent(t, flags, want, false, true), Intent::Open(want));
            assert_eq!(intent(t, flags, want, false, false), Intent::Wait);
            assert_eq!(intent(t, flags, want, true, true), Intent::Wait);
            assert_eq!(intent(t, flags, Off, true, true), Intent::Wait);
            assert_eq!(intent(t, flags, other, false, false), Intent::Switch);
        }
    }

    #[test]
    fn pause_while_connecting_or_waiting_for_a_reply_rejects_old_data() {
        let gate = LiveHrGate::new(true);
        let old = gate.ticket().unwrap_or_default();
        gate.set(true);
        assert!(gate.accepts(old));
        gate.set(false);
        assert!(!gate.accepts(old));
        gate.set(false);
        assert_eq!(gate.ticket(), None);
        gate.set(true);
        assert!(!gate.accepts(old));
        assert!(gate.ticket().is_some_and(|new| gate.accepts(new)));
    }
}
