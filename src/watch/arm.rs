//! Only signed register counts. Both timestamps belong to their packet,
//! never to an invented instant for an individual sample.
use super::{Duration, Instant, List};
use crate::watch::arm_api::{ArmPhase, MAX_AGE, MAX_QUEUED, Pair, Submission};

use super::be64;
use std::collections::VecDeque;
fn slots(list: &List) -> Option<[u8; 2]> {
    if !list.complete() || list.seen != list.rows.len() || list.seen > 125 {
        return None;
    }
    let mut slots = [0u8; 2];
    let mut seen = [false; 126];
    for row in &list.rows {
        if !(1..=125).contains(&row.id) || std::mem::replace(&mut seen[usize::from(row.id)], true) {
            return None;
        }
        let idx = match row.kind {
            3 => 0,
            4 => 1,
            _ => continue,
        };
        if slots[idx] != 0
            || row.utc != Some(true)
            || row.freq
            || !row.res.is_finite()
            || row.res <= 0.0
        {
            return None;
        }
        slots[idx] = row.id;
    }
    (!slots.contains(&0)).then_some(slots)
}

// DMSDP dual mode can also envelope two complete records in one TLV.
// The Android splitter works on hex, so a second byte- or nibble-aligned
// delimiter makes attribution ambiguous. Never search for a convenient split.
fn records<'a>(ids: [u8; 2], p: &'a [u8]) -> Option<[Option<&'a [u8]>; 2]> {
    let mut out = [None, None];
    let mut put = |b: &'a [u8]| -> Option<()> {
        if b.len() < 23
            || b.len() > 17 + 6 * MAX_QUEUED
            || !(b.len() - 17).is_multiple_of(6)
            || be64(b, 9)? == 0
        {
            return None;
        }
        let idx = ids.iter().position(|v| *v == b[0])?;
        out[idx].replace(b).is_none().then_some(())
    };
    if p.first() == Some(&0x7e) {
        let body = p.get(1..)?;
        let mut split = body
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| *pair == [0x3b, 0x3b]);
        let at = split.next()?.0;
        if split.next().is_some()
            || body
                .windows(3)
                .any(|p| p[0] & 15 == 3 && p[1] == 0xb3 && p[2] >> 4 == 0xb)
        {
            return None;
        }
        put(body.get(..at)?)?;
        put(body.get(at + 2..)?)?;
    } else {
        put(p)?;
    }
    Some(out)
}
struct Batch {
    tick: u64,
    stamp: u64,
    at: Instant,
    axes: Vec<[i16; 3]>,
}
impl Batch {
    fn new(raw: &[u8], at: Instant) -> Option<Self> {
        let axes = raw
            .get(17..)?
            .chunks_exact(6)
            .map(|p| {
                [
                    i16::from_le_bytes([p[0], p[1]]),
                    i16::from_le_bytes([p[2], p[3]]),
                    i16::from_le_bytes([p[4], p[5]]),
                ]
            })
            .collect();
        Some(Self {
            tick: be64(raw, 1)?,
            stamp: be64(raw, 9)?,
            at,
            axes,
        })
    }
}
#[derive(Default)]
struct Join {
    pending: [VecDeque<Batch>; 2],
    last: [Option<(u64, u64)>; 2],
    sequence: u64,
    gap_before_first: bool,
    cadence: crate::watch::arm_api::Cadence,
    last_pair: Option<Instant>,
}
impl Join {
    #[cfg(test)]
    fn add(&mut self, s: &Submission, ids: [u8; 2], bytes: &[u8], at: Instant) -> bool {
        let Some(records) = records(ids, bytes) else {
            return false;
        };
        self.merge(s, records, at).is_ok()
    }
    fn merge(
        &mut self,
        s: &Submission,
        records: [Option<&[u8]>; 2],
        at: Instant,
    ) -> Result<(), &'static str> {
        for (i, p) in records.into_iter().enumerate() {
            let Some(frame) = p else {
                continue;
            };
            let Some(batch) = Batch::new(frame, at) else {
                return Err("B04: Could not read one sensor batch.");
            };
            // Checking the raw tick independently avoids trusting an adjusted
            // UTC clock. Disjoint 1 ms neighborhoods make pairing unique.
            if self.pending[i].len() >= 3 {
                return Err("B05: One sensor ran ahead of the other.");
            }
            if let Some((tick, stamp)) = self.last[i] {
                if batch.tick <= tick {
                    return Err([
                        "T01: Accelerometer tick repeated or moved backwards.",
                        "T02: Gyroscope tick repeated or moved backwards.",
                    ][i]);
                }
                if batch.stamp.saturating_sub(stamp) <= 2 {
                    return Err([
                        "U08: Accelerometer UTC windows overlapped.",
                        "U09: Gyroscope UTC windows overlapped.",
                    ][i]);
                }
            }
            self.last[i] = Some((batch.tick, batch.stamp));
            self.pending[i].push_back(batch);
        }
        if self.pending.iter().any(|q| {
            q.front()
                .is_some_and(|p| at.saturating_duration_since(p.at) > MAX_AGE)
        }) {
            return Err("H06: One batch waited too long for its partner.");
        }
        while let (Some(a), Some(g)) = (self.pending[0].front(), self.pending[1].front()) {
            if a.stamp.abs_diff(g.stamp) > 1 {
                // One leading batch is possible when the two ENABLEs take
                // effect at different instants. Never bridge a mid-run gap.
                if self.sequence != 0 || self.gap_before_first {
                    return Err("U02: Sensor timestamps differ by more than 1 ms.");
                }
                self.gap_before_first = true;
                let earlier = usize::from(g.stamp < a.stamp);
                self.pending[earlier].pop_front();
                continue;
            }
            if a.axes.len() != g.axes.len() {
                return Err("B06: The two sensors sent different batch sizes.");
            }
            if !self.cadence.accept([a.stamp, g.stamp]) {
                return Err("U07: An irregular interval may indicate a missing pair.");
            }
            let received = a.at.max(g.at);
            let mut data = Vec::with_capacity(a.axes.len());
            for (k, (acc, gyro)) in a.axes.iter().zip(&g.axes).enumerate() {
                let Some(seq) = self.sequence.checked_add(1) else {
                    return Err("B07: The sensor sequence has ended.");
                };
                self.sequence = seq;
                data.push(Pair {
                    session: s.lease.session,
                    stream: s.lease.serial,
                    sequence: seq,
                    received,
                    tick: a.tick,
                    utc_ms: a.stamp,
                    gyro_tick: g.tick,
                    gyro_utc_ms: g.stamp,
                    batch_index: k as u16,
                    batch_count: a.axes.len() as u16,
                    acc: *acc,
                    gyro: *gyro,
                });
            }
            if !s.push(&data) {
                return Err("B08: The paired reader no longer accepts samples.");
            }
            #[cfg(all(feature = "vr-diagnostic-capture", not(test)))]
            crate::diagnostics::forensics::paired(s.lease.session, s.lease.serial, self.sequence, data.len(), a.tick, g.tick);
            self.last_pair = Some(received);
            self.pending[0].pop_front();
            self.pending[1].pop_front();
        }
        Ok(())
    }
}

