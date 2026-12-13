//! Transport-free timer for simulated calls. All timestamps must come from the
//! same monotonic clock. The worker must serialize arm/stop/poll and send each
//! effect once on its original connection, never queue it across reconnects.
//! An ACK refers to the command only, not a physical vibration or silence.
use std::time::{Duration, Instant};

// Local scheduling policy, not hardware limits or user input bounds.
// A missed start is discarded; a late first stop is still attempted.
const STOP_ACK: Duration = Duration::from_millis(900);
const RETRY_DELAY: Duration = Duration::from_millis(200);
const MANUAL_GUARD: Duration = Duration::from_secs(1);
const MAX_LAG: Duration = Duration::from_millis(250);
/// build_call_state also carries the low 16 bits in tag 01 alongside the
/// full ID in tag 1A. Never alias that short ID within one reserved series.
pub const MAX_REPEATS: u32 = u16::MAX as u32 + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallKey {
    pub session: u64,
    pub id: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Start(CallKey, u64),
    Stop(CallKey, u64, u8),
}

impl Effect {
    pub fn key(self) -> CallKey {
        match self {
            Self::Start(key, _) | Self::Stop(key, _, _) => key,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Accepted,
    Rejected,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Started,
    PendingStop,
    Gap,
    Failure,
}
/// Zero gap is valid. The stop acknowledgement, not a hardcoded pause,
/// separates successive calls. No queue is allocated for the pattern.
pub fn valid_pattern(on_ms: u32, _gap_ms: u32, repeats: u32) -> bool {
    on_ms > 0 && (1..=MAX_REPEATS).contains(&repeats)
}

const TIME_OVERFLOW: &str = "Call deadline exceeds the system clock range";
const ID_OVERFLOW: &str = "Call notification IDs exhausted";

#[derive(Clone, Copy, Debug)]
enum Phase {
    On {
        until: Instant,
        pending: Option<Effect>,
    },
    StopDue {
        at: Instant,
        attempt: u8,
    },
    Stopping {
        until: Instant,
        pending: Effect,
    },
    Gap {
        at: Instant,
    },
    Manual {
        not_before: Instant,
    },
}

#[derive(Clone, Copy, Debug)]
struct Run {
    key: CallKey,
    first_id: u32,
    remaining: u32,
    on: Duration,
    gap: Duration,
    cooldown: Duration,
    phase: Phase,
}

#[derive(Debug, Default)]
pub struct CallTimer {
    run: Option<Run>,
    serial: u64,
    reserved: Option<CallKey>,
    retired: Option<u64>,
    cooldown_until: Option<Instant>,
    notice: Option<&'static str>,
}

impl CallTimer {
    /// Reserve [key.id, key.id + repeats) on the shared notification sequence.
    /// Call only for an intentional, already authorized request, never on refresh.
    pub fn arm(
        &mut self,
        key: CallKey,
        now: Instant,
        on_ms: u32,
        gap_ms: u32,
        repeats: u32,
        cooldown_ms: u64,
    ) -> Result<Effect, &'static str> {
        if self.run.is_some() {
            return Err("Finish the current call pulse first");
        }
        if key.session == 0 || Some(key.session) == self.retired || key.id == 0 {
            return Err("Call connection or ID expired");
        }
        if self
            .reserved
            .is_some_and(|last| last.session == key.session && key.id <= last.id)
        {
            return Err("Call ID already reserved");
        }
        if !valid_pattern(on_ms, gap_ms, repeats) {
            return Err(if repeats > MAX_REPEATS {
                "Too many pulses for distinct 16-bit call IDs"
            } else {
                "Duration and pulse count must be positive"
            });
        }
        if self.cooldown_until.is_some_and(|until| now < until) {
            return Err("Call pulse is cooling down");
        }
        let remaining = repeats - 1;
        let last = key.id.checked_add(remaining).ok_or(ID_OVERFLOW)?;
        let on = Duration::from_millis(u64::from(on_ms));
        let gap = Duration::from_millis(u64::from(gap_ms));
        let cooldown = Duration::from_millis(cooldown_ms);
        // Check the nominal timeline before issuing a single effect, and check
        // every actual deadline again as ACKs arrive. No hidden time cap.
        let stride = on.checked_add(gap).ok_or(TIME_OVERFLOW)?;
        let offset = stride.checked_mul(remaining).ok_or(TIME_OVERFLOW)?;
        let last_start = now.checked_add(offset).ok_or(TIME_OVERFLOW)?;
        last_start.checked_add(cooldown).ok_or(TIME_OVERFLOW)?;
        last_start
            .checked_add(on)
            .and_then(|d| d.checked_add(STOP_ACK))
            .ok_or(TIME_OVERFLOW)?;
        let run = Run {
            key,
            first_id: key.id,
            remaining,
            on,
            gap,
            cooldown,
            phase: Phase::Gap { at: now },
        };
        let effect = self.start(run, now)?;
        self.reserved = Some(CallKey { id: last, ..key });
        Ok(effect)
    }

    fn start(&mut self, mut run: Run, now: Instant) -> Result<Effect, &'static str> {
        let until = now.checked_add(run.on).ok_or(TIME_OVERFLOW)?;
        until.checked_add(STOP_ACK).ok_or(TIME_OVERFLOW)?;
        let cooldown = now.checked_add(run.cooldown).ok_or(TIME_OVERFLOW)?;
        self.serial.checked_add(3).ok_or(ID_OVERFLOW)?; // Start and both possible Stop effects
        self.serial += 1;
        let effect = Effect::Start(run.key, self.serial);
        self.cooldown_until = Some(cooldown);
        run.phase = Phase::On {
            until,
            pending: Some(effect),
        };
        self.run = Some(run);
        self.notice = None;
        Ok(effect)
    }

