//! Short controlled tilts estimate a single gyro gain and a proper basis rotation.
//! No fallback to a vendor scale. Counts remain raw until the fit and holdout pass.

pub type V = [f64; 3];
#[cfg(test)]
pub type Q = [f64; 4]; // active right-handed rotation [w,x,y,z]
#[cfg(test)]
pub(crate) const UP: V = [0., 1., 0.];
pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn mul(a: V, k: f64) -> V {
    a.map(|x| x * k)
}
pub(crate) fn sub(a: V, b: V) -> V {
    add(a, mul(b, -1.))
}
pub(crate) fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
pub(crate) fn unit(a: V) -> Option<V> {
    let n = norm(a);
    (n.is_finite() && n > 1e-8).then(|| mul(a, n.recip()))
}
fn basis(a: V, b: V) -> Option<[V; 3]> {
    let x = unit(a)?;
    let perpendicular = cross(x, unit(b)?);
    if norm(perpendicular) < 0.6 {
        return None;
    }
    let z = unit(perpendicular)?;
    Some([x, cross(z, x), z])
}
pub(crate) fn signed(a: [i16; 3]) -> Option<V> {
    a.iter()
        .all(|n| !matches!(*n, i16::MIN | i16::MAX))
        .then(|| a.map(f64::from))
}
#[cfg(test)]
pub(crate) fn normalized(q: Q) -> Option<Q> {
    let m = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    (m.is_finite() && m > 1e-8).then(|| q.map(|x| x / m))
}
#[cfg(test)]
pub(crate) fn compose(q: Q, p: Q) -> Option<Q> {
    let [w, x, y, z] = q;
    let [d, i, j, k] = p;
    normalized([
        w * d - x * i - y * j - z * k,
        w * i + x * d + y * k - z * j,
        w * j - x * k + y * d + z * i,
        w * k + x * j - y * i + z * d,
    ])
}
#[cfg(test)]
pub(crate) fn rotate(q: Q, p: V) -> V {
    let a = [q[1], q[2], q[3]];
    let u = cross(a, p);
    add(p, mul(add(mul(u, q[0]), cross(a, u)), 2.))
}
#[cfg(test)]
pub(crate) fn axis_angle(v: V, r: f64) -> Option<Q> {
    let [x, y, z] = mul(unit(v)?, (r / 2.).sin());
    normalized([(r / 2.).cos(), x, y, z])
}

/// One operator-declared stationary interval. The caller must enforce the
/// duration and the timebase. This check can reject motion, not prove rest.
#[derive(Clone, Copy)]
pub struct Rest {
    pub(super) a: V,
    pub(super) b: V,
    pub(super) peak_rate: f64,
}
impl Rest {
    pub fn from_counts(data: &[([i16; 3], [i16; 3])]) -> Option<Self> {
        if data.len() < 50 {
            return None;
        }
        let (mut a, mut b) = ([0.; 3], [0.; 3]);
        for &(x, y) in data {
            a = add(a, signed(x)?);
            b = add(b, signed(y)?)
        }
        a = mul(a, 1. / data.len() as f64);
        b = mul(b, 1. / data.len() as f64);
        unit(a)?;
        let mut peak_rate = 0_f64;
        for &(x, y) in data {
            if norm(sub(signed(x)?, a)) > 0.06 * norm(a) {
                return None;
            }
            peak_rate = peak_rate.max(norm(sub(signed(y)?, b)));
        }
        Some(Self { a, b, peak_rate })
    }
}

/// Requires one known, directed, single-axis tilt about a horizontal axis.
/// The endpoint gravity vectors are independent checks of the stated angle.
/// They cannot detect an additional twist around gravity.
#[derive(Clone, Copy)]
pub struct Turn {
    pub(super) a: Rest,
    pub(super) b: Rest,
    pub(super) raw: V,
    pub(super) physical: V,
    angle: f64,
}
impl Turn {
    #[cfg(test)]
    pub(super) fn reference_degrees(self) -> f64 {
        self.angle.to_degrees()
    }

    pub fn from_counts(
        a: Rest,
        b: Rest,
        known_degrees: f64,
        readings: &[([i16; 3], f64)],
    ) -> Option<Self> {
        if !(30.0..=135.0).contains(&known_degrees) || readings.len() < 12 {
            return None;
        }
        let angle = known_degrees.to_radians();
        let (u, v) = (unit(a.a)?, unit(b.a)?);
        let physical = unit(cross(v, u))?;
        if (dot(u, v).clamp(-1., 1.).acos() - angle).abs() > 3_f64.to_radians() {
            return None;
        }
        let bias = mul(add(a.b, b.b), 0.5);
        let mut raw = [0.; 3];
        let mut path = 0.;
        let mut total = 0.;
        for &(v, dt) in readings {
            if !(dt > 0. && dt <= 0.05) {
                return None;
            }
            let inc = mul(sub(signed(v)?, bias), dt);
            raw = add(raw, inc);
            path += norm(inc);
            total += dt;
        }
        if !(0.3..=6.).contains(&total) || norm(raw) < 0.96 * path {
            return None;
        }
        unit(raw)?;
        Some(Self {
            a,
            b,
            raw,
            physical,
            angle,
        })
    }
}

