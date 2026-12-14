//! Manual call-style pattern. Owns the pre-existing D3 "incoming / off-hook /
//! idle / dismiss" notification sequence. There is no phone call, pairing,
//! automatic touch mapping, signal-strength change or physical motor ACK here.
use super::{Ctx, Packet, Session, WatchCmd, WatchControl, d3, proto, unix_millis, unix_secs};
use crate::call::{
    Pattern,
    timer::{CallKey, CallTimer, Effect, Outcome, State},
};
use crate::contact::ContactDelivery;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const UNAVAILABLE: &str = "Watch service unavailable. Restart Pulse.";
const PENDING: &str = "Another call test is pending.";
const LOST: &str = "Watch connection changed. Stop not verified.";
const MAX_POLL: Duration = Duration::from_millis(12);

/// The queue and the worker share just this revocable capability. No worker
/// reads user input again during a pattern. Dropping the last owner releases it.
#[derive(Debug, Default)]
pub(super) struct Admission(Mutex<Option<(u64, Weak<AtomicBool>)>>);
impl Admission {
    fn reserve(&self, session: u64) -> Result<Arc<AtomicBool>, &'static str> {
        let mut slot = self.0.lock().map_err(|_| UNAVAILABLE)?;
        if session == 0
            || slot
                .as_ref()
                .is_some_and(|(_, old)| old.strong_count() != 0)
        {
            return Err(PENDING);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some((session, Arc::downgrade(&cancel)));
        Ok(cancel)
    }
    pub(super) fn cancel(&self, expected: Option<u64>) -> bool {
        let Ok(slot) = self.0.lock() else {
            return false;
        };
        let Some((generation, token)) = slot.as_ref() else {
            return false;
        };
        if expected.is_some_and(|s| s != *generation) {
            return false;
        }
        if let Some(t) = token.upgrade() {
            t.store(true, Ordering::Release);
            return true;
        }
        false
    }
    fn pending(&self) -> bool {
        self.0.lock().is_ok_and(|s| {
            s.as_ref()
                .is_some_and(|(_, token)| token.strong_count() != 0)
        })
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Request {
    session: u64,
    cancel: Arc<AtomicBool>,
    pattern: Pattern,
    permit: ContactDelivery,
}
impl WatchControl {
    pub(crate) fn try_call(
        &self,
        permit: ContactDelivery,
        session: u64,
        pattern: Pattern,
    ) -> Result<(), &'static str> {
        let cancel = self.pulse.reserve(session)?;
        self.tx
            .send(WatchCmd::CallPulse(Request {
                session,
                cancel,
                pattern,
                permit,
            }))
            .map_err(|_| UNAVAILABLE)
    }
    pub(crate) fn retry_call_stop(&self, key: CallKey) -> Result<(), &'static str> {
        let token = self.pulse.reserve(key.session)?;
        self.tx
            .send(WatchCmd::RetryCallStop(key, token))
            .map_err(|_| UNAVAILABLE)
    }
    pub(crate) fn cancel_call(&self, expected: Option<u64>) -> bool {
        self.pulse.cancel(expected)
    }
    pub(crate) fn call_queued(&self) -> bool {
        self.pulse.pending()
    }
}

use crate::call::session_trace::{Observation, ResultKind, Stage};

// Incoming 02/01 is not the outgoing notification TLV. In a D3 reply the
// two-byte 02 is the short notification ID, 03 is a single-byte call state,
// and 7F is the result. Tag 04, when present, identifies the sender package.
// The opaque 05 is not a reliable time or generation. No 1A echo is required.
fn classify(pkt: &Packet, key: CallKey, kind: u8, uncertain: bool) -> ResultKind {
    use ResultKind::*;
    if (pkt.sid, pkt.cid) != (2, 1) || pkt.is_encrypted() {
        return Malformed;
    }
    let Some(t) = &pkt.tlv else {
        return Malformed;
    };
    if [1, 2, 3, 4, 0x1a, 0x7f]
        .into_iter()
        .any(|tag| t.items.iter().filter(|(k, _)| *k == tag).count() > 1)
    {
        return Multiple;
    }
    let short = (key.id as u16).to_be_bytes();
    if let Some(id) = t.get(2) {
        if id.len() != 2 {
            return Malformed;
        }
        if id != short {
            return OtherId;
        }
    }
    if t.get(1).is_some_and(|id| id != short)
        || t.get(0x1a).is_some_and(|id| id != key.id.to_be_bytes())
    {
        return OtherId;
    }
    if let Some(step) = t.get(3) {
        if step.len() != 1 {
            return Malformed;
        }
        if step != [kind] {
            return OtherStage;
        }
    }
    if t.get(4).is_some_and(|app| app != b"com.android.incallui") {
        return WrongApp;
    }
    let Some(code) = t.get(0x7f) else {
        return MissingResult;
    };
    if code.len() != 4 {
        return Malformed;
    }
    let ok = d3::check_d3_code(pkt).is_ok();
    if t.get(2).is_some() && t.get(3).is_some() {
        return if ok { Matched } else { Refused };
    }
    // A clean ordered exchange may report only 7F, or 7F + the short ID.
    // These are not enough to continue a pattern. Once a response is late,
    // a bare OK cannot distinguish Start from either End or Idle.
    if uncertain || t.items.iter().any(|(tag, _)| !matches!(*tag, 2 | 0x7f)) {
        return if ok { UnlinkedOk } else { UnlinkedRefusal };
    }
    if ok { Ordered } else { Refused }
}

#[cfg(test)]
fn outcome(pkt: &Packet, key: CallKey, kind: u8, uncertain: bool) -> Outcome {
    match classify(pkt, key, kind, uncertain) {
        ResultKind::Matched | ResultKind::Ordered => Outcome::Accepted,
        ResultKind::Refused => Outcome::Rejected,
        _ => Outcome::Unknown,
    }
}
enum Incoming {
    Single(Packet),
    Multiple,
}

trait Channel {
    fn now(&self) -> Instant;
    fn generation(&self) -> u64;
    fn cancelled(&self) -> bool;
    fn publish(&mut self, status: &'static str, key: Option<CallKey>);
    fn write(&mut self, key: CallKey, kind: u8, end: Instant) -> bool;
    fn dismiss(&mut self, key: CallKey, end: Instant) -> bool;
    fn receive(&mut self, wait: Duration) -> Result<Option<Incoming>, ()>;
    fn note(&mut self, phase: Stage, observation: Observation);
}
struct Driver<'a, 'b, 'c> {
    s: &'a mut Session,
    ctx: &'a mut Ctx<'b>,
    cancel: &'c AtomicBool,
    ticket: Option<u64>,
    broken: bool,
}