use super::{CATALOG, Motion, QUIET, RESPONSE, Tlv};
#[cfg(test)]
use crate::watch::arm_api::ArmRequest;
use std::cell::Cell;

// ACC + GYRO are opened in that order. Closing never waits for the other
// sensor's ACK. Reserve four sequence numbers from the existing per-link
// counter even if the request is cancelled; never accept an older CSeq.
const SENSOR: [usize; 4] = [0, 1, 1, 0];
const START_BUDGET: Duration = Duration::from_millis(1050);
const STOP_BUDGET: Duration = RESPONSE;
impl Motion {
    pub(in crate::watch) fn reserve_dual(&mut self) -> Option<u16> {
        let end = self.next.checked_add(4)?;
        if end > super::LIMIT || !self.view.can_start() || self.lease.is_some() {
            return None;
        }
        let first = self.next;
        self.next = end;
        Some(first)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Catalogue,
    Op(usize),
}
#[derive(Default)]
pub(in crate::watch) struct Engine {
    job: Option<Submission>,
    phase: ArmPhase,
    list: List,
    ids: [u8; 2],
    seq: u16,
    deadline: Option<Instant>,
    quiet: Option<Instant>,
    listed: bool,
    issued: Option<Write>,
    gate: Cell<bool>,
    sent: [bool; 4],
    ack: [Option<u16>; 4],
    note: &'static str,
    diag: crate::watch::arm_api::StopDetail,
    writes: [Option<Instant>; 2],
    replies: [Option<Instant>; 2],
    bad_stop: bool,
    clean_stop: bool,
    join: Join,
    // On a single link, slots can be assigned again. A new CSeq cannot
    // disambiguate a delayed report because data frames have no CSeq.
    // Keep only these timestamp watermarks, never the previous raw values.
    high_water: [u64; 2],
    torn: Cell<bool>,
    pub(in crate::watch) blocked: bool,
}
fn delay(now: Instant, start: Option<Instant>) -> u32 {
    start.map_or(0, |t| {
        u32::try_from(now.saturating_duration_since(t).as_millis()).unwrap_or(u32::MAX)
    })
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.disconnected();
    }
}
impl Engine {
    pub(in crate::watch) fn active(&self) -> bool {
        self.job.is_some()
    }
    pub(in crate::watch) fn owns(&self, request: &Submission) -> bool {
        self.job
            .as_ref()
            .is_some_and(|j| j.lease.serial == request.lease.serial)
    }
    pub(in crate::watch) fn bound(&self, session: u64) -> bool {
        self.job
            .as_ref()
            .is_some_and(|j| j.lease.session == session)
    }
    pub(in crate::watch) fn cancel(&self) {
        if let Some(s) = &self.job {
            s.lease.cancel();
        }
    }
    fn cancelled(&self) -> bool {
        self.job.as_ref().is_none_or(|j| j.lease.cancelled())
    }
    pub(in crate::watch) fn begin(&mut self, s: Submission, first: u16, now: Instant) -> bool {
        if self.active()
            || self.blocked
            || s.lease.session == 0
            || !(super::BEGIN..=super::LIMIT - 4).contains(&first)
            || !s.lease.claim()
        {
            if self
                .job
                .as_ref()
                .is_none_or(|j| j.lease.serial != s.lease.serial)
            {
                s.lease.finish();
            }
            return false;
        }
        let high_water = self.high_water;
        *self = Self::default();
        self.high_water = high_water;
        self.job = Some(s);
        self.seq = first;
        self.deadline = Some(now + CATALOG);
        self.publish(ArmPhase::Catalogue);
        true
    }
    fn publish(&mut self, phase: ArmPhase) {
        self.phase = phase;
        if let Some(j) = &self.job {
            j.publish_view(
                phase,
                [self.ack[0] == Some(200), self.ack[1] == Some(200)],
                [self.ack[3] == Some(200), self.ack[2] == Some(200)],
                self.note,
                self.clean_stop,
                self.diag,
            );
        }
    }
    fn finish(&mut self, phase: ArmPhase, note: &'static str) {
        self.clean_stop = phase == ArmPhase::Stopped && self.note.is_empty();
        self.diag.closed = phase == ArmPhase::Stopped;
        self.note = if phase == ArmPhase::Unverified {
            self.diag.cause()
        } else {
            note
        };
        self.blocked |= phase == ArmPhase::Unverified;
        self.list = List::default();
        self.join = Join::default();
        self.issued = None;
        self.gate.set(false);
        self.publish(phase);
        if let Some(s) = self.job.take() {
            s.lease.finish();
        }
    }
    pub(in crate::watch) fn disconnected(&mut self) {
        if self.active() {
            if self.sent[0] || self.sent[1] {
                self.diag.lost = true;
                self.finish(
                    ArmPhase::Unverified,
                    "Connection lost. The watch did not confirm both stops.",
                );
            } else {
                self.finish(
                    ArmPhase::Unavailable,
                    "Connection ended before the sensors started.",
                );
            }
        }
    }
    fn stops_sent(&self) -> bool {
        (0..2).all(|i| !self.sent[i] || self.sent[3 - i])
    }
    fn stops_confirmed(&self) -> bool {
        self.stops_sent() && (0..2).all(|i| !self.sent[i] || self.ack[3 - i] == Some(200))
    }
    fn close(&mut self, now: Instant, why: &'static str) {
        if !self.active() || matches!(self.phase, ArmPhase::Stopping | ArmPhase::Tail) {
            return;
        }
        self.note = why;
        self.diag.trigger = if why.is_empty() {
            "Requested stop."
        } else {
            why
        };
        if !self.sent[0] && !self.sent[1] {
            // With an outstanding catalogue there is no CSeq to distinguish
            // delayed descriptors from a new query on the same connection.
            self.blocked |= self.listed && self.quiet.is_none_or(|at| at > now);
            self.finish(
                ArmPhase::Unavailable,
                if why.is_empty() {
                    "Cancelled before Start."
                } else {
                    why
                },
            );
            return;
        }
        // A queued cancellation is not a write. Start the ACK budget after
        // all owned DISABLEs have actually had their one send opportunity.
        self.deadline = None;
        self.join = Join::default();
        self.publish(ArmPhase::Stopping);
    }
    pub(in crate::watch) fn invalid(&mut self, now: Instant, reason: &'static str) {
        if matches!(self.phase, ArmPhase::Stopping | ArmPhase::Tail) {
            self.bad_stop = true;
            if self.diag.issue.is_empty() {
                self.diag.issue = reason;
            }
            self.note = reason;
            self.publish(self.phase);
        } else {
            if self.phase == ArmPhase::Catalogue {
                self.blocked = true;
            }
            self.close(now, reason);
        }
    }
    fn check(&mut self, now: Instant) {
        if !self.active() {
            return;
        }
        #[cfg(feature = "arm-calibration")]
        if let Some(s) = &self.job {
            s.expire_foreground(now);
        }
        if self.cancelled() {
            self.close(now, "");
        }
        if self.phase == ArmPhase::Streaming
            && self
                .join
                .last_pair
                .is_some_and(|t| now.saturating_duration_since(t) > MAX_AGE)
        {
            self.close(now, "Paired data expired.");
        }
        if self.deadline.is_some_and(|until| now >= until) {
            match self.phase {
                ArmPhase::Catalogue => self.invalid(now, "The sensor list was incomplete."),
                ArmPhase::Starting => self.close(now, "The watch did not confirm both starts."),
                ArmPhase::Waiting => self.close(now, "No paired sensor frames arrived."),
                ArmPhase::Stopping if self.stops_sent() => {
                    self.diag.timed_out = true;
                    for k in 0..2 {
                        if self.diag.sensors[k].code.is_none() {
                            self.diag.sensors[k].elapsed_ms = delay(now, self.writes[k]);
                        }
                    }
                    self.finish(ArmPhase::Unverified, "");
                }
                _ => {}
            }
        }
    }
    /// The deadline alone is insufficient: a pre-read drive, a failed read,
    /// or the first frame of a coalesced read must never certify a quiet tail.
    /// The dispatcher calls this once, after processing every returned frame.
    pub(in crate::watch) fn end_read(&mut self, now: Instant, complete: bool, discarded: bool) {
        if discarded && matches!(self.phase, ArmPhase::Stopping | ArmPhase::Tail) {
            self.invalid(now, "A discarded watch frame prevented Stop verification.");
        }
        let Some(deadline) = self.deadline else {
            return;
        };
        if self.phase != ArmPhase::Tail || now < deadline {
            return;
        }
        if !complete && !self.bad_stop {
            // A fragment can be a late sensor record OR unrelated traffic.
            // Process its continuation through the normal dispatcher. Bound
            // this by one existing receive quantum (win::bounded_io). No
            // additional command, retries, or extension of the ACK deadline.
            if now.saturating_duration_since(deadline) < Duration::from_millis(250) {
                return;
            }
            self.invalid(
                now,
                "An incomplete watch packet prevented Stop verification.",
            );
        }
        if self.bad_stop || !self.stops_confirmed() {
            self.finish(
                ArmPhase::Unverified,
                "Sensor data or an unexpected reply followed Stop.",
            );
        } else {
            let note = if self.note.is_empty() {
                "Stop acknowledged."
            } else {
                self.note
            };
            self.finish(ArmPhase::Stopped, note);
        }
    }
    fn make(&self, w: Write) -> Tlv {
        match w {
            Write::Catalogue => super::sync_request(),
            Write::Op(i) => super::control(self.ids[SENSOR[i]], i < 2, self.seq + i as u16),
        }
    }
    pub(in crate::watch) fn step(&mut self, now: Instant, allow_open: bool) -> Option<Tlv> {
        self.check(now);
        if !self.active() || self.issued.is_some() {
            return None;
        }
        if self.phase == ArmPhase::Catalogue
            && self.quiet.is_some_and(|due| now >= due)
            && allow_open
        {
            let Some(ids) = slots(&self.list) else {
                // This complete, quiet catalogue can still be valid for
                // single-sensor diagnostics. No ENABLE was attempted.
                self.close(now, "No unique ACC and GYRO pair in this catalogue.");
                return None;
            };
            self.ids = ids;
            self.list = List::default();
            self.deadline = Some(now + START_BUDGET);
            self.publish(ArmPhase::Starting);
        }
        let write = match self.phase {
            ArmPhase::Catalogue if !self.listed && allow_open => Write::Catalogue,
            ArmPhase::Starting if allow_open => Write::Op((0..2).find(|i| !self.sent[*i])?),
            ArmPhase::Stopping => Write::Op((2..4).find(|i| self.sent[3 - *i] && !self.sent[*i])?),
            _ => return None,
        };
        self.issued = Some(write);
        self.gate.set(true);
        Some(self.make(write))
    }
    pub(in crate::watch) fn permits(&self, raw: &[u8]) -> bool {
        let Some(w) = self.issued else {
            return false;
        };
        if !matches!(w, Write::Op(2 | 3)) && self.cancelled() {
            return false;
        }
        self.gate.get() && self.make(w).serialize() == raw && self.gate.replace(false)
    }
    pub(in crate::watch) fn abort_before_write(&self) -> bool {
        self.cancelled() && !matches!(self.issued, Some(Write::Op(2 | 3)))
    }
    // send_until distinguishes an entirely unwritten request from a
    // damaged frame boundary. Only an intact channel may carry cleanup.
    pub(in crate::watch) fn write_outcome(&self, out: Result<bool, ()>) -> Result<(), String> {
        match out {
            Ok(true) => Ok(()),
            Ok(false) => {
                if !matches!(self.issued, Some(Write::Op(2 | 3))) {
                    self.gate.set(true); // no Start bytes => no unowned Stop
                }
                Err("Sensor command not written.".into())
            }
            Err(()) => {
                self.torn.set(true);
                Err("Sensor connection interrupted.".into())
            }
        }
    }
    pub(in crate::watch) fn torn(&self) -> bool {
        self.torn.get()
    }
    pub(in crate::watch) fn sent(&mut self, ok: bool, now: Instant) {
        let Some(op) = self.issued.take() else {
            return;
        };
        // An unconsumed gate means no byte could have left this process.
        if self.gate.replace(false) {
            if matches!(op, Write::Op(2 | 3)) {
                self.disconnected();
            } else {
                self.close(now, "Cancelled before send.");
            }
            return;
        }
        match op {
            Write::Catalogue => self.listed = true,
            Write::Op(i) => {
                self.sent[i] = true; // attempted, even on ambiguous write
                let k = SENSOR[i];
                let lane = &mut self.diag.sensors[k];
                if i < 2 {
                    lane.required = true;
                } else {
                    lane.tried = true;
                    lane.written = ok;
                    self.writes[k] = Some(now);
                }
            }
        }
        if !ok {
            self.invalid(now, "The sensor command could not be confirmed.");
        }
        if self.phase == ArmPhase::Stopping && self.stops_sent() && self.deadline.is_none() {
            self.deadline = Some(now + STOP_BUDGET);
        }
    }
    fn header(&self, raw: &[u8]) -> Option<(usize, u16)> {
        if raw.len() > 4096 {
            return None;
        }
        let (seq, code) =
            super::response(raw, self.ids[0]).or_else(|| super::response(raw, self.ids[1]))?;
        let i = usize::from(seq.checked_sub(self.seq)?);
        let id = self.ids[*SENSOR.get(i)?];
        super::response(raw, id)?;
        Some((i, code))
    }
    fn control(&mut self, b: &[u8], now: Instant) {
        let Some((i, code)) = self.header(b) else {
            let reason =
                match super::response(b, self.ids[0]).or_else(|| super::response(b, self.ids[1])) {
                    Some((seq, _)) if seq.checked_sub(self.seq).is_some_and(|n| n < 4) => {
                        "Reply did not match the sensor."
                    }
                    Some(_) => "Reply did not match this command sequence.",
                    None => "Unreadable or conflicting sensor reply.",
                };
            self.invalid(now, reason);
            return;
        };
        if matches!(self.phase, ArmPhase::Stopping | ArmPhase::Tail) && i < 2 {
            // A late Start cannot satisfy or suppress either Stop.
            let slot = &mut self.diag.sensors[SENSOR[i]];
            slot.late_starts = slot.late_starts.saturating_add(1);
            return;
        }
        if !self.sent[i] || self.ack[i].is_some() || (i < 2) != (self.phase == ArmPhase::Starting) {
            if i >= 2 && self.ack[i].is_some() {
                let slot = &mut self.diag.sensors[SENSOR[i]];
                slot.duplicates = slot.duplicates.saturating_add(1);
                self.invalid(now, "Repeated Stop reply.");
            } else {
                self.invalid(now, "Unexpected sensor reply.");
            }
            return;
        }
        self.ack[i] = Some(code);
        if i >= 2 {
            let k = SENSOR[i];
            self.replies[k] = Some(now);
            self.diag.sensors[k].code = Some(code);
            self.diag.sensors[k].elapsed_ms = delay(now, self.writes[k]);
        }
        if code != 200 {
            self.invalid(
                now,
                if i < 2 {
                    "Start declined."
                } else {
                    ["Accelerometer declined Stop.", "Gyroscope declined Stop."][SENSOR[i]]
                },
            );
            return;
        }
        if self.phase == ArmPhase::Starting && self.ack[..2] == [Some(200); 2] {
            self.deadline = Some(now + START_BUDGET);
            self.publish(ArmPhase::Waiting);
        } else if self.phase == ArmPhase::Stopping && self.stops_confirmed() {
            self.deadline = Some(now + QUIET);
            self.publish(ArmPhase::Tail);
        } else {
            self.publish(self.phase);
        }
    }
    pub(in crate::watch) fn input(&mut self, cid: u8, raw: &[u8], now: Instant) {
        self.check(now);
        if !self.active() {
            return;
        }
        if self.phase == ArmPhase::Catalogue {
            if cid != 2 || !self.listed || raw.get(1) != Some(&1) {
                self.invalid(now, "Another sensor stream is active.");
                return;
            }
            self.list.ingest(raw);
            let l = &self.list;
            if l.unknown > 0
                || l.conflict
                || l.seen != l.rows.len()
                || l.seen > 125
                || l.expected.is_some_and(|n| n == 0 || n > 125 || n < l.seen)
            {
                self.invalid(now, "Invalid sensor catalogue.");
                return;
            }
            if l.complete() {
                self.quiet = Some(now + QUIET);
            }
            return;
        }
        if cid == 2 {
            self.control(raw, now);
            return;
        }
        let Some(parts) = records(self.ids, raw) else {
            #[cfg(all(feature = "vr-diagnostic-capture", not(test)))]
            if let Some(s) = &self.job {
                crate::diagnostics::forensics::motion_rejected(s.lease.session, s.lease.serial, raw.len());
            }
            self.invalid(now, "Unrecognized motion frame.");
            return;
        };
        match self.phase {
            ArmPhase::Starting => {} // never expose samples before both replies
            ArmPhase::Waiting | ArmPhase::Streaming => {
                let Some(s) = &self.job else {
                    return;
                };
                for (i, p) in parts.iter().enumerate() {
                    #[cfg(all(feature = "vr-diagnostic-capture", not(test)))]
                    if let Some(batch) = p.and_then(|frame| Batch::new(frame, now)) {
                        crate::diagnostics::forensics::sensor(s.lease.session, s.lease.serial, i, batch.tick, batch.stamp, &batch.axes);
                    }
                    if let Some(stamp) = p.and_then(|bytes| be64(bytes, 9)) {
                        if stamp <= self.high_water[i] {
                            self.close(
                                now,
                                [
                                    "U03: Accelerometer UTC repeated or moved backwards.",
                                    "U04: Gyroscope UTC repeated or moved backwards.",
                                ][i],
                            );
                            return;
                        }
                        self.high_water[i] = stamp;
                    }
                }
                if let Err(why) = self.join.merge(s, parts, now) {
                    self.close(now, why);
                } else if self.join.last_pair.is_some() {
                    self.deadline = None;
                    self.publish(ArmPhase::Streaming);
                }
            }
            ArmPhase::Stopping | ArmPhase::Tail => {
                for (i, p) in parts.iter().enumerate() {
                    if p.is_none() {
                        continue;
                    }
                    let lane = &mut self.diag.sensors[i];
                    if self.ack[3 - i] == Some(200) {
                        lane.after_ack = lane.after_ack.saturating_add(1);
                        lane.last_after_ms = delay(now, self.replies[i]);
                        if self.phase == ArmPhase::Tail {
                            lane.in_tail = lane.in_tail.saturating_add(1);
                        }
                    } else {
                        lane.before_ack = lane.before_ack.saturating_add(1);
                    }
                }
                if parts
                    .iter()
                    .enumerate()
                    .any(|(i, b)| b.is_some() && self.ack[3 - i] == Some(200))
                {
                    self.invalid(now, "Data arrived after Stop acknowledgement.");
                }
            }
            _ => {}
        }
    }
}
#[cfg(test)]
#[path = "arm_tests.rs"]
pub(crate) mod tests;
