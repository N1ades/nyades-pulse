//! Foreground preview only. A hand is NOT a rigid proxy for forearm
//! orientation. No calibrated rates, world-heading integration, driver,
//! network, coordinates in logs, or dependence on a saved manual fit.
#![forbid(unsafe_code)]
use crate::{vr_source::Pose, watch::arm_api::Pair};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
pub(crate) type V = [f64; 3];
#[path = "elbow/endpoint.rs"]
#[allow(dead_code, reason="offline-verified skeletal adapter, no registered live actions")]
pub(crate) mod endpoint;
const Y: V = [0., 1., 0.];
const SIDE: f64 = 0.18;
const DROP: f64 = 0.23;
const BEHIND: f64 = 0.07;
// Fixed drawing proportions in metres, not measurements of the wearer.
// The optical endpoint is a raw device origin, not a grip, aim or wrist.
// LOWER is a drawing length to that controller, not an anatomical forearm.
const ARM: f64 = 0.31;
const LOWER: f64 = 0.33;
const MAX_AGE: Duration = Duration::from_millis(200);
pub(crate) const POSE_AGE: Duration = Duration::from_millis(80);
const OBS_AGE: Duration = Duration::from_secs(25);
const LIMIT: usize = 24;
const GRID: i32 = 16;
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> Option<V> {
    let n = len(a);
    (n.is_finite() && n > 1e-8).then(|| mul(a, 1. / n))
}
fn horizontal(a: V) -> Option<V> {
    // Do not normalize a near-vertical HMD right axis into an arbitrary
    // left/right direction. Same usable heading floor as the dashboard.
    let flat = [a[0], 0., a[2]];
    if len(flat) <= 0.30 { return None; }
    unit(flat)
}
fn angle(a: V, b: V) -> f64 {
    dot(a, b).clamp(-1., 1.).acos().to_degrees()
}
fn fresh(now: Instant, t: Instant, max: Duration) -> bool {
    now.checked_duration_since(t).is_some_and(|d| d <= max)
}
pub(crate) fn usable(now: Instant, p: Pose) -> bool {
    fresh(now, p.at, POSE_AGE)
        && p.epoch != 0
        && [p.head, p.hand]
            .into_iter()
            .all(|v| len(v).is_finite() && len(v) > 1e-6)
        && [p.right, p.forward, p.up]
            .into_iter()
            .all(|v| (len(v) - 1.).abs() < 0.02)
        && dot(p.right, p.forward).abs() < 0.02
        && horizontal(p.right).is_some()
}
#[derive(Clone, Copy)]
struct Circle {
    center: V,
    reach: f64,
    normal: V,
    high: V,
    side: V,
    r: f64,
    baseline: f64,
    span: f64,
}
impl Circle {
    fn from_points(s: V, w: V, upper: f64, lower: f64) -> Option<Self> {
        let span = sub(w, s);
        let d = len(span);
        if !d.is_finite() || !upper.is_finite() || !lower.is_finite()
            || d < (upper - lower).abs() || d > upper + lower || lower <= 0. || upper <= 0. {
            return None;
        }
        let normal = unit(span)?;
        let along = (upper * upper - lower * lower + d * d) / (2. * d);
        let r = (upper * upper - along * along).max(0.).sqrt();
        let center = add(s, mul(normal, along));
        let high =
            unit(sub(Y, mul(normal, normal[1]))).or_else(|| unit(cross(normal, [1., 0., 0.])))?;
        let side = unit(cross(normal, high))?;
        Some(Self {
            center,
            reach: d,
            normal,
            high,
            side,
            r,
            baseline: (w[1] - center[1]) / lower,
            span: (r * high[1] / lower).abs(),
        })
    }
    fn prior(self, right: V) -> Option<V> {
        // A visible heuristic, not evidence. Neither wrist angle, handedness
        // nor the previous frame may disambiguate gravity hypotheses.
        // Aiming nearly along the segment makes the projected bend direction
        // ill-conditioned. If the existing drawing uncertainty reaches the
        // singular line, neither branch has priority. Withdraw; never hold.
        let aim = unit(sub(mul(right, 0.65), Y))?;
        let transverse = sub(aim, mul(self.normal, dot(aim, self.normal)));
        if len(transverse) * self.reach <= MODEL_METRES { return None; }
        let v = unit(transverse)?;
        Some(add(self.center, mul(v, self.r)))
    }
    fn solutions(self, c: f64) -> (V, V) {
        let middle = add(self.center, mul(self.high, c * self.r));
        let side = mul(self.side, (1. - c * c).max(0.).sqrt() * self.r);
        (add(middle, side), sub(middle, side))
    }
    #[cfg(test)]
    fn intersections(&self, h: f64) -> Option<(V, V)> {
        if self.span <= 1e-8 {
            return None;
        }
        let c = (self.baseline - h) / self.span;
        (c.abs() <= 1.).then(|| self.solutions(c))
    }
    fn band(self, h: Bounds) -> Option<Band> {
        if self.span < 1e-5 {
            return None;
        }
        let lo = ((self.baseline - h.max) / self.span).max(-1.);
        let hi = ((self.baseline - h.min) / self.span).min(1.);
        // Only report a restriction if the removed region would be
        // visibly larger than the assumed grip/model uncertainty.
        if lo >= hi || (2. - (hi - lo)) * self.r * self.high[1] < MODEL_METRES {
            return None;
        }
        Some(Band {
            circle: self,
            lo,
            hi,
        })
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Band {
    circle: Circle,
    lo: f64,
    hi: f64,
}
impl Band {
    /// Both mirror branches are returned as equal candidates. There is
    /// deliberately no best single elbow or output-to-driver method.
    pub(crate) fn branches(self, t: f64) -> (V, V) {
        self.circle
            .solutions(self.lo + (self.hi - self.lo) * t.clamp(0., 1.))
    }
    /// Closest point on the continuous bilateral arc to an explicit visual
    /// prior. This is not a physiological measurement, even when reachable.
    pub(crate) fn closest_proxy(self, target: V) -> Option<V> {
        let v=sub(target,self.circle.center);
        let a=dot(v,self.circle.high);
        let b=dot(v,self.circle.side);
        let norm=a.hypot(b);
        if !norm.is_finite() || norm<1e-7 {return None;}
        let preferred=(a/norm).clamp(self.lo,self.hi);
        // Keep the visual prior strong, but move slightly toward the fresh
        // watch interval's center even when the prior already lies inside.
        let c=0.82*preferred+0.18*(0.5*(self.lo+self.hi));
        // Reject a genuine equal-cost mirror instead of using iteration order.
        if b.abs()<1e-7 && 1.-c.abs()>1e-7 {return None;}
        let (positive,negative)=self.circle.solutions(c);
        Some(if b>=0. {positive} else {negative})
    }
    pub(crate) fn height_span_cm(self) -> f64 {
        100. * self.circle.r * self.circle.high[1] * (self.hi - self.lo)
    }
}
#[derive(Clone, Copy)]
struct Model {
    right: V,
    shoulder: V,
    gravity: Circle,
}
fn neutral_shoulder(p: Pose, left: bool) -> Option<(V,V)> {
    let right = horizontal(p.right)?;
    let dir = mul(right, if left { -1. } else { 1. });
    let shoulder = add(
        add(p.head, mul(dir, SIDE)),
        add(mul(Y, -DROP), mul(cross(Y, right), -BEHIND)),
    );
    Some((dir, shoulder))
}
fn model(p: Pose, left: bool) -> Option<Model> {
    let (dir, shoulder) = neutral_shoulder(p,left)?;
    let gravity = endpoint::raw_circle(shoulder, p)?;
    Some(Model {
        right: dir,
        shoulder,
        gravity,
    })
}
#[derive(Clone, Copy)]
pub(crate) struct Preview {
    pub shoulder: V,
    pub hand: V,
    pub right: V,
    pub estimate: V,
    pub hypotheses: Option<Band>,
    pub accepted: usize,
    pub tilt: Option<f64>,
}
#[derive(Clone, Copy)]
struct Observation {
    when: Instant,
    g: V,
    center: f64,
    span: f64,
}
#[derive(Clone, Copy)]
struct Bounds {
    min: f64,
    max: f64,
}
// Uncertain model, not an error guarantee: include a 5 cm drawing band
// for the proxy, plus observed direction scatter; never shrink to a point.
const MODEL_METRES: f64 = 0.05;
const ACC_CONE: f64 = 0.065;
const MARGIN: f64 = MODEL_METRES / LOWER + ACC_CONE;
fn directions(samples: &VecDeque<Observation>, g: V) -> Option<Bounds> {
    // Do not infer a strap direction from one pose, a stationary batch,
    // a line or one plane of movement. This checks excitation, not fit.
    if samples.len() < 3
        || !samples.iter().enumerate().any(|(i, a)| {
            samples.iter().skip(i + 1).any(|b| {
                let v = cross(a.g, b.g);
                samples.iter().any(|c| dot(v, c.g).abs() > 0.10)
            })
        })
    {
        return None;
    }
    // Unknown mounting: search the FULL sphere (both signs). Six unit
    // cube face grids; normalization on each face is 1-Lipschitz. Any
    // point in a cell projects within sqrt(2)/N of its center. Inflate
    // both rejection and returned bounds; do not score or pick a side.
    let margin = MARGIN + 2_f64.sqrt() / f64::from(GRID);
    let mut lo = 2_f64;
    let mut hi = -2_f64;
    let coord = |i| (f64::from(2 * i + 1) / f64::from(GRID)) - 1.;
    for f in 0..3 {
        for sign in [-1., 1.] {
            for i in 0..GRID {
                for j in 0..GRID {
                    let v = unit(match f {
                        0 => [sign, coord(i), coord(j)],
                        1 => [coord(i), sign, coord(j)],
                        _ => [coord(i), coord(j), sign],
                    })?;
                    if samples
                        .iter()
                        .all(|s| (dot(v, s.g) - s.center).abs() <= s.span + margin)
                    {
                        let h = dot(v, g);
                        lo = lo.min(h - margin);
                        hi = hi.max(h + margin);
                    }
                }
            }
        }
    }
    if lo > hi {
        return None;
    }
    Some(Bounds {
        min: lo.max(-1.),
        max: hi.min(1.),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ingest {
    Good,
    Reset,
    Invalid,
}

#[derive(Clone, Copy)]
struct Mark {
    tick: u64,
    gyro: u64,
    a: u64,
    b: u64,
    host: Instant,
    last: u64,
}
#[derive(Clone, Copy)]
struct Window {
    at: Instant,
    g: V,
    magnitude: f64,
    w: V,
    hand: V,
    head: V,
    axis: V,
}
#[derive(Default)]
pub(crate) struct Estimator {
    observations: VecDeque<Observation>,
    mark: Option<Mark>,
    origin: Option<Mark>,
    epoch: Option<(u64, bool)>,
    recent: VecDeque<Window>,
    anchor: Option<Window>,
    evidence: Option<Bounds>,
    previous: Option<Window>,
    joint_change: Option<Instant>,
    first_g: Option<V>,
    latest: Option<Window>,
    cadence: Option<(u64, u64)>,
}
fn median(rows: &[Pair], get: impl Fn(&Pair) -> [i16; 3]) -> V {
    std::array::from_fn(|i| {
        let mut v: [i16; 10] = [0; 10];
        for (out, r) in v.iter_mut().zip(rows) {
            *out = get(r)[i];
        }
        let data = &mut v[..rows.len()];
        data.sort_unstable();
        (f64::from(data[rows.len() / 2]) + f64::from(data[(rows.len() - 1) / 2])) * 0.5
    })
}

fn seconds(a: Instant, b: Instant) -> Duration {
    if a >= b {
        a.duration_since(b)
    } else {
        b.duration_since(a)
    }
}
fn raw(v: [i16; 3]) -> V {
    v.map(f64::from)
}
fn nearby(a: Window, b: Window) -> bool {
    len(sub(a.hand, b.hand)) < 0.035
        && len(sub(a.head, b.head)) < 0.035
        && dot(a.axis, b.axis) > 0.995
}
impl Estimator {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn ingest(
        &mut self,
        now: Instant,
        p: Pose,
        left: bool,
        owner: (u64, u64),
        rows: &[Pair],
    ) -> Ingest {
        if !usable(now, p) || self.epoch.is_some_and(|k| k != (p.epoch, left)) {
            self.reset();
            return Ingest::Invalid;
        }
        let mut start = 0;
        while start < rows.len() {
            let first = rows[start];
            let n = usize::from(first.batch_count);
            let Some(batch) = rows.get(start..start + n).filter(|_| n == 9 || n == 10) else {
                self.reset();
                return Ingest::Reset;
            };
            // Unlike angle integration, gravity windows do not require a fixed
            // sample count. A full nine and a full ten are each one vote.
            // No synthetic tenth reading or integration across a boundary.
            for (i, b) in batch.iter().enumerate() {
                if (b.session, b.stream) != owner || b.session == 0 || b.stream == 0 {
                    self.reset();
                    return Ingest::Invalid;
                }
                if b.batch_count != first.batch_count
                    || usize::from(b.batch_index) != i
                    || first.sequence.checked_add(i as u64) != Some(b.sequence)
                    || b.sequence == 0
                    || (b.received, b.tick, b.gyro_tick, b.utc_ms, b.gyro_utc_ms)
                        != (
                            first.received,
                            first.tick,
                            first.gyro_tick,
                            first.utc_ms,
                            first.gyro_utc_ms,
                        )
                    || b.acc
                        .into_iter()
                        .chain(b.gyro)
                        .any(|x| x == i16::MIN || x == i16::MAX)
                {
                    self.reset();
                    return Ingest::Reset;
                }
            }
            if !self.valid_stamp(first, n, now) {
                self.reset();
                return Ingest::Reset;
            }
            self.epoch = Some((p.epoch, left));
            // Never bind a backlog of old readings to the newest VR hand.
            // UTC aligns sensor packets with one another, not SteamVR.
            if seconds(first.received, p.at) > Duration::from_millis(110) {
                self.recent.clear();
                self.previous = None;
                self.joint_change = None;
                self.latest = None;
                self.evidence = None;
            } else {
                self.observe(batch, first.received, p, left);
            }
            start += n;
        }
        Ingest::Good
    }
    fn valid_stamp(&mut self, p: Pair, n: usize, now: Instant) -> bool {
        if !fresh(now, p.received, MAX_AGE)
            || p.utc_ms.abs_diff(p.gyro_utc_ms) > 1
            || p.utc_ms == 0
            || p.gyro_utc_ms == 0
        {
            return false;
        }
        let current = Mark {
            tick: p.tick,
            gyro: p.gyro_tick,
            a: p.utc_ms,
            b: p.gyro_utc_ms,
            host: p.received,
            last: p.sequence + (n - 1) as u64,
        };
        if let Some(prev) = self.mark {
            if prev.last.checked_add(1) != Some(p.sequence)
                || current.a <= prev.a
                || current.b <= prev.b
                || current.tick <= prev.tick
                || current.gyro <= prev.gyro
                || current.host < prev.host
            {
                return false;
            }
            // Inter-batch UTC evidence, not an assumed gyro unit. Abrupt
            // delivery or clock changes reset the local segment only.
            let (low, high) = self
                .cadence
                .get_or_insert((current.a - prev.a, current.a - prev.a));
            for dt in [current.a - prev.a, current.b - prev.b] {
                *low = (*low).min(dt);
                *high = (*high).max(dt);
                if 2 * u128::from(*high) >= 3 * u128::from(*low) {
                    return false;
                }
            }
        }
        let base = *self.origin.get_or_insert(current);
        let elapsed = current.host.duration_since(base.host).as_millis();
        if [current.a - base.a, current.b - base.b]
            .iter()
            .any(|d| elapsed.abs_diff(u128::from(*d)) > MAX_AGE.as_millis())
        {
            return false;
        }
        self.mark = Some(current);
        true
    }
    fn observe(&mut self, b: &[Pair], at: Instant, p: Pose, left: bool) {
        self.evidence = None;
        self.latest = None;
        self.observations.retain(|v| fresh(at, v.when, OBS_AGE));
        if self.observations.is_empty() {
            self.anchor = None;
            self.joint_change = None;
            self.first_g = None
        }
        let a = median(b, |r| r.acc);
        let w = median(b, |r| r.gyro);
        let Some(g) = unit(a) else {
            self.recent.clear();
            return;
        };
        let u = Window {
            at,
            g,
            magnitude: len(a),
            w,
            hand: p.hand,
            head: p.head,
            axis: p.right,
        };
        let noise = b
            .iter()
            .map(|r| len(sub(raw(r.gyro), w)))
            .fold(0., f64::max);
        // A gyro fluctuation followed much later by hand translation is
        // not evidence of a shared movement. Require them to coincide at
        // packet resolution; never match persistent OR flags across poses.
        if let (Some(old), Some(prior)) = (self.anchor, self.previous)
            && fresh(at, prior.at, MAX_AGE)
            && len(sub(sub(u.hand, u.head), sub(prior.hand, prior.head))) > 0.005
            && len(sub(old.w, u.w)) > 2. * noise + 3_f64.sqrt()
        {
            self.joint_change = Some(at);
        }
        self.previous = Some(u);
        let quiet = b.iter().all(|r| {
            let x = raw(r.acc);
            let norm = len(x);
            (norm / u.magnitude - 1.).abs() < 0.12 && unit(x).is_some_and(|v| len(sub(v, g)) < 0.12)
        });
        if !quiet {
            self.recent.clear();
            return;
        }
        self.recent.push_back(u);
        while self.recent.len() > 4 {
            self.recent.pop_front();
        }
        let Some(old) = self.recent.front().copied() else {
            return;
        };
        if self.recent.len() < 4
            || at.duration_since(old.at) < Duration::from_millis(250)
            || at.duration_since(old.at) > Duration::from_millis(500)
            || self.recent.iter().any(|v| {
                !nearby(*v, u)
                    || len(sub(v.g, g)) > ACC_CONE
                    || (v.magnitude / u.magnitude - 1.).abs() > 0.08
                    || len(sub(v.w, w)) > 2. * noise + 3_f64.sqrt()
            })
        {
            return;
        }
        let Some(frame) = model(p, left) else {
            return;
        };
        let Some(mean) = unit(self.recent.iter().fold([0.; 3], |a, v| add(a, v.g))) else {
            return;
        };
        let u = Window { g: mean, ..u };
        if let Some(prev) = self.anchor {
            // A changed gravity direction by itself, or a hand-only
            // rotation at one location, is not observable evidence.
            let changed = len(sub(mean, prev.g)) > 2. * ACC_CONE;
            if changed
                && (!self
                    .joint_change
                    .is_some_and(|start| fresh(at, start, Duration::from_secs(1)))
                    || len(sub(sub(prev.hand, prev.head), sub(p.hand, p.head))) <= MODEL_METRES)
            {
                return;
            }
            if !changed && len(sub(sub(prev.hand, prev.head), sub(p.hand, p.head))) > MODEL_METRES {
                return;
            }
            if !changed {
                self.latest = Some(u);
                self.evidence = directions(&self.observations, mean);
                return;
            }
        }
        if self
            .observations
            .iter()
            .all(|v| len(sub(v.g, mean)) > 2. * ACC_CONE)
        {
            if self.observations.len() >= LIMIT {
                self.observations.pop_front();
            }
            self.observations.push_back(Observation {
                when: at,
                g: mean,
                center: frame.gravity.baseline,
                span: frame.gravity.span,
            });
        }
        self.first_g.get_or_insert(mean);
        self.joint_change = None;
        self.anchor = Some(u);
        self.latest = Some(u);
        self.evidence = directions(&self.observations, mean);
    }
    pub(crate) fn render(&mut self, now: Instant, p: Pose, left: bool) -> Option<Preview> {
        if !usable(now, p) || self.epoch.is_some_and(|e| e != (p.epoch, left)) {
            self.reset();
            return None;
        }
        let m = model(p, left)?;
        let current = self.latest.filter(|v| {
            fresh(now, v.at, MAX_AGE)
                && len(sub(v.hand, p.hand)) < 0.035
                && len(sub(v.head, p.head)) < 0.035
                && dot(v.axis, p.right) > 0.995
        });
        let hypotheses = current.and(self.evidence).and_then(|b| m.gravity.band(b));
        let tilt = current.zip(self.first_g).map(|(v, g)| angle(v.g, g));
        Some(Preview {
            shoulder: m.shoulder,
            hand: p.hand,
            right: horizontal(p.right)?,
            estimate: m.gravity.prior(m.right)?,
            hypotheses,
            accepted: self.observations.len(),
            tilt,
        })
    }
}
#[path = "elbow/temporal.rs"]
#[allow(dead_code, reason = "typed diagnostic/pose seam intentionally has no production publisher")]
pub(crate) mod temporal;

#[cfg(test)]
#[path = "elbow_tests.rs"]
pub(crate) mod tests;