/// Test against a fake monotonic clock. The same absolute deadline covers
/// *all* RFCOMM fragments, short writes and WSAEWOULDBLOCK cycles. Return
/// Err after a partial transmission: that stream must not parse a new frame.
pub(super) fn send_until(
    frames: &[Vec<u8>],
    end: Instant,
    mut now: impl FnMut() -> Instant,
    mut canceled: impl FnMut() -> bool,
    mut put: impl FnMut(&[u8]) -> Result<usize, ()>,
    mut wait: impl FnMut(Duration) -> Result<(), ()>,
) -> Result<bool, ()> {
    let mut partial = false;
    for frame in frames {
        let mut bytes = frame.as_slice();
        while !bytes.is_empty() {
            let left = end.saturating_duration_since(now());
            if left.is_zero() || canceled() {
                return if partial { Err(()) } else { Ok(false) };
            }
            let n = put(bytes)?;
            if n == 0 {
                wait(left.min(MAX_POLL))?;
            } else {
                partial = true;
                bytes = bytes.get(n..).ok_or(())?;
            }
        }
    }
    Ok(true)
}

impl Driver<'_, '_, '_> {
    fn send_call(&mut self, cid: u8, body: &proto::Tlv, deadline: Instant, start: bool) -> bool {
        if self.broken || !d3::may_send(2, cid, true) {
            return false;
        }
        let Some(key) = self.s.key.as_deref() else {
            return false;
        };
        let Ok(payload) = proto::encrypt_body(&body.serialize(), key, self.s.link.uses_gcm())
        else {
            return false;
        };
        let frames = match cid {
            1 => proto::serialize_sliced(2, 1, &payload, self.s.slice_size()),
            6 => vec![proto::serialize_unsliced(2, 6, &payload)],
            _ => return false,
        };
        let sock = &self.s.rfcomm;
        let result = send_until(
            &frames,
            deadline,
            Instant::now,
            || start && self.cancelled(),
            |slice| sock.try_call_write(slice),
            |budget| sock.call_writable(budget),
        );
        match result {
            Ok(ok) => ok,
            Err(()) => {
                self.broken = true;
                false
            }
        }
    }
}
impl Channel for Driver<'_, '_, '_> {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn generation(&self) -> u64 {
        if self.broken {
            return 0;
        }
        self.ctx
            .snap
            .link
            .connected()
            .map_or(0, |w| w.layout_session)
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
            || self.ctx.stop.load(Ordering::Acquire)
            || self.ctx.cancel_connect.load(Ordering::Acquire)
            || self.ctx.live_hr.ticket() != self.ticket
    }
    fn publish(&mut self, status: &'static str, key: Option<CallKey>) {
        if let Some(w) = self.ctx.snap.link.connected_mut()
            && (w.call_id != key.map(|k| k.id) || w.call_status != status)
        {
            w.call_id = key.map(|k| k.id);
            w.call_status = status;
            self.ctx.push();
        }
    }
    fn write(&mut self, key: CallKey, kind: u8, end: Instant) -> bool {
        if self.generation() != key.session || (kind == 1 && self.cancelled()) {
            return false;
        }
        let tlv = proto::build_call_state(key.id, kind, unix_secs(), unix_millis());
        self.send_call(1, &tlv, end, kind == 1)
    }
    fn note(&mut self, phase: Stage, observation: Observation) {
        // Use the existing structured reply classification, never the ID,
        // app name, vibration pattern, payload, or diagnostic timing.
        let op = match phase {
            Stage::Start => super::Op::Start,
            Stage::End => super::Op::Stop,
            Stage::Idle => super::Op::Stop,
            Stage::Dismiss => super::Op::Delete,
        };
        let outcome = match observation.result {
            ResultKind::Matched => super::Out::Acknowledged,
            ResultKind::Refused => super::Out::Rejected,
            ResultKind::Timeout => super::Out::Timeout,
            ResultKind::Canceled => super::Out::Cancelled,
            ResultKind::LinkLost => super::Out::Disconnected,
            ResultKind::Sent => super::Out::Sent,
            ResultKind::NotSent => super::Out::Skipped,
            _ => super::Out::Unverified,
        };
        super::record(super::Sub::CallPulse, op, outcome);
        if let Some(w) = self.ctx.snap.link.connected_mut() {
            w.call_trace.note(phase, observation);
        }
    }
    fn dismiss(&mut self, key: CallKey, end: Instant) -> bool {
        self.generation() == key.session
            && self.send_call(6, &proto::build_delete_notification(key.id), end, false)
    }
    fn receive(&mut self, wait: Duration) -> Result<Option<Incoming>, ()> {
        let mut raw = [0u8; 4096];
        let Ok(n) = self.s.rfcomm.read_call(&mut raw, wait) else {
            self.broken = true;
            return Err(());
        };
        let frames = self
            .s
            .parser
            .feed(raw.get(..n).ok_or(())?)
            .into_iter()
            .map(|pkt| proto::decrypt_packet(pkt, self.s.key.as_deref(), self.s.link.uses_gcm()))
            .collect::<Vec<_>>();
        let mut reply = None;
        for packet in frames {
            match (packet.sid, packet.cid) {
                (2, 1) if reply.is_none() => reply = Some(Incoming::Single(packet)),
                (2, 1) => reply = Some(Incoming::Multiple),
                (2, 2 | 3 | 5) => self.cancel.store(true, Ordering::Release),
                // Do not block a Stop waiting for media, weather, app icon
                // replies or unrelated commands. Live HR keeps its own gate.
                (0x19, 3 | 5) => self.s.on_unsolicited(packet, self.ctx),
                // Keep the user's call sequence and its Stop deadline intact.
                // Latch removal only; release HR at the next free exchange.
                (0x34, 1) => self.s.latch_wrist(&packet, self.ctx),
                _ => {}
            }
        }
        Ok(reply)
    }
}

