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
    // Equals the actual peak unless two independent, timed quiet witnesses
    // have separately bounded energy, excursion and repeated point peaks.
    // Always retain peak_rate for the raw motion detector.
    pub(super) verified_rate: f64,
    pub(super) creep: bool,
}
impl Rest {
    // The same support-magnitude guard for the final fit and any proposed
    // extension of a still pose. A collinear force can change magnitude.
    pub(super) fn compatible(self, other: Self) -> bool {
        let g = (norm(self.a) + norm(other.a)) * 0.5;
        (norm(self.a) - norm(other.a)).abs() <= 0.05 * g && !self.creep && !other.creep
    }

    pub fn from_counts(data: &[([i16; 3], [i16; 3])]) -> Option<Self> {
        Self::measured(data, &mut 0., &mut 0.)
    }
    pub(super) fn measured(
        data: &[([i16; 3], [i16; 3])],
        magnitude: &mut f64,
        drift: &mut f64,
    ) -> Option<Self> {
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
            let delta = norm(sub(signed(x)?, a));
            *magnitude = magnitude.max(delta / norm(a));
            if delta > 0.06 * norm(a) {
                return None;
            }
            peak_rate = peak_rate.max(norm(sub(signed(y)?, b)));
        }
        // Estimate consistency of the rest direction across three subwindows.
        // Six percent for individual samples is not an uncertainty bound on g.
        let creep = data.chunks(data.len().div_ceil(3)).any(|slice| {
            let sum = slice
                .iter()
                .fold([0.; 3], |v, (p, _)| add(v, p.map(f64::from)));
            let denom = norm(sum) * norm(a);
            if denom > 0. {
                *drift = drift.max((dot(sum, a) / denom).clamp(-1., 1.).acos().to_degrees());
            }
            dot(sum, a) < 1.5_f64.to_radians().cos() * denom
        });
        Some(Self {
            a,
            b,
            peak_rate,
            verified_rate: peak_rate,
            creep,
        })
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
    witnesses: Option<[Witness; 3]>,
}
impl Turn {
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
            witnesses: None,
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
    /// the first two references, independent of the final arc extent.
    pub(super) fn predicts_axis(a: Turn, b: Turn, integral: V, axis: V) -> bool {
        Self::fit(a, b, None)
            .and_then(|f| unit(f.map(integral)))
            .is_some_and(|mapped| dot(mapped, axis) >= 6_f64.to_radians().cos())
    }
    fn fit(a: Turn, b: Turn, holdout: Option<Turn>) -> Option<Self> {
        let natural = a.witnesses.is_some();
        if natural != b.witnesses.is_some()
            || holdout.is_some_and(|c| c.witnesses.is_some() != natural)
        {
            return None;
        }
        if natural {
            let frame = GuideAxes::from_references(a, b)?;
            if holdout.is_some_and(|c| !frame.start(c.a.a) || !frame.axis(c.physical)) {
                return None;
            }
            // The common calibration may not average away inconsistent individual gains.
            let (ga, gb) = (a.angle / norm(a.raw), b.angle / norm(b.raw));
            if (ga - gb).abs() > 0.05 * ga.min(gb) {
                return None;
            }
        }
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
            case: holdout.and_then(|t| {
                if natural {
                    GuideAxes::from_references(a, b)?.frame(t)
                } else {
                    CaseAxes::estimate(a, b, t)
                }
            }),
        };
        let transform = out;
        for (error, turn) in out.errors.iter_mut().zip([a, b].into_iter().chain(holdout)) {
            for block in [turn.a, turn.b] {
                if (norm(block.a) / one_g - 1.).abs() > 0.05
                    || block.verified_rate * gain > 0.05
                    || norm(sub(block.b, zero)) * gain > 0.02
                {
                    return None;
                }
            }
            let err = norm(sub(transform.map(turn.raw), mul(turn.physical, turn.angle)));
            if err > 3_f64.to_radians() || err > 0.05 * turn.angle {
                return None;
            }
            if let Some(samples) = turn.witnesses {
                let mut last = Witness::default();
                let limit = 3_f64.to_radians().min(0.05 * turn.angle);
                for point in samples.into_iter().chain([Witness {
                    omega: turn.raw,
                    angle: turn.angle,
                }]) {
                    let (delta, span) = (sub(point.omega, last.omega), point.angle - last.angle);
                    // The holdout can veto the fit, never update it.
                    if norm(sub(transform.map(delta), mul(turn.physical, span))) > limit
                        || norm(sub(
                            transform.map(point.omega),
                            mul(turn.physical, point.angle),
                        )) > limit
                    {
                        return None;
                    }
                    last = point;
                }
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

/// Broad motion range, not target angles. At 55 degrees the midpoint of a
/// horizontal arc is already 11% of g above its endpoint chord. Up to 110
/// degrees, projection onto a labelled screen edge stays >= sin(55 degrees).
pub(super) const MIN_ARC: f64 = 55.;
pub(super) const MAX_ARC: f64 = 110.;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NaturalError {
    Short,
    Long,
    TooFast,
    Unsteady,
    Axis,
    Bend,
    Bias,
    Control,
}

/// Consume validated observations without copying an entire motion into
/// a second, expanded vector. Test fixtures also supply direct timed rows.
pub(super) trait Reading {
    fn at_rest(&self) -> bool {
        false
    }
    fn reading(&self) -> ([i16; 3], [i16; 3], f64);
}
#[cfg(test)]
impl Reading for ([i16; 3], [i16; 3], f64) {
    fn reading(&self) -> ([i16; 3], [i16; 3], f64) {
        *self
    }
}

// Keep three integrated checkpoints, not raw telemetry. The fit checks
// their vectors with the two-reference transform, including on the third arc.
#[derive(Clone, Copy, Default)]
struct Witness {
    omega: V,
    angle: f64,
}

impl Turn {
    /// An actual tilt angle is observable from gravity only when the axis is
    /// horizontal. A rotation around an inclined axis traces a SMALL circle.
    /// Check curvature, heading and rate along the arc, not just its endpoints.
    /// This cannot distinguish every combination of linear force and rotation.
    pub(super) fn natural(
        a: Rest,
        b: Rest,
        readings: &[impl Reading],
    ) -> Result<Self, NaturalError> {
        use NaturalError::*;
        let u = unit(a.a).ok_or(Unsteady)?;
        let v = unit(b.a).ok_or(Unsteady)?;
        let plane = cross(v, u);
        let angle = norm(plane).atan2(dot(u, v));
        let g = (norm(a.a) + norm(b.a)) * 0.5;
        if !a.compatible(b) {
            return Err(Unsteady);
        }
        // Two quantized unit directions. Never round the angle used to fit.
        let rounding = 3_f64.sqrt().atan2(g).min(0.1_f64.to_radians());
        if angle + rounding < MIN_ARC.to_radians() {
            return Err(Short);
        }
        if angle - rounding > MAX_ARC.to_radians() {
            return Err(Long);
        }
        let physical = unit(plane).ok_or(Axis)?;
        let center = unit(add(u, v)).ok_or(Axis)?;
        let bias = mul(add(a.b, b.b), 0.5);
        let mut raw = [0.; 3];
        let (mut length, mut energy, mut duration) = (0., 0., 0.);
        // The absolute length of many samples of zero-mean stationary
        // noise grows with waiting time. Sum the signed vector instead,
        // over short bins *only* for overlaps of verified dual-clock
        // plateaux. Never discard signed rate, energy or any acceleration.
        let (mut quiet, mut quiet_time) = ([0.; 3], 0.);

        for row in readings {
            let (acc, gyro, dt) = row.reading();
            if !(dt > 0. && dt <= 0.05) {
                return Err(Unsteady);
            }
            let acc = signed(acc).ok_or(Unsteady)?;
            if (norm(acc) / g - 1.).abs() > 0.20 {
                return Err(Unsteady);
            }
            let w = sub(signed(gyro).ok_or(Unsteady)?, bias);
            raw = add(raw, mul(w, dt));
            if !row.at_rest() || quiet_time >= 0.050 {
                length += norm(quiet);
                quiet = [0.; 3];
                quiet_time = 0.;
            }
            if row.at_rest() {
                quiet = add(quiet, mul(w, dt));
                quiet_time += dt;
            } else {
                length += norm(w) * dt;
            }
            energy += dot(w, w) * dt;
            duration += dt;
        }
        length += norm(quiet);
        if readings.len() < 12 || duration + 1e-9 < 0.3 {
            return Err(TooFast);
        }
        let total = norm(raw);
        let direction = unit(raw).ok_or(Bend)?;
        if total < 0.96 * length {
            return Err(Bend);
        }
        // Effective duration equals the true active width of a rectangular
        // pulse. Waiting at either end cannot turn a short impulse into a tilt.
        // Allow one millisecond of UTC quantization, not a whole batch.
        if length * length < 0.299 * energy {
            return Err(TooFast);
        }
        let local = angle / total;
        if a.verified_rate * local > 0.05
            || b.verified_rate * local > 0.05
            || norm(sub(a.b, b.b)) * local > 0.04
        {
            return Err(Bias);
        }
        let limit = 3_f64.to_radians().min(0.05 * angle);
        // A whole motion bin is about 50 ms, not a percentage of the total
        // capture. A pause does not change the dimension of a gesture.
        let width = (0.050 * readings.len() as f64 / duration).round().max(1.) as usize;
        let mut witnesses = [Witness::default(); 3];
        let mut best = [f64::INFINITY; 3];
        let mut integrated = [0.; 3];
        let mut previous = Witness::default();
        let mut max_angle = 0_f64;
        let (mut lever, mut transverse) = (0., 0.);
        let mut pause_origin = None;
        for chunk in readings.chunks(width) {
            let (mut acc_sum, mut prefix_sum) = ([0.; 3], [0.; 3]);
            let mut duration = 0.;
            for row in chunk {
                if !row.at_rest() {
                    pause_origin = None;
                }
                let origin = if row.at_rest() {
                    Some(*pause_origin.get_or_insert(integrated))
                } else {
                    None
                };

                let (acc, gyro, dt) = row.reading();
                integrated = add(
                    integrated,
                    mul(sub(signed(gyro).ok_or(Unsteady)?, bias), dt),
                );
                // A quiet flag cannot conceal coherent rate drift,
                // yaw or a gradual change of direction during a hold.
                if origin.is_some_and(|start| norm(sub(integrated, start)) * local > limit) {
                    return Err(Bias);
                }
                acc_sum = add(acc_sum, mul(signed(acc).ok_or(Unsteady)?, dt));
                prefix_sum = add(prefix_sum, mul(integrated, dt));
                duration += dt;
            }
            let mean = mul(acc_sum, 1. / duration);
            let dir = unit(mean).ok_or(Unsteady)?;
            if (norm(mean) / g - 1.).abs() > 0.12 {
                return Err(Unsteady);
            }
            let omega = mul(prefix_sum, 1. / duration);
            let observed = dot(cross(dir, u), physical).atan2(dot(dir, u));
            let along = dot(omega, direction);
            let sideways = norm(sub(omega, mul(direction, along)));
            let offset = dot(physical, dir);
            if offset.abs() > 6_f64.to_radians().sin()
                || observed < max_angle - limit
                || observed > angle + limit
                || sideways * local > limit
                || (observed - along * local).abs() > 2. * limit
            {
                return Err(Bend);
            }
            max_angle = max_angle.max(observed);
            let now = Witness {
                omega,
                angle: observed,
            };
            let delta = sub(omega, previous.omega);
            let mismatch = norm(sub(
                mul(delta, local),
                mul(direction, observed - previous.angle),
            ));
            if mismatch > 2. * limit {
                return Err(Bend);
            }
            previous = now;
            let position = observed / angle;
            if (0.15..=0.85).contains(&position) && !chunk.iter().all(Reading::at_rest) {
                // In the plane of a small circle, departure from the great
                // circle is proportional to height above the endpoint chord.
                // RMS prevents opposite departures from cancelling each other.
                let height = dot(center, dir) - (0.5 * angle).cos();
                transverse += duration * offset * offset;
                lever += duration * height * height;
            }
            for (i, d) in best.iter_mut().enumerate() {
                let dist = (position - (i + 1) as f64 * 0.25).abs();
                if dist < *d {
                    *d = dist;
                    witnesses[i] = now;
                }
            }
        }
        if best.into_iter().any(|d| d > 0.125)
            || lever <= 1e-10
            || transverse > lever * 6_f64.to_radians().tan().powi(2)
        {
            return Err(Bend);
        }
        let mut last = Witness::default();
        for p in witnesses.into_iter().chain([Witness { omega: raw, angle }]) {
            if p.angle <= last.angle {
                return Err(Bend);
            }
            let expected = mul(direction, p.angle - last.angle);
            if norm(sub(mul(sub(p.omega, last.omega), local), expected)) > limit {
                return Err(Control);
            }
            last = p;
        }
        Ok(Self {
            a,
            b,
            raw,
            physical,
            angle,
            witnesses: Some(witnesses),
        })
    }
}
/// The motion labels identify the case edges. Incomplete tilts end with
/// a component along the screen normal; project it out, not into the frame.
#[derive(Clone, Copy)]
struct GuideAxes {
    z: V,
    x: V,
    y: V,
}
impl GuideAxes {
    fn from_references(a: Turn, b: Turn) -> Option<Self> {
        let u = unit(a.a.a)?;
        let v = unit(b.a.a)?;
        if dot(u, v) < 12_f64.to_radians().cos()
            || dot(a.physical, b.physical).abs() > 12_f64.to_radians().sin()
        {
            return None;
        }
        let z = unit(add(u, v))?;
        let projection = |p: V| unit(sub(p, mul(z, dot(z, p))));
        let x = projection(b.b.a)?;
        let y = projection(a.b.a)?;
        if dot(x, y).abs() > 12_f64.to_radians().sin() {
            return None;
        }
        Some(Self { x, y, z })
    }
    fn start(self, pose: V) -> bool {
        let Some(p) = unit(pose) else { return false };
        let d = dot(p, self.z);
        d.abs() <= 6_f64.to_radians().sin()
            && unit(sub(p, mul(self.z, d)))
                .is_some_and(|p| dot(p, self.y) >= 12_f64.to_radians().cos())
    }
    fn axis(self, axis: V) -> bool {
        unit(axis)
            .zip(unit(cross(self.x, self.y)))
            .is_some_and(|(a, h)| dot(a, h) >= 12_f64.to_radians().cos())
    }
    fn frame(self, c: Turn) -> Option<CaseAxes> {
        let top = unit(cross(self.z, self.x))?;
        let sign = if dot(top, self.y) < 0. { -1_i8 } else { 1_i8 };
        let s = f64::from(sign);
        let twelve = mul(top, s);
        let tol = 6_f64.to_radians().cos();
        if dot(self.y, twelve) < tol
            || dot(unit(c.a.a)?, twelve) < tol
            || dot(c.physical, unit(cross(self.x, twelve))?) < tol
        {
            return None;
        }
        // Check the direction and plane, not a nominal right angle.
        let finish = add(mul(twelve, c.angle.cos()), mul(self.x, c.angle.sin()));
        if dot(unit(c.b.a)?, finish) < tol {
            return None;
        }
        Some(CaseAxes {
            axes: [mul(self.x, s), top, mul(self.z, s)],
            support_sign: sign,
        })
    }
}
impl Fit {
    pub(super) fn third_start(a: Turn, b: Turn, pose: V) -> bool {
        GuideAxes::from_references(a, b).is_some_and(|r| r.start(pose))
    }
    pub(super) fn third_axis(a: Turn, b: Turn, axis: V) -> bool {
        GuideAxes::from_references(a, b).is_some_and(|r| r.axis(axis))
    }
}

#[cfg(test)]
#[path = "calibration_natural_tests.rs"]
mod natural_tests;