    fn send_stop(&mut self, mut run: Run, now: Instant, attempt: u8) -> Option<Effect> {
        let Some(until) = now.checked_add(STOP_ACK) else {
            self.manual_only(run, now);
            self.notice = Some(TIME_OVERFLOW);
            return None;
        };
        let Some(token) = self.serial.checked_add(1) else {
            self.manual_only(run, now);
            self.notice = Some(ID_OVERFLOW);
            return None;
        };
        self.serial = token;
        let effect = Effect::Stop(run.key, token, attempt);
        run.phase = Phase::Stopping {
            until,
            pending: effect,
        };
        self.run = Some(run);
        Some(effect)
    }

    /// The caller passes the *live* physical connection, not a UI refresh counter.
    /// The single owner must discard an old connection before polling the next.
    pub fn poll(&mut self, session: u64, now: Instant) -> Option<Effect> {
        let mut run = self.run?;
        if run.key.session != session {
            self.disconnect();
            return None;
        }
        match run.phase {
            Phase::On { until, pending } if now >= until => {
                if pending.is_some() || now.duration_since(until) > MAX_LAG {
                    run.remaining = 0;
                }
                self.send_stop(run, now, 1)
            }
            Phase::StopDue { at, attempt } if now >= at => {
                if attempt == 2 && now.duration_since(at) > STOP_ACK {
                    self.manual_only(run, now);
                    None
                } else {
                    self.send_stop(run, now, attempt)
                }
            }
            Phase::Stopping {
                until,
                pending: Effect::Stop(_, _, attempt),
            } if now >= until => {
                run.remaining = 0;
                if attempt == 1 && now.duration_since(until) <= STOP_ACK {
                    self.send_stop(run, now, 2)
                } else {
                    self.manual_only(run, now);
                    None
                }
            }
            Phase::Gap { at } if now >= at => {
                if run.remaining == 0 || now.duration_since(at) > MAX_LAG {
                    self.finish("Late call pulse canceled");
                    return None;
                }
                // The whole range was checked and reserved by arm.
                let Some(next) = run.key.id.checked_add(1) else {
                    self.finish(ID_OVERFLOW);
                    return None;
                };
                run.key.id = next;
                run.remaining -= 1;
                match self.start(run, now) {
                    Ok(effect) => Some(effect),
                    Err(message) => {
                        self.finish(message);
                        None
                    }
                }
            }
            _ => None,
        }
    }

    /// A UI stop can cross a gap while the same pattern is running. It never
    /// applies to a different pattern or to an ID that has not been started.
    pub fn stop_key(&mut self, expected: CallKey, now: Instant) -> Option<Effect> {
        let run = self.run?;
        if !(run.first_id..=run.key.id).contains(&expected.id) {
            return None;
        }
        self.stop(expected.session, now)
    }