pub(super) fn allowed_during_stop(cmd: &WatchCmd) -> bool {
    matches!(
        cmd,
        WatchCmd::RetryCallStop(..) | WatchCmd::FindWatch(false)
    )
}
impl Session {
    pub(super) fn pump_while_waiting_for_stop(&mut self) -> Result<Vec<Packet>, String> {
        let mut bytes = [0u8; 4096];
        let n = self
            .rfcomm
            .read_call(&mut bytes, MAX_POLL)
            .map_err(|()| "Watch link lost. Stop not confirmed.".to_owned())?;
        let key = self.key.as_deref();
        let gcm = self.link.uses_gcm();
        Ok(self
            .parser
            .feed(bytes.get(..n).unwrap_or_default())
            .into_iter()
            .map(|p| proto::decrypt_packet(p, key, gcm))
            .collect())
    }
}
/// One absolute deadline for the write and all reply candidates. A nonmatch
/// may not count as success, but it is not the same thing as receiving nothing.
fn exchange(
    io: &mut impl Channel,
    key: CallKey,
    kind: u8,
    end: Instant,
    ambiguous: &mut bool,
    ordered: &mut bool,
) -> Option<Outcome> {
    use ResultKind::*;
    let started = io.now();
    let phase = match kind {
        1 => Stage::Start,
        12 => Stage::End,
        _ => Stage::Idle,
    };
    let start = kind == 1;
    let record = |io: &mut dyn Channel, r: ResultKind, t: Instant| {
        io.note(
            phase,
            Observation::new(r, t.saturating_duration_since(started)),
        );
    };
    if io.generation() != key.session || (start && io.cancelled()) || started >= end {
        let reason = if io.generation() != key.session {
            LinkLost
        } else if start && io.cancelled() {
            Canceled
        } else {
            NotSent
        };
        record(io, reason, started);
        return None;
    }
    if !io.write(key, kind, end) {
        let now = io.now();
        let reason = if io.generation() != key.session {
            LinkLost
        } else if start && io.cancelled() {
            Canceled
        } else {
            NotSent
        };
        record(io, reason, now);
        return None;
    }
    let mut observation = None;
    loop {
        let now = io.now();
        let left = end.saturating_duration_since(now);
        if io.generation() != key.session {
            observation = Some((LinkLost, now));
            break;
        }
        if start && io.cancelled() {
            observation.get_or_insert((Canceled, now));
            break;
        }
        if left.is_zero() {
            break;
        }
        let candidate = match io.receive(left.min(MAX_POLL)) {
            Ok(Some(Incoming::Single(pkt))) => classify(&pkt, key, kind, *ambiguous),
            Ok(Some(Incoming::Multiple)) => Multiple,
            Ok(None) => continue,
            Err(()) => {
                observation = Some((LinkLost, io.now()));
                break;
            }
        };
        let observed = io.now();
        if io.generation() != key.session {
            observation = Some((LinkLost, observed));
            break;
        }
        if observed > end {
            observation = Some((Late, observed));
            break;
        }
        match candidate {
            Matched | Ordered | Refused => {
                // Even if a specific reply follows a spurious one, no later
                // Start may be authorized by a confused exchange.
                *ordered |= candidate == Ordered || observation.is_some();
                record(io, candidate, observed);
                return Some(if candidate == Refused {
                    Outcome::Rejected
                } else {
                    Outcome::Accepted
                });
            }
            _ => {
                *ambiguous = true;
                observation.get_or_insert((candidate, observed));
                // Keep the remaining deadline for an exact match; never
                // extend On in order to wait for the watch.
            }
        }
    }
    *ambiguous = true;
    let (result, at) = observation.unwrap_or((Timeout, io.now()));
    record(io, result, at);
    Some(Outcome::Unknown)
}

/// A scheduled command is never posted back to the mpsc queue. On a
/// cancellation the only allowed writes are cleanup for the current ID.
fn drive(
    io: &mut impl Channel,
    timer: &mut CallTimer,
    first: Effect,
    ambiguous: &mut bool,
) -> Result<&'static str, &'static str> {
    let session = first.key().session;
    let mut pending = Some(first);
    let mut cancelled = false;
    let mut started = false;
    let mut start_problem = None;
    let mut ordered = false;
    'run: loop {
        if io.generation() != session {
            timer.disconnect();
            return Err(LOST);
        }
        let now = io.now();
        if io.cancelled() && !cancelled {
            cancelled = true;
            // Do not discard an already generated Stop. Calling stop twice
            // while a Stop is in flight must not create another write.
            if !matches!(pending, Some(Effect::Stop(..))) {
                if matches!(pending, Some(Effect::Start(..))) && !started {
                    timer.abort_unwritten();
                    break 'run;
                }
                pending = timer.stop(session, now);
            } else {
                let _ = timer.stop(session, now);
            }
        }
        let effect = pending.take().or_else(|| timer.poll(session, now));
        if let Some(effect) = effect {
            let key = effect.key();
            let Some(until) = timer.next_due() else { break };
            let reply = match effect {
                Effect::Start(..) => {
                    if io.cancelled() || !timer.is_current(effect, io.generation(), io.now()) {
                        timer.abort_unwritten();
                        break;
                    }
                    started = true;
                    let Some(reply) = exchange(
                        io,
                        key,
                        1,
                        until.min(io.now() + Duration::from_millis(900)),
                        ambiguous,
                        &mut ordered,
                    ) else {
                        if io.generation() != session {
                            timer.disconnect();
                            return Err(LOST);
                        }
                        timer.abort_unwritten();
                        break;
                    };
                    if reply != Outcome::Accepted {
                        start_problem = Some(reply);
                    }
                    reply
                }
                Effect::Stop(..) => {
                    io.publish(timer.status(), Some(key));
                    let off = exchange(
                        io,
                        key,
                        12,
                        until.min(io.now() + Duration::from_millis(350)),
                        ambiguous,
                        &mut ordered,
                    );
                    // Even an ambiguous start or failed off-hook must be
                    // followed by the same-ID idle message, never another start.
                    // Leave the final cleanup a polling slice even if Idle never
                    // responds. Never extend the timer's common hard deadline.
                    let idle_end = until.checked_sub(MAX_POLL * 2).unwrap_or(until);
                    let idle = exchange(io, key, 13, idle_end, ambiguous, &mut ordered);
                    let since = io.now();
                    let sent = io.generation() == session
                        && since < until
                        && (off.is_some() || idle.is_some())
                        && io.dismiss(key, until);
                    io.note(
                        Stage::Dismiss,
                        Observation::new(
                            if sent {
                                ResultKind::Sent
                            } else {
                                ResultKind::NotSent
                            },
                            io.now().saturating_duration_since(since),
                        ),
                    );
                    started = false;
                    if off == Some(Outcome::Accepted)
                        && idle == Some(Outcome::Accepted)
                        && sent
                        && io.now() < until
                    {
                        Outcome::Accepted
                    } else {
                        Outcome::Unknown
                    }
                }
            };
            if io.generation() != session {
                timer.disconnect();
                return Err(LOST);
            }
            if ordered {
                timer.suppress_tail();
            }
            timer.ack(effect, reply, io.now());
            // A cancellation concurrent with the second Stop is not a
            // third, explicit Retry. Only RetryCallStop may leave Failure.
            if timer.state() == State::Failure {
                break;
            }
            if timer.active().is_some() {
                io.publish(timer.status(), timer.active());
            }
            continue;
        }
        if timer.active().is_some() {
            io.publish(timer.status(), timer.active());
        }
        if matches!(timer.state(), State::Idle | State::Failure) {
            break;
        }
        let Some(deadline) = timer.next_due() else {
            break;
        };
        let wait = deadline.saturating_duration_since(io.now()).min(MAX_POLL);
        if !wait.is_zero() {
            match io.receive(wait) {
                Ok(Some(_)) => {
                    // A late unsolicited result cannot authorize the next ID.
                    *ambiguous = true;
                    pending = timer.stop(session, io.now());
                }
                Ok(None) => {}
                Err(()) => {
                    timer.disconnect();
                    return Err(LOST);
                }
            }
        }
    }
    let final_status = match (start_problem, timer.state(), timer.status()) {
        (Some(Outcome::Rejected), State::Idle, "Stop acknowledged") => {
            "Start rejected. Stop acknowledged."
        }
        (Some(Outcome::Unknown), State::Idle, "Stop acknowledged") => {
            "Start unconfirmed. Stop acknowledged."
        }
        (Some(Outcome::Rejected), State::Failure, _) => "Start rejected. Stop not verified.",
        (Some(Outcome::Unknown), State::Failure, _) => "Start and Stop not verified.",
        (None, State::Idle, "Stop acknowledged") if ordered => "OK by order. No further pulses.",
        _ => timer.status(),
    };
    io.publish(final_status, timer.active());
    if timer.state() == State::Failure {
        Err(final_status)
    } else {
        Ok(final_status)
    }
}

