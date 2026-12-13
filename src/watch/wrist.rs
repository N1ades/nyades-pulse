//! Wear evidence for an existing, authenticated D3 session. This module
//! owns no socket, sensor, schedule, settings, sequence or storage.
use serde::Deserialize;
use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Position {
    On,
    Off,
}

#[derive(Deserialize)]
struct Report<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(rename = "wearingStatus")]
    wearing: &'a str,
    #[serde(rename = "chargingStatus", default)]
    charging: Charging,
}

#[derive(Default, Deserialize)]
enum Charging {
    #[default]
    #[serde(skip)]
    Omitted,
    #[serde(rename = "ON")]
    Yes,
    #[serde(rename = "OFF")]
    Disconnected,
}

fn only(items: &[(u8, Vec<u8>)], tag: u8) -> Option<&[u8]> {
    let mut fields = items.iter().filter(|(k, _)| *k == tag);
    let first = fields.next()?.1.as_slice();
    fields.next().is_none().then_some(first)
}

/// Pass only a successfully decoded, authenticated, inbound P2P event.
/// Missing data is NOT Off. A malformed or contradictory report cannot
/// either stop the stream or undo an existing pause.
pub(crate) fn evidence(sid: u8, cid: u8, items: &[(u8, Vec<u8>)]) -> Option<Position> {
    if (sid, cid) != (0x34, 1)
        || only(items, 1)? != [2]
        || only(items, 3)? != b"com.huawei.BatteryEventMgr"
    {
        return None;
    }
    let report: Report<'_> = serde_json::from_slice(only(items, 7)?).ok()?;
    if report.kind != "battery" {
        return None;
    }
    let charging = matches!(report.charging, Charging::Yes);
    match report.wearing {
        "OFF" => Some(Position::Off),
        "ON" if !charging => Some(Position::On),
        _ => None,
    }
}

/// A worker-local snapshot. Issued only at the final pre-write gate.
/// Store on the existing owner's handle, never on a report or historical row.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Ticket {
    session: u64,
    epoch: u64,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Purpose {
    Live,
    Interval,
}

/// Keep in the worker, never in persistence. Bind only on creation/loss
/// of the real connection, not on Refresh or screen/snapshot changes.
#[derive(Default, Debug)]
pub(crate) struct WristGate {
    session: u64,
    epoch: u64,
    position: Option<Position>,
    rewear: Option<Instant>,
    resume_live_manually: bool,
}
impl WristGate {
    /// 0 disconnects. The caller guarantees a fresh nonzero session
    /// generation on each successful reconnect. A paused Live selection
    /// requires a user gesture, not a stale OFF status in a new connection.
    pub(crate) fn bind(&mut self, session: u64) {
        if self.session == session {
            return;
        }
        self.session = session;
        self.epoch = 0;
        self.position = None;
        self.rewear = None;
    }
    pub(crate) fn position(&self) -> Option<Position> {
        self.position
    }
    pub(crate) fn interruption(&self) -> u64 {
        self.epoch
    }
    pub(crate) fn manual_live_resume(&self) -> bool {
        self.resume_live_manually
    }
    pub(super) fn current(&self, session: u64) -> bool {
        session != 0 && session == self.session
    }
    /// Pure event handling: never issue a nested request in wait_for().
    /// Return true only if there was a material change to publish.
    pub(crate) fn observe(
        &mut self,
        session: u64,
        incoming: Option<Position>,
        now: Instant,
    ) -> bool {
        let Some(position) = incoming else {
            return false;
        };
        if !self.current(session) || self.position == Some(position) {
            return false;
        }
        match position {
            Position::Off => {
                self.epoch = self.epoch.saturating_add(1);
                self.resume_live_manually = true;
                self.rewear = None;
            }
            Position::On if self.position == Some(Position::Off) => self.rewear = Some(now),
            Position::On => {}
        }
        self.position = Some(position);
        true
    }
    /// Only the current session's explicit Live action, never a timer,
    /// saved preference, page load or routine settings reconciliation.
    pub(crate) fn resume_live(&mut self, session: u64) -> bool {
        if !self.current(session) || self.position == Some(Position::Off) {
            return false;
        }
        self.resume_live_manually = false;
        true
    }
    /// An additional veto, not permission to bypass any existing gate.
    /// No sessions or requests are created by this method.
    pub(crate) fn permit(&self, session: u64, purpose: Purpose) -> Option<Ticket> {
        (self.current(session)
            && self.position != Some(Position::Off)
            && self.epoch != u64::MAX
            && (purpose != Purpose::Live || !self.resume_live_manually))
            .then_some(Ticket {
                session,
                epoch: self.epoch,
            })
    }
    /// Call ONLY for a confirmed, still-open, Pulse-owned handle. An OFF
    /// arriving inside Start/ACK revokes the ticket even when ON followed
    /// before the worker returned. Old-session handles cannot send Stop.
    pub(crate) fn should_release(&self, owned: Ticket) -> bool {
        self.current(owned.session) && owned.epoch != self.epoch
    }
    /// Keep an existing interval aligned to its previous start. Skip any
    /// slot missed while removed; never schedule catch-up on re-wear.
    /// A returned deadline is still subject to Stop ACK and all normal gates.
    pub(crate) fn interval_due(&self, session: u64, due: Instant, secs: u64) -> Option<Instant> {
        self.permit(session, Purpose::Interval)?;
        if secs == 0 {
            return None;
        }
        let Some(on) = self.rewear.filter(|&on| on > due) else {
            return Some(due);
        };
        let late = on.duration_since(due);
        let whole = late.as_secs() / secs;
        let extra = u64::from(late.as_secs() % secs != 0 || late.subsec_nanos() != 0);
        let slots = whole.checked_add(extra)?;
        due.checked_add(Duration::from_secs(slots.checked_mul(secs)?))
    }
}

#[cfg(test)]
#[path = "wrist/tests.rs"]
mod tests;
