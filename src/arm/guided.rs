//! Offline protocol for one operator-labelled, bounded trial.
//! No file access and no hardware. The input is a contiguous synthetic buffer.
#[cfg(test)]
use crate::arm::calibration::{Q, V};
use crate::arm::calibration::{Rest, Turn, signed};
#[cfg(test)]
use crate::arm::calibration::{
    UP, axis_angle, compose, cross, dot, norm, normalized, rotate, unit,
};
use crate::arm::{Pair, Stamp};

#[cfg(test)]
impl Rest {
    /// Map a known sensor-frame direction to a known horizontal world heading.
    /// Neither the heading nor the sign convention is inferred from gravity.
    pub fn heading_reference(self, local: V, target: V) -> Option<Q> {
        let g = unit(self.a)?;
        let k = cross(g, UP);
        let c = dot(g, UP).clamp(-1., 1.);
        let tilt = if c < -0.999999999 {
            [0., 1., 0., 0.]
        } else {
            normalized([1. + c, k[0], k[1], k[2]])?
        };
        let bearing = |v: V| {
            let [x, _, z] = unit(v)?;
            let w = [x, 0., z];
            if norm(w) < 0.6 {
                return None;
            }
            unit(w)
        };
        let a = bearing(rotate(tilt, local))?;
        let b = bearing(target)?;
        compose(axis_angle(UP, dot(cross(a, b), UP).atan2(dot(a, b)))?, tilt)
    }
}

impl Turn {
    /// 'before' and 'after' count complete, stationary batches. Start the
    /// middle window before motion and end it after return to stable rest.
    pub fn from_batches(rows: &[Pair], before: usize, after: usize, degrees: f64) -> Option<Self> {
        let row = rows.first()?;
        let first = Stamp::from(row);
        let n = usize::from(first.count);
        if n == 0
            || !rows.len().is_multiple_of(n)
            || row.session == 0
            || row.stream == 0
            || row.sequence == 0
            || before < 2
            || after < 2
        {
            return None;
        }
        let end = (rows.len() / n).checked_sub(after)?;
        if before >= end {
            return None;
        }
        let mut cadence = crate::watch::arm_api::Cadence::default();
        let mut previous = first;
        let mut seq = row.sequence;
        let mut a = Vec::new();
        let mut b = Vec::new();
        let mut rates = Vec::new();
        let end_rest = rows[end * n].utc_ms;
        for (i, batch) in rows.chunks_exact(n).enumerate() {
            let s = Stamp::from(&batch[0]);
            if !cadence.accept([s.utc, s.g_utc]) {
                return None;
            }

            if s.utc == 0 || s.g_utc == 0 || s.utc.abs_diff(s.g_utc) > 1 {
                return None;
            }
            let dt = if i > 0 {
                s.seconds_per_sample(previous, first)?
            } else {
                0.
            };
            if i == before - 1 && s.utc.checked_sub(first.utc)? < 500 {
                return None;
            }
            for (k, r) in batch.iter().enumerate() {
                if Stamp::from(r) != s
                    || r.session != row.session
                    || r.stream != row.stream
                    || r.sequence != seq
                    || usize::from(r.batch_index) != k
                {
                    return None;
                }
                signed(r.acc)?;
                signed(r.gyro)?;
                seq = seq.checked_add(1)?;
                if i < before {
                    a.push((r.acc, r.gyro))
                } else if i >= end {
                    b.push((r.acc, r.gyro))
                } else {
                    rates.push((r.gyro, dt))
                }
            }
            previous = s;
        }
        if previous.utc.checked_sub(end_rest)? < 500 {
            return None;
        }
        Self::from_counts(
            Rest::from_counts(&a)?,
            Rest::from_counts(&b)?,
            degrees,
            &rates,
        )
    }
}
