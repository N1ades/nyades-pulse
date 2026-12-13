//! Session-local wrist calibration. No driver, endpoint, settings or disk I/O.
//! UTC is a batch clock. We test, rather than assume, the other clock's scale.
#![forbid(unsafe_code)]
use crate::watch::arm_api::Pair;
use std::time::{Duration, Instant};
mod calibration;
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
impl Stamp {
    fn seconds_per_sample(self, last: Self, first: Self) -> Option<f64> {
        if self.count != last.count || !recent(self.host, last.host, 200) {
            return None;
        }
        let a = self.utc.checked_sub(last.utc)?;
        let g = self.g_utc.checked_sub(last.g_utc)?;
        if !(1..=200).contains(&a) || !(1..=200).contains(&g) {
            return None;
        }
        // Trial gate, not a D3 claim. Both clocks must behave like millisecond
        // counters before this particular model of the timebase can be used.
        for (delta, reference) in [
            (self.tick.checked_sub(last.tick)?, a),
            (self.g_tick.checked_sub(last.g_tick)?, g),
        ] {
            if delta == 0 || delta.abs_diff(reference) > 2 {
                return None;
            }
        }
        if self
            .host
            .checked_duration_since(first.host)?
            .as_millis()
            .abs_diff(u128::from(self.utc.checked_sub(first.utc)?))
            > 200
        {
            return None;
        }
        let dt = (a + g) as f64 * 0.0005 / f64::from(self.count);
        (dt <= 0.05).then_some(dt)
    }
}

mod trial;
#[cfg(test)]
pub(crate) use trial::tests::make as demo;

pub(crate) use trial::{Capture, Phase, Report};
