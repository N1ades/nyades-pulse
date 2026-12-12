//! Admission for live WATCH D3 reports only. This does not control daily HR.
//! The worker can be busy with pairing or an upload. Do not rely on the command
//! queue to inhibit an open at the end of that operation.

use super::{HrStreamMode, Tlv, WatchFlags};
use std::sync::atomic::{AtomicU64, Ordering};

/// Bit 0 enables the subscription. Each transition issues a new ticket so that
/// a delayed report cannot cross a quick Off / On boundary.
#[derive(Debug)]
pub(crate) struct LiveHrGate(AtomicU64);

impl LiveHrGate {
    pub(crate) fn new(enabled: bool) -> Self {
        Self(AtomicU64::new(u64::from(enabled)))
    }

    /// The runtime settings write lock serializes changes.
    pub(crate) fn set(&self, enabled: bool) {
        if self.ticket().is_some() != enabled {
            self.0.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub(crate) fn ticket(&self) -> Option<u64> {
        let n = self.0.load(Ordering::Acquire);
        (n & 1 == 1).then_some(n)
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
            HrStreamMode::SilentBpm => Tlv::new().u8(1, 1).u8(2, 2),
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
/// Paused never sends a STOP or requests a reconnect by itself.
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