    /// Explicit Stop, cancel or pre-close shutdown. Never stop a different session.
    /// A stop already awaiting a reply stays in flight; no duplicate is emitted.
    pub fn stop(&mut self, session: u64, now: Instant) -> Option<Effect> {
        let mut run = self.run?;
        if run.key.session != session {
            return None;
        }
        run.remaining = 0;
        self.run = Some(run);
        match run.phase {
            Phase::Gap { .. } => {
                self.finish("Remaining call pulses canceled");
                None
            }
            Phase::On { .. } => self.send_stop(run, now, 1),
            Phase::StopDue { attempt, .. } => self.send_stop(run, now, attempt),
            Phase::Stopping { .. } => self.poll(session, now),
            Phase::Manual { not_before } if now >= not_before => self.send_stop(run, now, 3),
            Phase::Manual { .. } => None,
        }
    }

    /// Only a response attributed to this exact operation may be Accepted.
    /// A send result, unrelated packet or ambiguous response is not an ACK.
    pub fn ack(&mut self, effect: Effect, outcome: Outcome, now: Instant) -> bool {
        let Some(mut run) = self.run else {
            return false;
        };
        match (run.phase, effect) {
            (
                Phase::On {
                    until,
                    pending: Some(p),
                },
                Effect::Start(..),
            ) if p == effect => {
                if outcome == Outcome::Accepted && now < until {
                    run.phase = Phase::On {
                        until,
                        pending: None,
                    };
                } else {
                    run.remaining = 0;
                    run.phase = Phase::StopDue {
                        at: now,
                        attempt: 1,
                    };
                }
                self.run = Some(run);
            }
            (Phase::Stopping { until, pending }, Effect::Stop(_, _, attempt))
                if pending == effect =>
            {
                if outcome == Outcome::Accepted {
                    if attempt == 1 && run.remaining > 0 && now < until {
                        if let Some(at) = now.checked_add(run.gap) {
                            run.phase = Phase::Gap { at };
                            self.run = Some(run);
                        } else {
                            self.finish(TIME_OVERFLOW);
                        }
                    } else {
                        self.finish("Stop acknowledged");
                    }
                } else if attempt == 1 && now.saturating_duration_since(until) <= MAX_LAG {
                    run.remaining = 0;
                    if let Some(at) = now.checked_add(RETRY_DELAY) {
                        run.phase = Phase::StopDue { at, attempt: 2 };
                        self.run = Some(run);
                    } else {
                        self.manual_only(run, now);
                        self.notice = Some(TIME_OVERFLOW);
                    }
                } else {
                    // Automatic retries are exhausted. A manual attempt never loops.
                    let at = if attempt == 3 {
                        now.checked_add(MANUAL_GUARD)
                    } else {
                        Some(now)
                    };
                    if let Some(at) = at {
                        self.manual_only(run, at);
                    } else {
                        self.manual_only(run, now);
                        self.notice = Some(TIME_OVERFLOW);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn manual_only(&mut self, mut run: Run, not_before: Instant) {
        run.remaining = 0;
        run.phase = Phase::Manual { not_before };
        self.run = Some(run);
    }

    /// No bytes for this ID left the worker. Never create a spurious Stop.
    pub(crate) fn abort_unwritten(&mut self) {
        if matches!(
            self.run.map(|r| r.phase),
            Some(Phase::On {
                pending: Some(_),
                ..
            })
        ) {
            self.finish("Call test canceled before start");
        }
    }

    fn finish(&mut self, notice: &'static str) {
        self.run = None;
        self.notice = Some(notice);
    }

    /// Forget all effects. To request a final stop, call stop *before* disconnect.
    pub fn disconnect(&mut self) {
        if let Some(key) = self.active().or(self.reserved) {
            self.retired = Some(key.session);
        }
        let unresolved = self
            .run
            .is_some_and(|r| !matches!(r.phase, Phase::Gap { .. }));
        self.finish(if unresolved {
            "Disconnected - stop not verified"
        } else {
            "Disconnected"
        });
    }

    pub fn next_due(&self) -> Option<Instant> {
        match self.run?.phase {
            Phase::On { until, .. } | Phase::Stopping { until, .. } => Some(until),
            Phase::StopDue { at, .. } | Phase::Gap { at } => Some(at),
            Phase::Manual { .. } => None,
        }
    }

    /// Includes the previous key in Gap so the UI can cancel the remaining series.
    pub fn active(&self) -> Option<CallKey> {
        self.run.map(|r| r.key)
    }
    pub fn can_resume(&self) -> bool {
        self.state() == State::Gap
    }
    pub fn state(&self) -> State {
        match self.run.map(|r| r.phase) {
            None => State::Idle,
            Some(Phase::On { .. }) => State::Started,
            Some(Phase::StopDue { .. } | Phase::Stopping { .. }) => State::PendingStop,
            Some(Phase::Gap { .. }) => State::Gap,
            Some(Phase::Manual { .. }) => State::Failure,
        }
    }

    /// Final gate before a synchronous dispatch. Not a queue or replay permission.
    pub fn is_current(&self, effect: Effect, session: u64, now: Instant) -> bool {
        if effect.key().session != session {
            return false;
        }
        match self.run.map(|r| r.phase) {
            Some(
                Phase::On {
                    until,
                    pending: Some(p),
                }
                | Phase::Stopping { until, pending: p },
            ) => p == effect && now < until,
            _ => false,
        }
    }

    /// An ordered compatibility reply is still not explicit proof that
    /// another pulse is authorized. It can never arm the next ID.
    pub(crate) fn suppress_tail(&mut self) {
        if let Some(run)=self.run.as_mut(){run.remaining=0;}
    }

    pub fn status(&self) -> &'static str {
        match self.run.map(|r| r.phase) {
            None => self.notice.unwrap_or("Ready"),
            Some(Phase::On {
                pending: Some(_), ..
            }) => "Start pending",
            Some(Phase::On { pending: None, .. }) => "Start acknowledged",
            Some(Phase::StopDue { attempt: 1, .. }) => "Start unconfirmed - stopping",
            Some(Phase::StopDue { .. }) => "Stop unconfirmed - retry pending",
            Some(Phase::Stopping { .. }) => "Stop pending",
            Some(Phase::Gap { .. }) => "Stop acknowledged - between pulses",
            Some(Phase::Manual { .. }) => self.notice.unwrap_or("Stop not verified. Check your watch."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Outcome::{Accepted, Rejected, Unknown};
    type Check = Result<(), &'static str>;
    const S: u64 = 14;
    const LATER: Duration = Duration::from_secs(12);
    const KEY: CallKey = CallKey {
        session: S,
        id: 501,
    };
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    fn begin(count: u32) -> Result<(CallTimer, Instant, Effect), &'static str> {
        let t = Instant::now();
        let mut timer = CallTimer::default();
        let start = timer.arm(KEY, t, 800, 650, count, 1000)?;
        assert!(matches!(start, Effect::Start(KEY, _)));
        assert_eq!(timer.active(), Some(KEY));
        assert_eq!(timer.state(), State::Started);
        assert!(timer.is_current(start, S, t));
        Ok((timer, t, start))
    }

    #[test]
    fn rejects_bad_bounds_and_wrapped_or_unbound_ids() {
        for (on, gap, n) in [
            (1, 0, 1),
            (u32::MAX, u32::MAX, 1),
            (1, 0, MAX_REPEATS),
            (30_000, 20_000, 42),
        ] {
            assert!(valid_pattern(on, gap, n));
        }
        for (on, gap, n) in [
            (0, 0, 1),
            (1, 0, 0),
            (1, 0, MAX_REPEATS + 1),
            (u32::MAX, u32::MAX, u32::MAX),
        ] {
            assert!(!valid_pattern(on, gap, n));
        }
        let mut timer = CallTimer::default();
        let t = Instant::now();
        for (session, id, cooldown) in [(0, 1, 1000), (S, 0, 1000), (S, u32::MAX - 1, 1000)] {
            assert!(
                timer
                    .arm(CallKey { session, id }, t, 800, 650, 3, cooldown)
                    .is_err()
            );
        }
        assert_eq!(timer.active(), None);
        assert_eq!(timer.next_due(), None);
    }

    #[test]
    fn one_start_deadline_not_extended_by_ack_and_no_start_replay() -> Check {
        let (mut timer, t, start) = begin(1)?;
        assert_eq!(timer.next_due(), Some(t + ms(800)));
        assert!(
            timer
                .arm(CallKey { id: 502, ..KEY }, t, 300, 500, 1, 1000)
                .is_err()
        );
        assert!(timer.ack(start, Accepted, t + ms(790)));
        assert!(!timer.is_current(start, S, t + ms(791)));
        assert!(!timer.ack(start, Unknown, t + ms(792)));
        assert_eq!(timer.poll(S, t + ms(799)), None);
        let stop = timer.poll(S, t + ms(800)).ok_or("missing stop")?;
        assert!(matches!(stop, Effect::Stop(KEY, _, 1)));
        assert!(timer.is_current(stop, S, t + ms(800)));
        assert_eq!(timer.stop(S, t + ms(801)), None);
        assert!(!timer.ack(start, Accepted, t + ms(802)));
        assert!(timer.ack(stop, Accepted, t + ms(803)));
        assert_eq!(timer.state(), State::Idle);
        assert_eq!(timer.next_due(), None);
        assert!(!timer.status().is_empty());
        assert_eq!(timer.poll(S, t + ms(804)), None);
        let next = CallKey { id: 502, ..KEY };
        assert!(timer.arm(next, t + ms(999), 800, 650, 1, 1000).is_err());
        assert!(timer.arm(next, t + ms(1000), 800, 650, 1, 1000).is_ok());
        assert!(!timer.ack(stop, Accepted, t + ms(1001)));
        assert_eq!(timer.active(), Some(next));
        Ok(())
    }

    #[test]
    fn three_distinct_pulses_only_after_stop_ack_plus_full_gap() -> Check {
        let (mut timer, t, mut start) = begin(3)?;
        let mut at = t;
        for i in 0..3 {
            let key = CallKey {
                id: KEY.id + i,
                ..KEY
            };
            assert_eq!(start.key(), key);
            assert!(timer.ack(start, Accepted, at + ms(20)));
            let stop = timer.poll(S, at + ms(800)).ok_or("missing timed stop")?;
            assert!(matches!(stop,Effect::Stop(k,_,1) if k==key));
            assert_eq!(timer.poll(S, at + ms(900)), None);
            assert_eq!(timer.state(), State::PendingStop);
            assert!(timer.ack(stop, Accepted, at + ms(920)));
            if i < 2 {
                at += ms(920 + 650);
                assert_eq!(timer.state(), State::Gap);
                assert!(timer.can_resume());
                assert_eq!(timer.next_due(), Some(at));
                assert_eq!(timer.poll(S, at.checked_sub(ms(1)).ok_or("clock")?), None);
                start = timer.poll(S, at).ok_or("missing next pulse")?;
                assert!(!timer.ack(stop, Accepted, at));
                assert!(matches!(start, Effect::Start(..)));
            }
        }
        assert_eq!(timer.active(), None);
        assert_eq!(timer.poll(S, t + LATER), None);
        Ok(())
    }

    #[test]
    fn ambiguous_rejected_or_expired_start_goes_to_same_id_stop_only() -> Check {
        for (outcome, delay) in [(Unknown, 20), (Rejected, 20), (Accepted, 801)] {
            let (mut timer, t, start) = begin(3)?;
            let at = t + ms(delay);
            assert!(timer.ack(start, outcome, at));
            assert_eq!(timer.state(), State::PendingStop);
            assert!(!timer.ack(start, Accepted, at));
            let stop = timer.poll(S, at).ok_or("missing urgent stop")?;
            assert!(matches!(stop, Effect::Stop(KEY, _, 1)));
            assert!(timer.ack(stop, Accepted, at + ms(20)));
            assert!(timer.active().is_none());
            assert!(timer.poll(S, at + ms(900)).is_none());
        }
        Ok(())
    }

    #[test]
    fn absent_start_ack_does_not_block_deadline_or_allow_repeat() -> Check {
        let (mut timer, t, start) = begin(3)?;
        let stop = timer.poll(S, t + ms(800)).ok_or("missing stop")?;
        assert!(!timer.ack(start, Accepted, t + ms(801)));
        assert!(timer.ack(stop, Accepted, t + ms(802)));
        assert_eq!(timer.next_due(), None);
        assert!(timer.poll(S, t + ms(1600)).is_none());
        Ok(())
    }

    #[test]
    fn explicit_stop_during_start_or_gap_cancels_the_tail() -> Check {
        for gap in [false, true] {
            let (mut timer, t, start) = begin(3)?;
            assert_eq!(timer.stop(S + 1, t), None);
            assert_eq!(timer.active(), Some(KEY));
            if gap {
                assert!(timer.ack(start, Accepted, t + ms(20)));
                let stop = timer.poll(S, t + ms(800)).ok_or("missing stop")?;
                assert!(timer.ack(stop, Accepted, t + ms(801)));
                assert_eq!(timer.state(), State::Gap);
                assert_eq!(timer.stop(S, t + ms(900)), None);
            } else {
                let stop = timer.stop(S, t + ms(10)).ok_or("manual stop")?;
                assert!(!timer.ack(start, Accepted, t + ms(20)));
                assert_eq!(timer.stop(S, t + ms(25)), None);
                assert!(timer.ack(stop, Accepted, t + ms(30)));
            }
            assert_eq!(timer.active(), None);
            assert!(!timer.can_resume());
            assert_eq!(timer.poll(S, t + ms(1500)), None);
        }
        Ok(())
    }

    #[test]
    fn uncertain_stop_never_rearms_even_when_retry_succeeds() -> Check {
        for outcome in [Unknown, Rejected] {
            let (mut timer, t, start) = begin(3)?;
            timer.ack(start, Accepted, t);
            let stop = timer.poll(S, t + ms(800)).ok_or("first stop")?;
            assert!(timer.ack(stop, outcome, t + ms(820)));
            let at = t + ms(820) + RETRY_DELAY;
            assert_eq!(timer.next_due(), Some(at));
            let retry = timer.poll(S, at).ok_or("retry")?;
            assert!(matches!(retry, Effect::Stop(KEY, _, 2)));
            assert!(!timer.ack(stop, Accepted, at));
            assert!(timer.ack(retry, Accepted, at));
            assert_eq!(timer.active(), None);
            assert_eq!(timer.poll(S, at + ms(650)), None);
        }
        Ok(())
    }

    #[test]
    fn after_two_unanswered_stops_only_explicit_same_session_retry() -> Check {
        let (mut timer, t, start) = begin(3)?;
        timer.ack(start, Accepted, t);
        let first = t + ms(800);
        let stop = timer.poll(S, first).ok_or("first stop")?;
        let retry = timer.poll(S, first + STOP_ACK).ok_or("retry")?;
        assert!(matches!(retry, Effect::Stop(KEY, _, 2)));
        let at = first + STOP_ACK + STOP_ACK;
        assert_eq!(timer.poll(S, at), None);
        assert_eq!(timer.state(), State::Failure);
        assert!(!timer.can_resume());
        assert_eq!(timer.active(), Some(KEY));
        assert_eq!(timer.next_due(), None);
        assert_eq!(timer.poll(S, at + LATER), None);
        assert_eq!(timer.stop(S + 1, at + LATER), None);
        assert!(
            timer
                .arm(CallKey { id: 510, ..KEY }, at + LATER, 800, 650, 1, 1000)
                .is_err()
        );
        let manual = timer.stop(S, at + LATER).ok_or("manual retry")?;
        assert_eq!(manual.key(), KEY);
        assert!(!timer.ack(stop, Accepted, at + LATER));
        assert!(!timer.ack(retry, Accepted, at + LATER));
        assert!(timer.ack(manual, Unknown, at + LATER));
        assert_eq!(timer.stop(S, at + LATER), None);
        assert_eq!(timer.poll(S, at + LATER + MANUAL_GUARD), None);
        let final_stop = timer
            .stop(S, at + LATER + MANUAL_GUARD)
            .ok_or("manual stop")?;
        assert!(timer.ack(final_stop, Accepted, at + LATER + MANUAL_GUARD));
        assert_eq!(timer.active(), None);
        Ok(())
    }

    #[test]
    fn disconnect_and_generation_change_revoke_every_effect() -> Check {
        for mode in 0..4 {
            let (mut timer, t, start) = begin(3)?;
            let mut effect = start;
            if mode > 0 {
                timer.ack(start, Accepted, t);
                effect = timer.poll(S, t + ms(800)).ok_or("missing stop")?;
                if mode == 2 {
                    timer.ack(effect, Accepted, t + ms(810));
                }
                if mode == 3 {
                    timer.ack(effect, Unknown, t + ms(810));
                }
            }
            if mode % 2 == 0 {
                timer.disconnect();
            } else {
                assert_eq!(timer.poll(S + 1, t + ms(820)), None);
            }
            assert!(!timer.is_current(effect, S, t + ms(821)));
            assert_eq!(timer.active(), None);
            assert_eq!(timer.poll(S, t + LATER), None);
            assert_eq!(timer.next_due(), None);
            let fresh = CallKey {
                session: S + 1,
                ..KEY
            };
            let new = timer.arm(fresh, t + LATER, 800, 650, 1, 1000)?;
            assert!(!timer.ack(effect, Accepted, t + LATER));
            assert_eq!(timer.active(), Some(new.key()));
        }
        Ok(())
    }

    #[test]
    fn no_catchup_after_stall_or_late_stop_ack() -> Check {
        for delay in [ms(20), STOP_ACK + ms(1)] {
            let (mut timer, t, start) = begin(3)?;
            timer.ack(start, Accepted, t);
            let stop = timer.poll(S, t + ms(800)).ok_or("stop")?;
            timer.ack(stop, Accepted, t + ms(800) + delay);
            assert_eq!(
                timer.poll(S, t + ms(800) + delay + ms(650) + MAX_LAG + ms(1)),
                None
            );
            assert_eq!(timer.active(), None);
        }
        Ok(())
    }

    #[test]
    fn old_ui_stop_can_cancel_this_series_but_never_a_new_one() -> Check {
        let (mut timer, t, start) = begin(3)?;
        timer.ack(start, Accepted, t);
        let stop = timer.poll(S, t + ms(800)).ok_or("first stop")?;
        timer.ack(stop, Accepted, t + ms(810));
        let next = timer.poll(S, t + ms(1460)).ok_or("second start")?;
        assert!(!timer.is_current(start, S, t + ms(1460)));
        assert!(!timer.is_current(next, S + 1, t + ms(1460)));
        assert_eq!(
            timer.stop_key(CallKey { id: 503, ..KEY }, t + ms(1470)),
            None
        );
        let cancel = timer.stop_key(KEY, t + ms(1470)).ok_or("series stop")?;
        assert_eq!(cancel.key(), next.key());
        timer.ack(cancel, Accepted, t + ms(1480));
        assert_eq!(timer.poll(S, t + ms(2200)), None);
        assert!(
            timer
                .arm(CallKey { id: 503, ..KEY }, t + ms(2600), 300, 500, 1, 1000)
                .is_err()
        );
        let fresh = timer.arm(CallKey { id: 504, ..KEY }, t + ms(2600), 300, 500, 1, 1000)?;
        assert_eq!(timer.stop_key(KEY, t + ms(2610)), None);
        assert_eq!(timer.stop_key(next.key(), t + ms(2610)), None);
        assert!(timer.is_current(fresh, S, t + ms(2610)));
        Ok(())
    }

    #[test]
    fn user_durations_are_not_clipped_but_oversleep_still_stops() -> Check {
        let mut timer = CallTimer::default();
        let t = Instant::now();
        let s = timer.arm(KEY, t, 10_000, 30_000, 4, 0)?;
        timer.ack(s, Accepted, t + ms(100));
        assert_eq!(timer.poll(S, t + ms(9999)), None);
        let stop = timer
            .poll(S, t + ms(10_000))
            .ok_or("long pulse truncated")?;
        timer.ack(stop, Accepted, t + ms(10_010));
        assert!(timer.can_resume());
        assert_eq!(timer.next_due(), Some(t + ms(40_010)));
        let second = timer.poll(S, t + ms(40_010)).ok_or("no second pulse")?;
        let manual = timer
            .stop_key(second.key(), t + ms(40_011))
            .ok_or("no manual stop")?;
        assert!(timer.ack(manual, Accepted, t + ms(40_012)));
        assert!(timer.next_due().is_none());
        let (mut timer, t, start) = begin(3)?;
        timer.ack(start, Accepted, t);
        let stop = timer
            .poll(S, t + LATER + ms(500))
            .ok_or("must still stop on wake")?;
        assert_eq!(stop.key(), KEY);
        timer.ack(stop, Accepted, t + LATER + ms(550));
        assert_eq!(timer.active(), None);
        Ok(())
    }

    #[test]
    fn stalled_retry_expires_to_manual_and_disconnect_revokes_key() -> Check {
        let (mut timer, t, _) = begin(3)?;
        let stop = timer.stop(S, t + ms(5)).ok_or("shutdown stop")?;
        timer.ack(stop, Unknown, t + ms(6));
        assert_eq!(timer.poll(S, t + LATER), None);
        assert_eq!(timer.state(), State::Failure);
        assert_eq!(timer.next_due(), None);
        timer.disconnect();
        assert_eq!(timer.stop_key(KEY, t + LATER), None);
        assert_eq!(timer.active(), None);
        assert!(
            timer
                .arm(CallKey { id: 600, ..KEY }, t + LATER, 800, 650, 1, 1000)
                .is_err()
        );
        assert!(!timer.ack(stop, Accepted, t + LATER));
        Ok(())
    }

    #[test]
    fn zero_gap_is_not_overlap_and_zero_cooldown_does_not_replay() -> Check {
        let mut timer = CallTimer::default();
        let t = Instant::now();
        let mut start = timer.arm(KEY, t, 1, 0, 5, 0)?;
        for i in 0..5 {
            let time = t + ms(2 * i);
            assert!(timer.ack(start, Accepted, time));
            let stop = timer.poll(S, time + ms(1)).ok_or("short stop")?;
            assert_eq!(timer.poll(S, time + ms(2)), None);
            assert!(timer.ack(stop, Accepted, time + ms(2)));
            assert!(!timer.ack(stop, Accepted, time + ms(2)));
            if i < 4 {
                assert_eq!(timer.next_due(), Some(time + ms(2)));
                start = timer.poll(S, time + ms(2)).ok_or("zero gap")?;
                assert_ne!(start.key(), stop.key());
            }
        }
        assert_eq!(timer.active(), None);
        assert!(timer.arm(KEY, t + ms(10), 1, 0, 1, 0).is_err());
        assert!(
            timer
                .arm(
                    CallKey {
                        id: KEY.id + 5,
                        ..KEY
                    },
                    t + ms(10),
                    1,
                    0,
                    1,
                    0
                )
                .is_ok()
        );
        Ok(())
    }

    #[test]
    fn reserve_distinct_short_ids_lazily_and_reject_full_id_overflow() -> Check {
        let mut timer = CallTimer::default();
        let t = Instant::now();
        let key = CallKey {
            id: u32::MAX - (MAX_REPEATS - 1),
            ..KEY
        };
        assert!(
            timer
                .arm(
                    CallKey {
                        id: key.id + 1,
                        ..key
                    },
                    t,
                    1,
                    0,
                    MAX_REPEATS,
                    0
                )
                .is_err()
        );
        let start = timer.arm(key, t, 1, 0, MAX_REPEATS, 0)?;
        assert_eq!(start.key(), key);
        let stop = timer.stop(S, t).ok_or("stop large series")?;
        assert!(timer.ack(stop, Accepted, t));
        assert_eq!(timer.next_due(), None);
        assert!(
            timer
                .arm(
                    CallKey {
                        id: u32::MAX,
                        ..key
                    },
                    t,
                    1,
                    0,
                    1,
                    0
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn long_cooldown_is_not_narrowed_or_silently_clamped() -> Check {
        let mut timer = CallTimer::default();
        let t = Instant::now();
        let wait = u64::from(u32::MAX) + 15000;
        let s = timer.arm(KEY, t, u32::MAX, u32::MAX, 2, wait)?;
        assert_eq!(timer.next_due(), t.checked_add(ms(u64::from(u32::MAX))));
        let stop = timer.stop_key(s.key(), t).ok_or("stop")?;
        timer.ack(stop, Accepted, t);
        let next = CallKey {
            id: KEY.id + 2,
            ..KEY
        };
        assert!(timer.arm(next, t + ms(wait - 1), 1, 0, 1, 0).is_err());
        assert!(timer.arm(next, t + ms(wait), 1, 0, 1, 0).is_ok());
        Ok(())
    }

    #[test]
    fn instant_overflow_never_arms_a_partial_series() {
        let mut edge = Instant::now();
        for bit in (0..64).rev() {
            if let Some(next) = edge.checked_add(Duration::from_secs(1u64 << bit)) {
                edge = next;
            }
        }
        let mut timer = CallTimer::default();
        assert!(timer.arm(KEY, edge, 2000, 0, 1, 0).is_err());
        assert!(timer.arm(KEY, edge, 1, 2000, 2, 0).is_err());
        assert!(timer.arm(KEY, edge, 1, 0, 1, u64::MAX).is_err());
        assert!(timer.active().is_none());
        assert!(timer.next_due().is_none());
    }
}
