//! Session-local wrist calibration. File I/O is limited to explicit profile export.
//! UTC times batches. The other monotonic counter has no proven scale.
#![forbid(unsafe_code)]
use crate::watch::arm_api::Pair;
use std::time::{Duration, Instant};
mod calibration;
pub(crate) mod profile;
use calibration::{Fit, Turn};
#[cfg(test)]
mod peer;
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    host: Instant,
    utc: u64,
    g_utc: u64,
    tick: u64,
    g_tick: u64,
    count: u16,
}
impl From<&Pair> for Stamp {
    fn from(p: &Pair) -> Self {
        Self {
            host: p.received,
            utc: p.utc_ms,
            g_utc: p.gyro_utc_ms,
            tick: p.tick,
            g_tick: p.gyro_tick,
            count: p.batch_count,
        }
    }
}
fn recent(now: Instant, t: Instant, max_ms: u64) -> bool {
    now.checked_duration_since(t)
        .is_some_and(|x| x <= Duration::from_millis(max_ms))
}
// UTC milliseconds from both sensors are the only sample timebase.
// The device-local tick is a separate counter of unknown scale and epoch.
// Its order must agree; its numeric value cannot be compared to UTC.
impl Stamp {
    fn interval(self, last: Self, first: Self) -> Result<f64, &'static str> {
        if self.count == 0 || self.count != last.count {
            return Err("B02: Batch size changed.");
        }
        let Some(host_gap) = self.host.checked_duration_since(last.host) else {
            return Err("H03: Arrival order changed.");
        };
        if host_gap > Duration::from_millis(200) {
            return Err("H04: PC arrivals were more than 200 ms apart.");
        }
        if self.tick <= last.tick {
            return Err("T01: Accelerometer tick repeated or moved backwards.");
        }
        if self.g_tick <= last.g_tick {
            return Err("T02: Gyroscope tick repeated or moved backwards.");
        }
        let a = self
            .utc
            .checked_sub(last.utc)
            .filter(|v| *v != 0)
            .ok_or("U03: Accelerometer UTC repeated or moved backwards.")?;
        let g = self
            .g_utc
            .checked_sub(last.g_utc)
            .filter(|v| *v != 0)
            .ok_or("U04: Gyroscope UTC repeated or moved backwards.")?;
        if a > 200 || g > 200 {
            return Err("U05: Sensor timestamps were more than 200 ms apart.");
        }
        let elapsed = self
            .host
            .checked_duration_since(first.host)
            .ok_or("H03: Arrival order changed.")?
            .as_millis();
        let delta = self
            .utc
            .checked_sub(first.utc)
            .ok_or("U03: Accelerometer UTC moved backwards.")?;
        if elapsed.abs_diff(u128::from(delta)) > 200 {
            return Err("H05: PC and watch elapsed times differed by over 200 ms.");
        }
        let dt = (a + g) as f64 * 0.0005 / f64::from(self.count);
        (dt <= 0.05)
            .then_some(dt)
            .ok_or("U06: Mean sample interval exceeded 50 ms.")
    }
    fn seconds_per_sample(self, last: Self, first: Self) -> Option<f64> {
        self.interval(last, first).ok()
    }
}

#[derive(Default, Clone, Copy)]
struct Span(Option<(u64, u64)>);
impl Span {
    fn push(&mut self, v: u64) {
        let range = self.0.get_or_insert((v, v));
        range.0 = range.0.min(v);
        range.1 = range.1.max(v);
    }
}
impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            None => f.write_str("-"),
            Some((l, h)) if l == h => write!(f, "{l}"),
            Some((l, h)) => write!(f, "{l}..{h}"),
        }
    }
}
/// Summary of elapsed differences only. No sample values, absolute clocks,
/// identifiers, storage, network output or cross-session retention.
#[derive(Clone, Copy, Default)]
pub(crate) struct Timing {
    pub batches: u32,
    n: Span,
    utc: [Span; 2],
    ticks: [Span; 2],
    host: Span,
    skew: u64,
    age: u128,
    drift: u128,
}
impl Timing {
    fn age(&mut self, now: Instant, at: Instant) {
        self.age = self.age.max(now.saturating_duration_since(at).as_millis());
    }
    fn observe(&mut self, now: Instant, at: Stamp, last: Option<Stamp>, first: Option<Stamp>) {
        self.age(now, at.host);
        self.n.push(u64::from(at.count));
        self.batches = self.batches.saturating_add(1);
        self.skew = self.skew.max(at.utc.abs_diff(at.g_utc));
        if let Some(l) = last {
            self.host.push(
                u64::try_from(at.host.saturating_duration_since(l.host).as_millis())
                    .unwrap_or(u64::MAX),
            );
            self.utc[0].push(at.utc.saturating_sub(l.utc));
            self.utc[1].push(at.g_utc.saturating_sub(l.g_utc));
            self.ticks[0].push(at.tick.saturating_sub(l.tick));
            self.ticks[1].push(at.g_tick.saturating_sub(l.g_tick));
        }
        if let Some(f) = first {
            self.drift = self.drift.max(
                at.host
                    .saturating_duration_since(f.host)
                    .as_millis()
                    .abs_diff(u128::from(at.utc.saturating_sub(f.utc))),
            );
        }
    }
    pub fn lines(&self) -> [String; 2] {
        [
            format!(
                "{} batches, n {} | UTC A/G {} / {} ms | pair offset max {} ms",
                self.batches, self.n, self.utc[0], self.utc[1], self.skew
            ),
            format!(
                "Tick A/G {} / {} | PC {} ms | age {} ms | drift {} ms",
                self.ticks[0], self.ticks[1], self.host, self.age, self.drift
            ),
        ]
    }
}

mod trial;
#[cfg(test)]
pub(crate) use trial::tests::{make as demo, paced as demo_tilt, plateau as demo_plateau};

pub(crate) use trial::{Capture, Issue, Phase, Progress, Report, RestGate};