/// A common scale and a proper rotation from gyro coordinates to the
/// accelerometer basis. The third independent rotation is never part of fitting.
#[derive(Clone, Copy)]
pub struct Fit {
    pub(super) one_g: f64,
    pub(super) gain: f64,
    pub(super) zero: V,
    pub(super) gyro: [V; 3],
    pub(super) acc: [V; 3],
    /// Vector errors in radians. Index 2 is the independent holdout.
    pub(super) errors: V,
    pub(super) case: Option<CaseAxes>,
}
impl std::fmt::Debug for Fit {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Fit(<redacted>)")
    }
}

/// Screen frame inferred from the *named* 90 degree calibration poses.
/// This is not a strap alignment, a heading, or a side assignment.
#[derive(Clone, Copy)]
pub(super) struct CaseAxes {
    /// Proper orthonormal basis: 3 o'clock, 12 o'clock, screen normal.
    pub(super) axes: [V; 3],
    /// Sign of the endpoint support-force convention in this fitted frame.
    pub(super) support_sign: i8,
}
impl CaseAxes {
    fn estimate(a: Turn, b: Turn, check: Turn) -> Option<Self> {
        // Use the two training turns only. The last two endpoints must
        // independently confirm the first and second edge directions.
        let z = unit(add(unit(a.a.a)?, unit(b.a.a)?))?;
        let right = unit(b.b.a)?;
        let x = unit(sub(right, mul(z, dot(z, right))))?;
        let top = unit(cross(z, x))?;
        let support_sign = if dot(top, unit(a.b.a)?) < 0. {
            -1_i8
        } else {
            1_i8
        };
        let s = f64::from(support_sign);
        let twelve = mul(top, s);
        // A bad reference pose invalidates the case transform only. It
        // cannot change the prior gain, gyro basis, bias or vector residuals.
        for (pose, expected) in [
            (a.a, z),
            (b.a, z),
            (a.b, twelve),
            (b.b, x),
            (check.a, twelve),
            (check.b, x),
        ] {
            if dot(unit(pose.a)?, expected) < 6_f64.to_radians().cos() {
                return None;
            }
        }
        Some(Self {
            axes: [mul(x, s), top, mul(z, s)],
            support_sign,
        })
    }
}
impl Fit {
    pub fn train(a: Turn, b: Turn, holdout: Turn) -> Option<Self> {
        Self::fit(a, b, Some(holdout))
    }
    /// Run exactly the same two-reference checks before asking for the control.
    /// No report, scale or partial transform can escape from this predicate.
    pub(super) fn consistent_references(a: Turn, b: Turn) -> bool {
        Self::fit(a, b, None).is_some()
    }
    /// The control never trains the basis. Check direction only using
    /// the two references, even when the third tilt has not reached 90°.
    pub(super) fn predicts_axis(a: Turn, b: Turn, integral: V, axis: V) -> bool {
        Self::fit(a, b, None)
            .and_then(|f| unit(f.map(integral)))
            .is_some_and(|mapped| dot(mapped, axis) >= 6_f64.to_radians().cos())
    }
    fn fit(a: Turn, b: Turn, holdout: Option<Turn>) -> Option<Self> {
        let gyro = basis(a.raw, b.raw)?;
        let acc = basis(a.physical, b.physical)?;
        if holdout.is_some_and(|t| dot(t.physical, acc[2]).abs() < 0.5) {
            return None;
        }
        let gain = (a.angle * norm(a.raw) + b.angle * norm(b.raw))
            / (dot(a.raw, a.raw) + dot(b.raw, b.raw));
        if !gain.is_finite() || gain <= 0. {
            return None;
        }
        let rest = [a.a, a.b, b.a, b.b];
        let one_g = rest.iter().map(|x| norm(x.a)).sum::<f64>() / 4.;
        let zero = mul(rest.iter().fold([0.; 3], |x, y| add(x, y.b)), 0.25);
        let mut out = Self {
            one_g,
            gain,
            gyro,
            acc,
            zero,
            errors: [0.; 3],
            case: holdout.and_then(|t| CaseAxes::estimate(a, b, t)),
        };
        let transform = out;
        for (error, turn) in out.errors.iter_mut().zip([a, b].into_iter().chain(holdout)) {
            for block in [turn.a, turn.b] {
                if (norm(block.a) / one_g - 1.).abs() > 0.05
                    || block.peak_rate * gain > 0.05
                    || norm(sub(block.b, zero)) * gain > 0.02
                {
                    return None;
                }
            }
            let err = norm(sub(transform.map(turn.raw), mul(turn.physical, turn.angle)));
            if err > 3_f64.to_radians() || err > 0.05 * turn.angle {
                return None;
            }
            *error = err;
        }
        Some(out)
    }
    fn map(&self, v: V) -> V {
        let mut out = [0.; 3];
        for k in 0..3 {
            out = add(out, mul(self.acc[k], dot(v, self.gyro[k]) * self.gain))
        }
        out
    }
    #[cfg(test)]
    pub fn gyro_scale(&self) -> f64 {
        self.gain
    }
    #[cfg(test)]
    pub fn counts_per_g(&self) -> f64 {
        self.one_g
    }
    pub fn max_error_deg(&self) -> f64 {
        self.errors.into_iter().fold(0., f64::max).to_degrees()
    }
    #[cfg(test)]
    pub fn rate(&self, v: [i16; 3]) -> Option<V> {
        Some(self.map(sub(signed(v)?, self.zero)))
    }
    #[cfg(test)]
    pub fn accel(&self, v: [i16; 3]) -> Option<V> {
        Some(mul(signed(v)?, self.one_g.recip()))
    }
}
#[path = "guided.rs"]
mod guided;
