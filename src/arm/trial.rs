//! Foreground-only capture. Fit two known right-angle tilts and use a
//! third independent turn for validation. No mounting or endpoint output.
use super::{Fit, Instant, Pair, Stamp, Turn, calibration::signed, recent};
const READY: u64 = 3_000;
const BEGIN: u64 = 4_200;
const HOLD: u64 = 7_000;
const LEG: u64 = 8_200;
// Bound the transient data for one tilt. Never accumulate a session log.
const MAX_ROWS: usize = (128 * 1024) / std::mem::size_of::<Pair>();
const CLOCK: &str = "U07: An irregular interval may indicate a missing pair.";
const MOTION: &str =
    "The tilt did not match a right angle. Use a guide and hold still before and after the turn.";
const VALIDATION: &str =
    "The three turns did not agree. Use three different axes without moving the strap.";
const BAD: &str = "The sample sequence changed. Start a new calibration.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Prepare,
    Still,
    Turn,
    Hold,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Report {
    pub max_error: f64,
    fit: Fit,
}
pub(crate) struct Capture(Option<Trial>, super::Timing);
impl Report {
    pub fn errors_deg(&self) -> [f64; 3] {
        self.fit.errors.map(f64::to_degrees)
    }
    pub fn has_case_axes(&self) -> bool {
        self.fit.case.is_some()
    }
    pub fn save(self, wear: Option<super::profile::Wear>) -> Result<String, &'static str> {
        super::profile::save(self.fit, wear)
    }
}
#[derive(Default)]
struct Trial {
    cadence: crate::watch::arm_api::Cadence,
    owner: (u64, u64),
    index: usize,
    elapsed: u64,
    seq: u64,
    first: Option<Stamp>,
    last: Option<Stamp>,
    before: usize,
    after: usize,
    raw: Vec<Pair>,
    turns: [Option<Turn>; 2],
}
impl Capture {
    pub(crate) fn new(owner: (u64, u64)) -> Self {
        Self(
            Some(Trial {
                owner,
                ..Default::default()
            }),
            super::Timing::default(),
        )
    }
    pub(crate) fn timing(&self) -> super::Timing {
        self.1
    }
    pub(crate) fn cue(&self) -> (usize, Phase, u64) {
        let Some(t) = &self.0 else {
            return (2, Phase::Hold, 0);
        };
        let (stage, until) = if t.elapsed < READY {
            (Phase::Prepare, READY)
        } else if t.elapsed < BEGIN {
            (Phase::Still, BEGIN)
        } else if t.elapsed < HOLD {
            (Phase::Turn, HOLD)
        } else {
            (Phase::Hold, LEG)
        };
        (t.index, stage, until.saturating_sub(t.elapsed))
    }
    pub(crate) fn ingest(
        &mut self,
        now: Instant,
        points: &[Pair],
    ) -> Result<Option<Report>, &'static str> {
        let result = self
            .0
            .as_mut()
            .ok_or(BAD)?
            .consume(now, points, &mut self.1);
        if !matches!(result, Ok(None)) {
            self.0 = None;
        }
        result
    }
}
impl Trial {
    fn consume(
        &mut self,
        now: Instant,
        mut rows: &[Pair],
        stats: &mut super::Timing,
    ) -> Result<Option<Report>, &'static str> {
        if self.owner.0 == 0 || self.owner.1 == 0 {
            return Err(BAD);
        }
        if rows.is_empty()
            && let Some(s) = self.last
            && !recent(now, s.host, 200)
        {
            stats.age(now, s.host);
            return Err("H01: No new paired batch arrived for 200 ms.");
        }
        while let Some(p) = rows.first() {
            let at = Stamp::from(p);
            if (p.session, p.stream) != self.owner {
                return Err(BAD);
            }
            stats.observe(now, at, self.last, self.first);
            if at.count == 0 {
                return Err("B01: Empty sensor batch.");
            }
            if at.utc == 0 || at.g_utc == 0 {
                return Err("U01: One of the sensor timestamps is missing.");
            }
            if at.utc.abs_diff(at.g_utc) > 1 {
                return Err("U02: Sensor timestamps differ by more than 1 ms.");
            }
            if !recent(now, at.host, 200) {
                return Err("H02: Paired data are stale or the PC clock went backwards.");
            }
            let n = usize::from(at.count);
            let batch = rows.get(..n).ok_or("B03: Incomplete sensor batch.")?;
            for (i, p) in batch.iter().enumerate() {
                self.seq = self.seq.checked_add(1).ok_or(BAD)?;
                if (p.session, p.stream) != self.owner
                    || p.sequence != self.seq
                    || usize::from(p.batch_index) != i
                    || Stamp::from(p) != at
                {
                    return Err(BAD);
                }
                if signed(p.acc).is_none() || signed(p.gyro).is_none() {
                    return Err("A sensor clipped. Turn more slowly.");
                }
            }
            let first = *self.first.get_or_insert(at);
            if let Some(last) = self.last {
                at.interval(last, first)?;
            }
            if !self.cadence.accept([at.utc, at.g_utc]) {
                return Err(CLOCK);
            }
            self.last = Some(at);
            let age = at.utc.checked_sub(first.utc).ok_or(CLOCK)?;
            self.elapsed = age.checked_sub(self.index as u64 * LEG).ok_or(CLOCK)?;
            if self.elapsed >= LEG {
                let turn =
                    Turn::from_batches(&self.raw, self.before, self.after, 90.).ok_or(MOTION)?;
                if self.index == 2 {
                    let fit =
                        Fit::train(self.turns[0].ok_or(BAD)?, self.turns[1].ok_or(BAD)?, turn)
                            .ok_or(VALIDATION)?;
                    // Private candidate only. The wizard cannot expose or save
                    // this until the same owner has both Stops and a quiet tail.
                    return Ok(Some(Report {
                        max_error: fit.max_error_deg(),
                        fit,
                    }));
                }
                self.turns[self.index] = Some(turn);
                self.index += 1;
                self.elapsed -= LEG;
                self.raw = Vec::new();
                self.before = 0;
                self.after = 0;
            }
            if self.elapsed >= READY {
                if self.raw.len() + batch.len() > MAX_ROWS {
                    return Err("Too many samples for this capture.");
                }
                self.before += usize::from(self.elapsed < BEGIN);
                self.after += usize::from(self.elapsed >= HOLD);
                self.raw.extend_from_slice(batch);
            }
            rows = &rows[n..];
        }
        Ok(None)
    }
}
#[cfg(test)]
#[path = "trial_tests.rs"]
pub(crate) mod tests;
