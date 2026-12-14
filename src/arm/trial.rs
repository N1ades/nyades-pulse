//! Foreground-only capture. Fit two independent observed arcs and use a
//! third independent turn for validation. No mounting or endpoint output.
use super::calibration::{Rest, V, add, cross, dot, mul, norm, sub, unit};
use super::{Fit, Instant, Pair, Stamp, Turn, calibration::signed, recent};
// Arm only on a real stable suffix. No time spent waiting counts as a turn.
// If the user leaves this screen in the foreground without completing a
// step or deliberately retrying, release the stream instead of running forever.
pub(super) const IDLE_MS: u64 = 60_000;
// Position sensitivity for triggering capture, not a goal for the wearer.
const MOVE: f64 = 3.0;
// Bound the transient data for one tilt. Never accumulate a session log.
// We validate identity, both clocks, continuity, freshness and batch
// indices before packing. Only XYZ and the exact batch intervals enter
// the fit. 8192 * 16 bytes covers the *entire* step watchdog at ~98 Hz.
#[derive(Clone, Copy)]
struct Sample {
    acc: [i16; 3],
    gyro: [i16; 3],
    a_ms: u8,
    g_ms: u8,
    count: u8,
    paused: bool,
}
impl Sample {
    fn dt(self) -> f64 {
        (f64::from(self.a_ms) + f64::from(self.g_ms)) * 0.0005 / f64::from(self.count)
    }
}
impl super::calibration::Reading for Sample {
    fn at_rest(&self) -> bool {
        self.paused
    }
    fn reading(&self) -> ([i16; 3], [i16; 3], f64) {
        (self.acc, self.gyro, self.dt())
    }
}
const MAX_ROWS: usize = (128 * 1024) / std::mem::size_of::<Sample>();
const CLOCK: &str = "U07: An irregular interval may indicate a missing pair.";
const BAD: &str = "The sample sequence changed. Start a new calibration.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Prepare,
    Still,
    Turn,
    Hold,
    Retry,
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
        // A sensor-only export cannot silently claim a mounting.
        super::profile::save(self.fit, if self.has_case_axes() { wear } else { None })
    }
}
#[derive(Default)]
struct Trial {
    cadence: crate::watch::arm_api::Cadence,
    fallback: Option<TailAudit>,
    // One whole 9-pair anomaly may interrupt an otherwise regular 10-pair
    // run. We cannot infer where that pair went or interpolate a turn.
    split_at: Option<usize>,
    regular: u32,
    periods: [Option<(u64, u64)>; 2],
    owner: (u64, u64),
    index: usize,
    start: Option<u64>,
    elapsed: u64,
    turn: Option<Rest>,
    // Direction only. After an unusable sweep, do not arm on its far
    // endpoint. A new attempt needs a settled return, not a countdown.
    home: Option<V>,
    phase: Phase,
    ui: Progress,

    seq: u64,
    first: Option<Stamp>,
    last: Option<Stamp>,
    before: usize,

    // Maximal settled partial arc and its plane; never walk the
    // reference through a succession of small reversals.
    partial: Option<(f64, V)>,
    // One fixed-size rest witness. No second motion buffer or wall-clock
    // timeout. A pause can only be extended on real, complete windows.
    still: Option<Witness>,
    probe: Option<Witness>,
    raw: Vec<Sample>,
    turns: [Option<Turn>; 2],
}