impl Session {
    fn drive_pattern(
        &mut self,
        ctx: &mut Ctx<'_>,
        effect: Effect,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let mut timer = std::mem::take(&mut self.call_timer);
        let mut ambiguous = self.call_ambiguous;
        let ticket = ctx.live_hr.ticket();
        let mut wire = Driver {
            s: self,
            ctx,
            cancel,
            ticket,
            broken: false,
        };
        let result = drive(&mut wire, &mut timer, effect, &mut ambiguous);
        if wire.broken {
            wire.publish(LOST, None);
            wire.s.reset_link = true;
        }
        self.call_ambiguous = ambiguous;
        self.call_timer = timer;
        result.map(str::to_owned).map_err(str::to_owned)
    }
    pub(super) fn call_pulse(&mut self, req: Request, ctx: &mut Ctx<'_>) -> Result<String, String> {
        ctx.snap.link.check_contact_session(req.session)?;
        if req.cancel.load(Ordering::Acquire)
            || ctx.stop.load(Ordering::Acquire)
            || ctx.cancel_connect.load(Ordering::Acquire)
            || !req.permit.valid_at(Instant::now())
        {
            return Err("Call test canceled or expired. No start sent.".into());
        }
        let id = self
            .notif_seq
            .checked_add(1)
            .ok_or("Call notification IDs exhausted")?;
        let key = CallKey {
            session: req.session,
            id,
        };
        let p = req.pattern;
        let final_id = id
            .checked_add(p.repeats.saturating_sub(1))
            .ok_or("Call notification IDs exhausted")?;
        let first = self.call_timer.arm(
            key,
            Instant::now(),
            p.on_ms,
            p.gap_ms,
            p.repeats,
            // The common touch gate owns a single cooldown per user
            // gesture. Individual pulses must not create another cooldown.
            0,
        )?;
        self.notif_seq = final_id;
        self.drive_pattern(ctx, first, &req.cancel)
    }
    pub(super) fn retry_call_stop(
        &mut self,
        key: CallKey,
        token: &AtomicBool,
        ctx: &mut Ctx<'_>,
    ) -> Result<String, String> {
        if self.call_timer.active() != Some(key)
            || !ctx
                .snap
                .link
                .connected()
                .is_some_and(|w| w.layout_session == key.session && w.call_id == Some(key.id))
        {
            return Err("The call test changed. No command sent.".into());
        }
        let stop = self
            .call_timer
            .stop_key(key, Instant::now())
            .ok_or("Stop pending. Wait for a reply.")?;
        self.drive_pattern(ctx, stop, token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Tlv;
    use std::collections::VecDeque;
    #[derive(Debug, Clone, Copy)]
    enum Answer {
        Ack,
        Reject,
        Silence,
        Malformed,
        Stale,
        Wrong,
        Bare,
        Id,
        Historical,
        PriorPhase,
    }
    struct Fake {
        t: Instant,
        zero: Instant,
        generation: u64,
        cancel_at: Option<Duration>,
        disconnect_at: Option<Duration>,
        answers: VecDeque<Answer>,
        incoming: Option<Packet>,
        delay_first: bool,
        blocked: bool,
        backpressure: bool,
        read_fail: bool,
        writes: Vec<(u32, u8, u64)>,
        states: Vec<(&'static str, Option<u32>)>,
        trace: crate::call::session_trace::Trace,
    }
    const KEY: CallKey = CallKey {
        session: 33,
        id: 65_535,
    };
    fn ack(key: CallKey, kind: u8) -> Tlv {
        historical(key, kind)
    }
    fn packet(t: Tlv) -> Packet {
        Packet {
            sid: 2,
            cid: 1,
            tlv: Some(t),
        }
    }
    impl Fake {
        fn new() -> Self {
            let t = Instant::now();
            Self {
                t,
                zero: t,
                generation: KEY.session,
                cancel_at: None,
                disconnect_at: None,
                answers: VecDeque::new(),
                incoming: None,
                delay_first: false,
                blocked: false,
                backpressure: false,
                read_fail: false,
                writes: vec![],
                states: vec![],
                trace: Default::default(),
            }
        }
        fn elapsed(&self) -> Duration {
            self.t - self.zero
        }
        fn play(
            &mut self,
            n: u32,
            gap: u32,
        ) -> (CallTimer, Result<&'static str, &'static str>, bool) {
            let mut timer = CallTimer::default();
            let first = timer.arm(KEY, self.t, 100, gap, n, 0).unwrap();
            let mut uncertain = false;
            let result = drive(self, &mut timer, first, &mut uncertain);
            (timer, result, uncertain)
        }
        fn count(&self, k: u8) -> usize {
            self.writes.iter().filter(|(_, code, _)| *code == k).count()
        }
    }
    impl Channel for Fake {
        fn now(&self) -> Instant {
            self.t
        }
        fn generation(&self) -> u64 {
            self.generation + u64::from(self.disconnect_at.is_some_and(|d| self.elapsed() >= d))
        }
        fn cancelled(&self) -> bool {
            self.cancel_at.is_some_and(|d| self.elapsed() >= d)
        }
        fn publish(&mut self, status: &'static str, key: Option<CallKey>) {
            self.states.push((status, key.map(|k| k.id)))
        }
        fn write(&mut self, key: CallKey, kind: u8, end: Instant) -> bool {
            assert!(self.t < end);
            assert_eq!(key.session, self.generation());
            assert!(kind != 1 || !self.cancelled());
            assert!(self.writes.len() < 100);
            self.writes
                .push((key.id, kind, self.elapsed().as_millis() as u64));
            if self.backpressure && kind != 1 {
                self.t = end;
                return false;
            }
            if self.blocked {
                return false;
            }
            self.incoming = match self.answers.pop_front().unwrap_or(Answer::Ack) {
                Answer::Historical => Some(packet(historical(key, kind))),
                Answer::PriorPhase => {
                    Some(packet(historical(key, if kind == 12 { 1 } else { 12 })))
                }
                Answer::Id => Some(legacy_reply(key)),
                Answer::Ack => Some(packet(ack(key, kind))),
                Answer::Reject => Some(packet(Tlv::new().u32(0x7f, 1))),
                Answer::Silence => None,
                Answer::Malformed => Some(packet(Tlv::new())),
                Answer::Stale => Some(packet(ack(
                    CallKey {
                        id: key.id - 1,
                        ..key
                    },
                    kind,
                ))),
                Answer::Wrong => Some(packet(ack(key, kind.wrapping_add(1)))),
                Answer::Bare => Some(packet(Tlv::new().u32(0x7f, 0))),
            };
            true
        }
        fn note(&mut self, phase: Stage, observation: Observation) {
            self.trace.note(phase, observation);
        }
        fn dismiss(&mut self, key: CallKey, end: Instant) -> bool {
            assert!(self.t < end);
            assert_eq!(key.session, self.generation());
            self.writes
                .push((key.id, 6, self.elapsed().as_millis() as u64));
            true
        }
        fn receive(&mut self, wait: Duration) -> Result<Option<Incoming>, ()> {
            if self.read_fail {
                self.generation = 0;
                return Err(());
            }
            assert!(wait <= MAX_POLL);
            self.t += if std::mem::take(&mut self.delay_first) {
                Duration::from_millis(801)
            } else if self.incoming.is_some() {
                wait.min(Duration::from_millis(2))
            } else {
                wait
            };
            assert!(self.elapsed() < Duration::from_secs(8), "worker spin");
            Ok(self.incoming.take().map(Incoming::Single))
        }
    }
    // Real notification replies use the low 16 bits of the notification
    // ID in tag 02. They are NOT echoes of the outgoing one-byte stage.
    fn historical(key: CallKey, kind: u8) -> Tlv {
        // Only protocol metadata and synthetic values. Tag 05 is opaque.
        Tlv::new()
            .u32(0x7f, proto::RESULT_OK)
            .u16(2, key.id as u16)
            .u8(3, kind)
            .str(4, "com.android.incallui")
            .u64(5, 0x1122_3344_5566_7788)
    }
    #[test]
    fn d3_reply_evidence_id_plus_kind_one_real_shape() {
        let mut io = Fake::new();
        io.answers = vec![Answer::Historical; 8].into();
        let mut timer = CallTimer::default();
        let start = timer.arm(KEY, io.t, 800, 650, 1, 0).unwrap();
        let mut ambiguous = false;
        assert_eq!(
            drive(&mut io, &mut timer, start, &mut ambiguous),
            Ok("Stop acknowledged")
        );
        assert!(!ambiguous);
        assert!(timer.active().is_none());
        assert_eq!(
            io.writes,
            vec![
                (KEY.id, 1, 0),
                (KEY.id, 12, 800),
                (KEY.id, 13, 802),
                (KEY.id, 6, 804)
            ]
        );
        for stage in [1, 12, 13] {
            assert_eq!(
                outcome(&packet(historical(KEY, stage)), KEY, stage, true),
                Outcome::Accepted
            );
            assert_eq!(
                outcome(
                    &packet(historical(KEY, stage)),
                    KEY,
                    if stage == 1 { 12 } else { 1 },
                    false
                ),
                Outcome::Unknown
            );
            assert_eq!(
                outcome(
                    &packet(historical(KEY, stage)),
                    CallKey { id: 123, ..KEY },
                    stage,
                    false
                ),
                Outcome::Unknown
            );
        }
    }
    fn legacy_reply(key: CallKey) -> Packet {
        packet(Tlv::new().u16(2, key.id as u16).u32(0x7f, proto::RESULT_OK))
    }
    #[test]
    fn d3_reply_evidence_800_650_1_id_is_not_outgoing_kind() {
        for id in [1, 12, 13, 257, 0xffff, 0x10000, 0x1ffff] {
            let key = CallKey { id, ..KEY };
            let mut io = Fake::new();
            io.answers = vec![Answer::Id; 3].into();
            let mut timer = CallTimer::default();
            let start = timer.arm(key, io.t, 800, 650, 1, 0).unwrap();
            let mut ambiguous = false;
            assert_eq!(
                drive(&mut io, &mut timer, start, &mut ambiguous),
                Ok("OK by order. No further pulses.")
            );
            assert!(!ambiguous);
            assert_eq!(timer.state(), State::Idle);
            assert_eq!(
                io.writes,
                vec![(id, 1, 0), (id, 12, 800), (id, 13, 802), (id, 6, 804)]
            );
        }
    }
    #[test]
    fn d3_reply_evidence_late_same_id_no_resume_but_dismiss_attempted() {
        for answer in [Answer::Id, Answer::Bare, Answer::Silence] {
            let mut io = Fake::new();
            io.answers = vec![
                Answer::Silence,
                answer,
                answer,
                answer,
                answer,
                answer,
                answer,
            ]
            .into();
            let mut timer = CallTimer::default();
            let start = timer.arm(KEY, io.t, 800, 650, 3, 0).unwrap();
            let mut ambiguous = false;
            assert!(drive(&mut io, &mut timer, start, &mut ambiguous).is_err());
            assert!(ambiguous);
            assert_eq!(timer.state(), State::Failure);
            assert_eq!((io.count(1), io.count(12), io.count(13)), (1, 2, 2));
            assert_eq!(io.count(6), 2, "each emergency cleanup must reach dismiss");
            let retry = timer.stop_key(KEY, io.t).unwrap();
            assert!(drive(&mut io, &mut timer, retry, &mut ambiguous).is_err());
            assert_eq!(
                (io.count(1), io.count(12), io.count(13), io.count(6)),
                (1, 3, 3, 3)
            );
            assert!(timer.stop_key(KEY, io.t).is_none());
            assert!(timer.next_due().is_none());
        }
    }
    #[test]
    fn d3_legacy_or_unlinked_ok_is_not_permission_to_repeat() {
        for weak in [Answer::Bare, Answer::Id] {
            for at in 0..3 {
                let mut io = Fake::new();
                io.answers = [Answer::Historical; 3].into();
                io.answers[at] = weak;
                let (timer, result, _) = io.play(4, 0);
                assert_eq!(result, Ok("OK by order. No further pulses."));
                assert_eq!(
                    (timer.state(), io.count(1), io.count(6)),
                    (State::Idle, 1, 1)
                );
                let snap = io.trace;
                assert_eq!(
                    [snap.start, snap.end, snap.idle][at].unwrap().result,
                    ResultKind::Ordered
                );
            }
        }
        let mut io = Fake::new();
        io.answers = [
            Answer::Silence,
            Answer::Bare,
            Answer::Id,
            Answer::Bare,
            Answer::Id,
        ]
        .into();
        let (mut timer, result, mut ambiguous) = io.play(2, 0);
        assert!(result.is_err() && ambiguous);
        assert_eq!(io.trace.start.unwrap().result, ResultKind::Timeout);
        assert_eq!(io.trace.end.unwrap().result, ResultKind::UnlinkedOk);
        assert_eq!(io.trace.idle.unwrap().result, ResultKind::UnlinkedOk);
        // Only a deliberate Retry and the correlated pair can resolve this
        // old test. The next pulse must never be rescheduled.
        let retry = timer.stop_key(KEY, io.t).unwrap();
        assert_eq!(
            drive(&mut io, &mut timer, retry, &mut ambiguous),
            Ok("Stop acknowledged")
        );
        assert_eq!(
            (timer.state(), io.count(1), io.count(6)),
            (State::Idle, 1, 3)
        );
        assert!(
            timer
                .poll(KEY.session, io.t + Duration::from_secs(3))
                .is_none()
        );
    }

    #[test]
    fn d3_late_800_ms_ack_cannot_authorize_another_start() {
        let mut io = Fake::new();
        io.delay_first = true;
        let mut timer = CallTimer::default();
        let first = timer.arm(KEY, io.t, 800, 650, 2, 0).unwrap();
        let mut ambiguous = false;
        assert_eq!(
            drive(&mut io, &mut timer, first, &mut ambiguous),
            Ok("Start unconfirmed. Stop acknowledged.")
        );
        let s = io.trace.start.unwrap();
        assert_eq!((s.result, s.ms), (ResultKind::Late, 801));
        assert!(ambiguous);
        assert_eq!(io.trace.end.unwrap().result, ResultKind::Matched);
        assert_eq!(io.trace.idle.unwrap().result, ResultKind::Matched);
        assert_eq!(
            io.writes,
            [
                (KEY.id, 1, 0),
                (KEY.id, 12, 801),
                (KEY.id, 13, 803),
                (KEY.id, 6, 805)
            ]
        );
        assert_eq!(timer.state(), State::Idle);
    }

    #[test]
    fn d3_stale_start_at_end_and_stale_end_at_idle_are_not_stop() {
        let mut io = Fake::new();
        io.answers = [
            Answer::Silence,
            Answer::PriorPhase,
            Answer::PriorPhase,
            Answer::PriorPhase,
            Answer::PriorPhase,
        ]
        .into();
        let (timer, out, ambiguous) = io.play(3, 0);
        assert_eq!(out, Err("Start and Stop not verified."));
        assert!(ambiguous);
        assert_eq!(
            (timer.state(), io.count(1), io.count(6)),
            (State::Failure, 1, 2)
        );
        for record in [io.trace.end, io.trace.idle] {
            let r = record.unwrap();
            assert_eq!((r.result, r.ms), (ResultKind::OtherStage, 2));
        }
        assert!(timer.next_due().is_none());
        let shown = format!("{:?}", io.trace);
        for private in [
            KEY.id.to_string().as_str(),
            "com.android.incallui",
            "11223344",
        ] {
            assert!(!shown.contains(private));
        }
    }

    #[test]
    fn d3_exact_result_width_and_phase_prevent_false_matches() {
        use ResultKind::*;
        let id = KEY.id as u16;
        let ok = proto::RESULT_OK;
        for (t, expected) in [
            (historical(KEY, 13).u8(3, 13), Multiple),
            (historical(KEY, 13).u16(2, id), Multiple),
            (
                Tlv::new().u32(127, ok).u8(2, 13).u32(0x1a, KEY.id),
                Malformed,
            ),
            (Tlv::new().u8(127, 0).u16(2, id).u8(3, 13), Malformed),
            (
                Tlv::new()
                    .u32(127, ok)
                    .u16(2, id)
                    .u8(3, 13)
                    .str(4, "different.app"),
                WrongApp,
            ),
            (Tlv::new().u32(127, 1).u16(2, id).u8(3, 13), Refused),
            (Tlv::new().u32(127, 1), UnlinkedRefusal),
            (Tlv::new().u16(2, id).u8(3, 13), MissingResult),
            (Tlv::new().u32(127, ok).u16(2, id).u8(3, 12), OtherStage),
            (Tlv::new().u32(127, ok).u16(2, id - 1).u8(3, 13), OtherId),
        ] {
            assert_eq!(classify(&packet(t), KEY, 13, true), expected);
        }
    }

    #[test]
    fn pulse_worker_paced_sequence_is_serial_and_reserves_one_id_per_pair() {
        for gap in [0, 50, 1000] {
            let mut mock = Fake::new();
            mock.answers = vec![Answer::Historical; 12].into();
            let (timer, out, amb) = mock.play(4, gap);
            assert_eq!(out, Ok("Stop acknowledged"));
            assert_eq!(timer.state(), State::Idle);
            assert!(!amb);
            assert_eq!(mock.writes.len(), 16);
            for (i, pulse) in mock.writes.chunks_exact(4).enumerate() {
                let at = (104 + u64::from(gap)) * i as u64;
                let id = KEY.id + i as u32;
                assert_eq!(
                    pulse,
                    &[
                        (id, 1, at),
                        (id, 12, at + 100),
                        (id, 13, at + 102),
                        (id, 6, at + 104)
                    ]
                );
            }
        }
    }

    #[test]
    fn pulse_worker_shares_deadline_across_fragments_and_waits() {
        use std::cell::Cell;
        let start = Instant::now();
        for partial in [true, false] {
            let time = Cell::new(start);
            let budget = Duration::from_millis(37);
            let end = start + budget;
            let issued = Cell::new(0);
            let result = send_until(
                &[vec![1, 2], vec![3, 4]],
                end,
                || time.get(),
                || false,
                |data| {
                    assert!(time.get() < end);
                    let n = issued.get();
                    issued.set(n + 1);
                    if partial && n < 3 {
                        assert_eq!(data.first().copied(), Some(n + 1));
                        Ok(1)
                    } else {
                        Ok(0)
                    }
                },
                |d| {
                    assert!(d <= MAX_POLL);
                    time.set(time.get() + d);
                    Ok(())
                },
            );
            assert_eq!(result, if partial { Err(()) } else { Ok(false) });
            assert_eq!(time.get(), end);
        }
        let result = send_until(
            &[vec![9]],
            start + Duration::from_secs(3),
            || start,
            || true,
            |_| panic!("canceled write"),
            |_| panic!("canceled wait"),
        );
        assert_eq!(result, Ok(false));
    }
    #[test]
    fn pulse_worker_bounded_writes_and_broken_link_do_not_leave_live_state() {
        let mut io = Fake::new();
        io.backpressure = true;
        let (t, out, _) = io.play(3, 0);
        assert!(out.is_err());
        assert_eq!(t.state(), State::Failure);
        assert!(io.elapsed() <= Duration::from_millis(2100));
        assert_eq!(
            (io.count(1), io.count(12), io.count(13), io.count(6)),
            (1, 2, 2, 0)
        );
        let mut io = Fake::new();
        io.read_fail = true;
        let (t, out, _) = io.play(3, 0);
        assert_eq!(out, Err(LOST));
        assert!(t.active().is_none());
        assert_eq!(io.count(1), 1);
    }

    #[test]
    fn pulse_worker_ambiguous_or_rejected_start_ends_only_that_id() {
        for ans in [
            Answer::Reject,
            Answer::Silence,
            Answer::Malformed,
            Answer::Stale,
            Answer::Wrong,
        ] {
            let mut mock = Fake::new();
            mock.answers.push_back(ans);
            let (_, out, _) = mock.play(3, 10);
            assert_eq!(
                out,
                Ok(if matches!(ans, Answer::Reject) {
                    "Start rejected. Stop acknowledged."
                } else {
                    "Start unconfirmed. Stop acknowledged."
                })
            );
            assert_eq!(
                mock.writes
                    .iter()
                    .map(|(id, k, _)| (*id, *k))
                    .collect::<Vec<_>>(),
                vec![(KEY.id, 1), (KEY.id, 12), (KEY.id, 13), (KEY.id, 6)]
            );
        }
        let mut io = Fake::new();
        io.answers = vec![
            Answer::Silence,
            Answer::Bare,
            Answer::Bare,
            Answer::Bare,
            Answer::Bare,
        ]
        .into();
        let (mut timer, err, mut ambiguous) = io.play(3, 0);
        assert!(err.is_err() && ambiguous);
        assert_eq!((io.count(1), io.count(12), io.count(13)), (1, 2, 2));
        assert_eq!(timer.state(), State::Failure);
        assert!(timer.next_due().is_none());
        assert_eq!(timer.active(), Some(KEY));
        let effect = timer.stop_key(KEY, io.t).unwrap();
        assert_eq!(
            drive(&mut io, &mut timer, effect, &mut ambiguous),
            Ok("Stop acknowledged")
        );
        assert_eq!((io.count(1), io.count(12), io.count(13)), (1, 3, 3));
    }
    #[test]
    fn pulse_worker_cancel_during_start_gap_on_or_cleanup_never_restarts() {
        for d in [0, 1, 10, 99, 101, 103, 127] {
            let mut mock = Fake::new();
            mock.cancel_at = Some(Duration::from_millis(d));
            let (timer, out, _) = mock.play(3, 150);
            assert!(out.is_ok());
            assert_eq!(timer.state(), State::Idle);
            assert_eq!(mock.count(1), usize::from(d != 0));
            assert_eq!(mock.count(12), mock.count(1));
            if d != 0 {
                let (_, _, at) = mock.writes[1];
                assert!(at <= d + 12, "Stop sent at {at} for {d}");
            }
        }
    }
    #[test]
    fn pulse_worker_never_writes_to_a_replacement_session_or_retries_start() {
        for d in [0, 1, 9, 97, 102, 135] {
            let mut mock = Fake::new();
            mock.disconnect_at = Some(Duration::from_millis(d));
            let (timer, out, _) = mock.play(3, 100);
            assert_eq!(out, Err(LOST));
            assert!(mock.writes.iter().all(|(_, _, at)| *at < d));
            assert!(mock.count(1) <= 1);
            assert!(timer.active().is_none());
        }
        let mut mock = Fake::new();
        mock.blocked = true;
        let (timer, out, ambiguous) = mock.play(3, 0);
        assert!(out.is_ok());
        assert_eq!(timer.state(), State::Idle);
        assert!(!ambiguous);
        assert_eq!((mock.count(1), mock.count(12), mock.count(13)), (1, 0, 0));
    }

    #[test]
    fn pulse_worker_late_or_canceled_second_stop_never_causes_third_auto_attempt() {
        for cancel in [None, Some(1400)] {
            let mut io = Fake::new();
            io.cancel_at = cancel.map(Duration::from_millis);
            io.answers = vec![
                Answer::Ack,
                Answer::Ack,
                Answer::Silence,
                Answer::Ack,
                Answer::Silence,
            ]
            .into();
            let (timer, out, _) = io.play(5, 0);
            assert!(out.is_err());
            assert_eq!(timer.state(), State::Failure);
            assert_eq!((io.count(1), io.count(12), io.count(13)), (1, 2, 2));
        }
    }
    #[test]
    fn pulse_worker_late_stop_deadline_has_one_bounded_retry() {
        let mut timer = CallTimer::default();
        let now = Instant::now();
        let first = timer.arm(KEY, now, 1, 0, 3, 0).unwrap();
        assert!(timer.ack(first, Outcome::Accepted, now));
        let end = now + Duration::from_millis(1);
        let off = timer.poll(KEY.session, end).unwrap();
        let slightly_late = timer.next_due().unwrap() + Duration::from_millis(1);
        assert!(timer.ack(off, Outcome::Unknown, slightly_late));
        assert_eq!(timer.state(), State::PendingStop);
        let due = timer.next_due().unwrap();
        let retry = timer.poll(KEY.session, due).unwrap();
        assert!(matches!(retry, Effect::Stop(_, _, 2)));
        assert!(timer.ack(retry, Outcome::Accepted, due));
        assert_eq!(timer.state(), State::Idle);
    }
    #[test]
    fn pulse_worker_no_stop_for_definitely_unwritten_start() {
        let mut io = Fake::new();
        io.blocked = true;
        let (t, _, amb) = io.play(2, 0);
        assert!(!amb);
        assert!(t.active().is_none());
        assert_eq!((io.count(12), io.count(13), io.count(6)), (0, 0, 0));
    }
    #[test]
    fn pulse_worker_find_ring_and_ongoing_call_block_each_other() {
        let mut link = crate::watch::LinkState::Connected(Box::new(crate::watch::ConnectedWatch {
            layout_session: 91,
            contact_device: crate::watch::contact_gate::ContactDevice::CurrentD3,
            ..Default::default()
        }));
        assert!(link.check_contact_session(91).is_ok());
        link.connected_mut().unwrap().finding = true;
        assert!(link.check_contact_session(91).is_err());
        assert!(!allowed_during_stop(&WatchCmd::FindWatch(true)));
        assert!(allowed_during_stop(&WatchCmd::FindWatch(false)));
        assert!(allowed_during_stop(&WatchCmd::RetryCallStop(
            KEY,
            Arc::default()
        )));
        assert!(!allowed_during_stop(&WatchCmd::RefreshAll));
    }
    #[test]
    fn pulse_worker_gate_is_once_per_user_gesture_not_each_pulse() {
        let mut input = crate::contact::ContactInput::default();
        let mut cfg = crate::config::Settings::default().contact;
        cfg.cooldown_ms = 2500;
        let mut io = Fake::new();
        let mut timer = CallTimer::default();
        let permit = input.manual_test(&cfg, 0, io.t, true).unwrap();
        let first = timer.arm(KEY, io.t, 800, 650, 3, 0).unwrap();
        assert_eq!(
            drive(&mut io, &mut timer, first, &mut false),
            Ok("Stop acknowledged")
        );
        assert_eq!(io.count(1), 3);
        assert_eq!(input.cooldown_left(&cfg, io.t), 0);
        assert!(input.manual_test(&cfg, 0, io.t, true).is_err());
        drop(permit);
        assert!(input.manual_test(&cfg, 0, io.t, true).is_ok());
        assert!(
            timer
                .arm(
                    CallKey {
                        id: KEY.id + 3,
                        ..KEY
                    },
                    io.t,
                    800,
                    650,
                    3,
                    0
                )
                .is_ok()
        );
    }
    #[test]
    fn pulse_worker_excludes_stale_encrypted_malformed_and_duplicate_replies() {
        let accepted = ack(KEY, 1);
        assert_eq!(
            outcome(&packet(accepted.clone()), KEY, 1, true),
            Outcome::Accepted
        );
        for bad in [
            Tlv::new(),
            Tlv::new().empty(127),
            accepted.clone().u32(127, 0),
            accepted.clone().u8(124, 1),
            accepted.clone().u8(2, 1),
            accepted.u32(0x1a, KEY.id.wrapping_add(1)),
        ] {
            assert_eq!(outcome(&packet(bad), KEY, 1, false), Outcome::Unknown);
        }
        let mut wrong = packet(ack(KEY, 1));
        wrong.sid = 3;
        assert_eq!(outcome(&wrong, KEY, 1, false), Outcome::Unknown);
    }
    #[test]
    fn pulse_worker_queue_cancel_is_out_of_band_and_generation_bound() {
        let q = Admission::default();
        assert!(!q.pending());
        let first = q.reserve(7).unwrap();
        assert!(q.pending() && q.reserve(7).is_err() && q.reserve(8).is_err());
        assert!(!q.cancel(Some(8)));
        assert!(!first.load(Ordering::Acquire));
        assert!(q.cancel(Some(7)));
        assert!(first.load(Ordering::Acquire));
        assert!(q.reserve(7).is_err());
        drop(first);
        let fresh = q.reserve(8).unwrap();
        assert!(!fresh.load(Ordering::Acquire));
        assert!(q.cancel(None));
        assert!(fresh.load(Ordering::Acquire));
    }
}