impl Default for Phase {
    fn default() -> Self {
        Self::Prepare
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Issue {
    Batch,
    Position,
    Still,
    TooFast,
    Short,
    Long,
    Bend,
    Axis,
    Tilt,
    Control,
    Unsteady,
    Bias,
    NoMotion,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum RestGate {
    #[default]
    Window,
    Tilt,
    Gravity,
    Rotation,
    Noise,
    Zero,
    Drift,
    Pause,
}

#[derive(Clone, Copy)]
struct Witness {
    pose: Rest,
    end: usize,
    through: usize,
    gate: RestGate,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RestRates {
    pub rms: f64,
    pub excursion_deg: f64,
    pub max_events: u32,
    pub limit_deg: f64,
}
// Scalar decision evidence only. A successful segment is not a verified profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TailResult {
    Pose,
    Sparse,
    Energy,
    Excursion,
    Recurrent,
    Inconsistent,
    Recovered,
    NoPlateau,
    Budget,
    Gravity,
    Spin,
    Geometry,
}
#[derive(Clone, Copy)]
pub(crate) struct TailAudit {
    pub rates: Option<RestRates>,
    pub step: u8,
    pub original: Check,
    pub reduced: Check,
    pub outcome: TailResult,
}
/// One comparison only: never the samples, pose, axis, bias or fitted profile.
/// Windows use the shorter of the two measured sensor time spans.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Check {
    pub ms: u32,
    pub pairs: u32,
    pub metric: Option<Criterion>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Criterion {
    Degrees(f64, f64),
    Percent(f64, f64),
    Counts(f64, f64),
    Rate(f64, f64),
}
impl Check {
    fn window(rows: &[Sample], n: usize) -> Self {
        let (ms_a, ms_g) = rows
            .chunks_exact(n)
            .skip(1)
            .fold((0u32, 0u32), |(a, b), g| {
                (a + u32::from(g[0].a_ms), b + u32::from(g[0].g_ms))
            });
        Self {
            ms: ms_a.min(ms_g),
            pairs: rows.len() as u32,
            metric: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Progress {
    pub rates: Option<RestRates>,
    pub check: Check,
    pub angle: Option<f64>,
    // Unsigned gravity-vector change from the starting rest. This is
    // never a verified case heading or a calibration score.
    pub tilt: Option<f64>,
    pub gate: RestGate,
    pub issue: Option<Issue>,

    pub done: [Option<f64>; 2],
}
impl Capture {
    // A coarse cue, not acceptance. Dynamic acceleration can change the
    // estimate. Only the full rest and path checks decide the step.
    pub(crate) fn pause_cue(&self) -> bool {
        self.0.as_ref().is_some_and(|t| {
            t.phase == Phase::Turn && t.ui.tilt.is_some_and(|v| v >= super::calibration::MIN_ARC)
        })
    }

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

        (t.index, t.phase, IDLE_MS.saturating_sub(t.elapsed))
    }
    pub(crate) fn progress(&self) -> Progress {
        self.0.as_ref().map_or_else(Default::default, |c| c.ui)
    }
    pub(crate) fn fresh(&self, now: Instant) -> bool {
        self.0
            .as_ref()
            .and_then(|trial| trial.last)
            .is_some_and(|s| recent(now, s.host, 200))
    }
    /// Explicit local action only; neither a radio request nor a new owner.
    pub(crate) fn retry(&mut self, step: usize) -> bool {
        let Some(t) = self.0.as_mut() else {
            return false;
        };
        if t.index != step || t.last.is_none() {
            return false;
        }
        t.clear_step();
        true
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
        stats.changed = None;
        stats.fallback = None;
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
        let mut result = None;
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
            let Some(batch) = rows.get(..n) else {
                if stats.changed.is_none() {
                    stats.changed = Some(super::BatchChange::new(
                        at,
                        self.last,
                        rows.len() as u16,
                        at.count,
                        true,
                    ));
                }
                return Err("B03: Incomplete sensor batch.");
            };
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
            let mut discard = false;
            if let Some(last) = self.last {
                if first.count == 10 && (last.count != 10 || at.count != 10) {
                    const SIZE: &str = "B02: Batch size changed.";
                    let returning =
                        last.count == 9 && at.count == 10 && self.split_at == Some(self.index);
                    if !returning {
                        stats.changed =
                            Some(super::BatchChange::new(at, Some(last), at.count, 10, false));
                    }
                    at.measured_interval(last, first)?;
                    let deltas = [at.utc - last.utc, at.g_utc - last.g_utc];
                    // UTC marks a whole batch; a 9-pair interval can be
                    // attached to either edge. Check both measured periods
                    // against the established envelope with endpoint rounding.
                    let plausible = self.periods.iter().zip(deltas).all(|(limits, dt)| {
                        limits.is_some_and(|(lo, hi)| {
                            dt.saturating_add(2) * 10 >= lo * 9 && dt <= hi + 2
                        })
                    });
                    if !plausible || result.is_some() {
                        return Err(SIZE);
                    }
                    if !returning {
                        if last.count != 10
                            || at.count != 9
                            || self.regular < 6
                            || self.split_at == Some(self.index)
                        {
                            return Err(SIZE);
                        }
                        self.split_at = Some(self.index);
                        self.regular = 0;
                        discard = true;
                    }
                } else {
                    if at.count != last.count {
                        stats.changed = Some(super::BatchChange::new(
                            at,
                            Some(last),
                            at.count,
                            last.count,
                            false,
                        ));
                    }
                    at.interval(last, first)?;
                    if at.count == 10 {
                        for (slot, dt) in self
                            .periods
                            .iter_mut()
                            .zip([at.utc - last.utc, at.g_utc - last.g_utc])
                        {
                            let (low, high) = slot.get_or_insert((dt, dt));
                            *low = (*low).min(dt);
                            *high = (*high).max(dt);
                        }
                    }
                }
            }
            if !self.cadence.accept([at.utc, at.g_utc]) {
                return Err(CLOCK);
            }

            self.elapsed = at
                .utc
                .checked_sub(*self.start.get_or_insert(at.utc))
                .ok_or(CLOCK)?;
            stats.step_ms = self.elapsed;
            if self.elapsed >= IDLE_MS {
                return Err("No step completed for 60 s. Both sensors were asked to stop.");
            }
            if discard {
                // Keep the original deadline, sequence, clock history, home
                // and accepted turns. No sample from this run crosses the gap.
                self.reject(Issue::Batch);
                self.ui.check = Check::default();
                self.ui.rates = None;
                self.ui.gate = RestGate::Window;
                self.partial = None;
                self.before = 0;
                if let Some(note) = stats.changed.as_mut() {
                    note.recovered = true
                }
            } else if result.is_none() {
                self.regular = self.regular.saturating_add(1);
                result = self.add_batch(batch, at)?;
                if let Some(mut item) = self.fallback.take() {
                    // A tentative geometry result cannot reach the journal as
                    // recovered unless the ordinary capture advanced the step.
                    if item.outcome == TailResult::Geometry
                        && (self.index >= usize::from(item.step) || result.is_some())
                    {
                        item.outcome = TailResult::Recovered;
                    } else if item.outcome == TailResult::Pose
                        && (self.index >= usize::from(item.step) || result.is_some())
                    {
                        item.outcome = TailResult::Sparse;
                    }
                    stats.fallback = Some(item);
                }
            }
            self.last = Some(at);
            rows = &rows[n..];
        }
        Ok(result)
    }
}

#[path = "guide.rs"]
mod guide;
#[cfg(test)]
#[path = "trial_tests.rs"]
pub(crate) mod tests;
