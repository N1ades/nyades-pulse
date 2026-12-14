//! Core boundary for the temporal elbow preview.
use super::*;

const BELT_WEIGHT: f64 = 0.20;
const BELT_LIMIT: f64 = 0.025;
const LOCAL_IDENT_RADIUS: f64 = 0.05;
const DISPLAY_RADIUS: f64 = 0.075;
const TAIL_BUDGET: Duration = Duration::from_millis(100);
const HISTORY_TTL: Duration = Duration::from_millis(180);

#[path = "temporal_wire.rs"]
mod wire;

pub(crate) const SUPPORT_SECTORS: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum ViewState {
    Unavailable,
    NeedsWaist,
    NoD3,
    Ambiguous,
    Constrained,
    Stale,
    Inferred,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Waist {
    pub(crate) at: Instant,
    pub(crate) epoch: u64,
    pub(crate) pos: V,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SceneStatus {
    Unavailable,
    Prior,
    Range,
    Identified,
    Stale,
}
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub(crate) state: ViewState,
    pub(crate) point: Option<V>,
    pub(crate) shoulder: Option<V>,
    pub(crate) choices: [V; SUPPORT_SECTORS],
    pub(crate) n: u8,
    pub(crate) spread_m: Option<f64>,
    pub(crate) oldest: Option<Instant>,
}
impl View {
    const fn new(state: ViewState) -> Self {
        Self {
            state,
            point: None,
            shoulder: None,
            choices: [[0.; 3]; SUPPORT_SECTORS],
            n: 0,
            spread_m: None,
            oldest: None,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Diagnostic {
    pub(crate) side: bool,
    pub(crate) epoch: u64,
    pub(crate) pose: Option<Pose>,
    pub(crate) waist: Option<Waist>,
    pub(crate) d3_at: Option<Instant>,
    pub(crate) views: [View; 3],
}
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub(crate) baseline: Option<Preview>,
    pub(crate) torso: Option<Preview>,
    pub(crate) hybrid: Option<Preview>,
    pub(crate) status: SceneStatus,
    pub(crate) diagnostic: Diagnostic,
}
impl Frame {
    pub(crate) fn optical(&self) -> Option<Preview> {
        self.torso.or(self.baseline)
    }
    pub(crate) fn advisory_width(&self) -> Option<f64> {
        self.diagnostic.views[2].spread_m
    }
    pub(crate) fn oldest(&self) -> Option<Instant> {
        self.diagnostic.views[2].oldest
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PublicationHold {
    NotValidated,
    Unavailable,
    Stale,
    Ambiguous,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Orientation {
    SwingOnly([f32; 3]),
    FullXyzw([f32; 4]),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reference {
    ElbowJoint,
    UpperArmTracker,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verdict {
    Unavailable(PublicationHold),
    Qualified {
        epoch: u64,
        side: Side,
        oldest_input: Instant,
        point_standing_m: [f32; 3],
        orientation: Orientation,
        confidence: f32,
        reference: Reference,
    },
}
pub(crate) trait PoseProducer {
    fn pose_at(&self, now: Instant) -> Verdict;
}
impl PoseProducer for Frame {
    fn pose_at(&self, now: Instant) -> Verdict {
        let hold = if self.status == SceneStatus::Stale
            || self.oldest().is_some_and(|at| !fresh(now, at, TAIL_BUDGET))
        {
            PublicationHold::Stale
        } else {
            match self.status {
                SceneStatus::Unavailable => PublicationHold::Unavailable,
                SceneStatus::Range => PublicationHold::Ambiguous,
                _ => PublicationHold::NotValidated,
            }
        };
        // A position hypothesis is not full orientation, does not have a
        // certified world-driver frame or source clock, and was not approved.
        // This branch is intentionally compile-time incapable of publishing.
        Verdict::Unavailable(hold)
    }
}
#[derive(Clone, Copy)]
struct Cue {
    limits: Bounds,
    at: Instant,
}
#[derive(Clone, Copy)]
struct Arc {
    circle: Circle,
    shoulder: V,
    lo: f64,
    hi: f64,
    belt: bool,
}
impl Arc {
    fn fit(model: Model, b: Bounds, belt: bool) -> Option<Self> {
        let c = model.gravity;
        if !b.min.is_finite()
            || !b.max.is_finite()
            || b.min > b.max
            || (c.span <= 1e-5 && !(b.min <= c.baseline && c.baseline <= b.max))
        {
            return None;
        }
        let (lo, hi) = if c.span <= 1e-5 {
            (-1., 1.)
        } else {
            (
                ((c.baseline - b.max) / c.span).max(-1.),
                ((c.baseline - b.min) / c.span).min(1.),
            )
        };
        (lo < hi && lo.is_finite() && hi.is_finite()).then_some(Self {
            circle: c,
            shoulder: model.shoulder,
            lo,
            hi,
            belt,
        })
    }
    fn sample(self, k: usize) -> V {
        let a = self.hi.clamp(-1., 1.).acos();
        let b = self.lo.clamp(-1., 1.).acos();
        let c = (a + (b - a) * ((k / 2) as f64 / 3.)).cos();
        let (m, n) = self.circle.solutions(c);
        if k % 2 == 0 { m } else { n }
    }
    fn excluded_height(self) -> f64 {
        (2. - (self.hi - self.lo)) * self.circle.r * self.circle.high[1]
    }
    fn full_radius_from(self, p: V) -> f64 {
        // Maximal distance to the whole, continuous mirrored support; don't
        // mistake our 8 rendering/temporal samples for the true envelope.
        let c = self.circle;
        let v = sub(p, c.center);
        let x = dot(v, c.high);
        let z = dot(v, c.side).abs();
        let n = x.hypot(z);
        let cc = if n > 1e-10 {
            (-x / n).clamp(self.lo, self.hi)
        } else {
            self.lo
        };
        (dot(v, v) + c.r * c.r - 2. * c.r * (x * cc - z * (1. - cc * cc).max(0.).sqrt()))
            .max(0.)
            .sqrt()
    }
    fn band(self) -> Band {
        Band {
            circle: self.circle,
            lo: self.lo,
            hi: self.hi,
        }
    }
}

#[derive(Clone, Copy)]
struct Mode {
    p: V,
    s: V,
    cost: f64,
}
#[derive(Default)]
struct Lattice {
    at: Option<Instant>,
    cell: [Option<Mode>; SUPPORT_SECTORS],
}
impl Lattice {
    fn sample(&mut self, arcs: &[Option<Arc>; 3], guess: V, now: Instant) -> Option<Mode> {
        let previous = self.at.filter(|at| fresh(now, *at, HISTORY_TTL));
        let dt = previous
            .map(|at| now.saturating_duration_since(at).as_secs_f64())
            .unwrap_or_default();
        let mut next = [None::<Mode>; SUPPORT_SECTORS];
        for (i, slot) in next.iter_mut().enumerate() {
            for a in arcs.iter().flatten().copied() {
                let p = a.sample(i);
                let carry = previous
                    .map(|_| {
                        self.cell
                            .iter()
                            .flatten()
                            .map(|m| {
                                // Previous hypotheses only rank candidates. No
                                // speed bound, soft torso or prior removes a
                                // mirror or enters the proof radius calculation.
                                let e = len(sub(m.p, p));
                                0.35 * m.cost.min(1.0) + 0.4 * e / (0.045 + dt.min(0.18) * 0.45)
                            })
                            .fold(1., f64::min)
                    })
                    .unwrap_or(0.);
                let cost = len(sub(p, guess)) / 0.25 + carry + if a.belt { 0. } else { 0.02 };
                if slot.is_none_or(|m| cost < m.cost) {
                    *slot = Some(Mode {
                        p,
                        s: a.shoulder,
                        cost,
                    });
                }
            }
        }
        let best = next
            .iter()
            .flatten()
            .copied()
            .min_by(|a, b| a.cost.total_cmp(&b.cost));
        // Repainting the same observation must not strengthen ranking.
        if self.at != Some(now) {
            self.at = Some(now);
            self.cell = next;
        }
        best
    }
}
#[derive(Default)]
pub(crate) struct Tracker {
    old: Estimator,
    tracks: Lattice,
    optical: Option<(u64, bool)>,
    owner: Option<(u64, u64)>,
    last_received: Option<Instant>,
    gap: bool,
    last_keyframe: Option<(Instant, u8)>,
    #[cfg(test)]
    witness: Option<Cue>,
}
fn soften(p: Pose, w: Waist, left: bool) -> Option<Model> {
    if p.epoch != w.epoch || !w.pos.iter().all(|v| v.is_finite()) || len(w.pos) < 1e-6 {
        return None;
    }
    // The verified independent belt has its own reach test. Never require
    // a reachable head-only arm before computing the soft anchor.
    let (prior_right, neutral) = neutral_shoulder(p, left)?;
    let dir = sub(p.head, w.pos);
    if dir[1] <= 0.25 || !(0.25..=1.3).contains(&len(dir)) {
        return None;
    }
    let up = unit(dir)?;
    let flat = horizontal(p.right)?;
    let right = unit(sub(flat, mul(up, dot(flat, up))))?;
    let forward = unit(cross(up, right))?;
    let side = if left { -1. } else { 1. };
    let anchor = add(
        p.head,
        add(
            mul(right, SIDE * side),
            add(mul(up, -DROP), mul(forward, -BEHIND)),
        ),
    );
    let mut shift = mul(sub(anchor, neutral), BELT_WEIGHT);
    let extent = len(shift);
    if extent > BELT_LIMIT {
        shift = mul(shift, BELT_LIMIT / extent);
    }
    let shoulder = add(neutral, shift);
    Some(Model {
        shoulder,
        right: prior_right, // retain the same heading prior and both sides
        gravity: endpoint::raw_circle(shoulder, p)?,
    })
}
fn plain(p: Pose, m: Model) -> Option<Preview> {
    Some(Preview {
        shoulder: m.shoulder,
        hand: p.hand,
        right: horizontal(p.right)?,
        estimate: m.gravity.prior(m.right)?,
        hypotheses: None,
        accepted: 0,
        tilt: None,
    })
}
fn view(v: Option<Preview>, when: Instant, none: ViewState) -> View {
    v.map(|p| View {
        state: ViewState::Inferred,
        point: Some(p.estimate),
        shoulder: Some(p.shoulder),
        oldest: Some(when),
        ..View::new(ViewState::Inferred)
    })
    .unwrap_or(View::new(none))
}
fn missing(p: Pose, left: bool, reason: ViewState) -> Frame {
    Frame {
        baseline: None,
        torso: None,
        hybrid: None,
        status: SceneStatus::Unavailable,
        diagnostic: Diagnostic {
            epoch: p.epoch,
            side: left,
            pose: None,
            waist: None,
            d3_at: None,
            views: [View::new(reason); 3],
        },
    }
}
impl Tracker {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn mark_gap(&mut self) {
        self.old.reset();
        self.tracks = Lattice::default();
        self.last_received = None;
        self.last_keyframe = None;
        self.gap = true;
        #[cfg(test)]
        {
            self.witness = None;
        }
    }
    pub(crate) fn ingest(
        &mut self,
        now: Instant,
        p: Pose,
        left: bool,
        owner: (u64, u64),
        rows: &[Pair],
    ) -> Ingest {
        if self.optical.is_some_and(|k| k != (p.epoch, left))
            || self.owner.is_some_and(|o| o != owner)
        {
            self.reset();
            return Ingest::Invalid;
        }
        let result = self.old.ingest(now, p, left, owner, rows);
        if result != Ingest::Good {
            self.mark_gap();
            return result;
        }
        if let Some(last) = rows.last() {
            self.last_received = Some(last.received);
            self.owner = Some(owner);
            self.gap = false;
        }
        result
    }
    fn usable_cue(&self, now: Instant, p: Pose) -> Option<Cue> {
        #[cfg(test)]
        if let Some(x) = self.witness {
            return fresh(now, x.at, MAX_AGE).then_some(x);
        }
        let r = self.old.latest.filter(|v| {
            fresh(now, v.at, MAX_AGE)
                && len(sub(v.hand, p.hand)) < 0.035
                && len(sub(v.head, p.head)) < 0.035
                && dot(v.axis, p.right) > 0.995
        })?;
        if self.old.observations.len() < 3 {
            return None;
        }
        Some(Cue {
            limits: self.old.evidence?,
            at: r.at,
        })
    }
    fn new_origin(&mut self, p: Pose, left: bool) {
        if self.optical.is_some_and(|key| key != (p.epoch, left)) {
            self.reset();
        }
        self.optical = Some((p.epoch, left));
    }
    pub(crate) fn advance(
        &mut self,
        now: Instant,
        p: Pose,
        left: bool,
        waist: Option<Waist>,
    ) -> Frame {
        if !usable(now, p) {
            self.reset();
            return missing(p, left, ViewState::Stale);
        }
        self.new_origin(p, left);
        let baseline_model = model(p, left);
        let baseline = baseline_model.and_then(|m| plain(p, m));
        let pelvis = waist.filter(|w| {
            w.epoch == p.epoch
                && fresh(now, w.at, POSE_AGE)
                && w.pos.iter().all(|x| x.is_finite())
                && len(w.pos) > 1e-6
        });
        let torso_model = pelvis.and_then(|w| soften(p, w, left));
        let torso = torso_model.and_then(|m| plain(p, m));
        let d3_at = self.last_received.filter(|t| fresh(now, *t, MAX_AGE));
        let stale = self.gap || self.last_received.is_some_and(|t| !fresh(now, t, MAX_AGE));
        let mut f = Frame {
            baseline,
            torso,
            hybrid: torso.or(baseline),
            status: if stale {
                SceneStatus::Stale
            } else {
                SceneStatus::Prior
            },
            diagnostic: Diagnostic {
                epoch: p.epoch,
                side: left,
                pose: Some(p),
                waist: pelvis,
                d3_at,
                views: [
                    view(baseline, p.at, ViewState::Unavailable),
                    view(
                        torso,
                        pelvis.map(|w| w.at.min(p.at)).unwrap_or(p.at),
                        if pelvis.is_some() {
                            ViewState::Unavailable
                        } else {
                            ViewState::NeedsWaist
                        },
                    ),
                    View::new(if stale {
                        ViewState::Stale
                    } else {
                        ViewState::NoD3
                    }),
                ],
            },
        };
        let Some(opt) = f.optical() else {
            f.status = SceneStatus::Unavailable;
            self.tracks = Lattice::default();
            self.last_keyframe = None;
            return f;
        };
        let Some(cue) = self.usable_cue(now, p).filter(|_| !stale) else {
            self.tracks = Lattice::default();
            self.last_keyframe = None;
            return f;
        };
        let middle = baseline_model.zip(torso_model).and_then(|(a, b)| {
            let s = mul(add(a.shoulder, b.shoulder), 0.5);
            Some(Model {
                right: a.right,
                shoulder: s,
                gravity: endpoint::raw_circle(s, p)?,
            })
        });
        let models = [baseline_model, middle, torso_model];
        let arcs = std::array::from_fn::<_, 3, _>(|i| {
            models[i].and_then(|m| Arc::fit(m, cue.limits, i > 0))
        });
        let conflict = models
            .iter()
            .zip(arcs.iter())
            .any(|(m, a)| m.is_some() && a.is_none());
        let Some(best_arc) = arcs.iter().rev().flatten().next().copied() else {
            self.tracks = Lattice::default();
            self.last_keyframe = None;
            return f;
        };
        if conflict
            || arcs
                .iter()
                .flatten()
                .all(|a| a.excluded_height() < MODEL_METRES)
        {
            self.tracks = Lattice::default();
            self.last_keyframe = None;
            return f;
        }
        let Some(best) = self.tracks.sample(&arcs, opt.estimate, p.at) else {
            return f;
        };
        let radius = arcs
            .iter()
            .flatten()
            .map(|a| a.full_radius_from(best.p))
            .fold(0., f64::max);
        if !radius.is_finite() {
            self.tracks = Lattice::default();
            self.last_keyframe = None;
            return f;
        }
        let keyframes = match self.last_keyframe {
            Some((last, n)) if cue.at == last => n,
            Some((last, n)) if fresh(cue.at, last, HISTORY_TTL) => n.saturating_add(1),
            _ => 1,
        };
        self.last_keyframe = Some((cue.at, keyframes));
        let local = radius <= DISPLAY_RADIUS;
        // Exact conservative support in the simplified model, not an
        // empirical confidence and never a published orientation. When the
        // waist model is also in play its continuous uncertainty means
        // that these three explicit shapes cannot certify a point.
        let identified = pelvis.is_none() && radius <= LOCAL_IDENT_RADIUS && keyframes >= 3;
        let oldest = pelvis.map(|w| w.at.min(p.at)).unwrap_or(p.at).min(cue.at);
        f.status = if identified {
            SceneStatus::Identified
        } else {
            SceneStatus::Range
        };
        f.diagnostic.views[2] = View {
            state: if local {
                ViewState::Constrained
            } else {
                ViewState::Ambiguous
            },
            point: local.then_some(best.p),
            shoulder: Some(if local { best.s } else { best_arc.shoulder }),
            choices: std::array::from_fn(|i| best_arc.sample(i)),
            n: SUPPORT_SECTORS as u8,
            spread_m: Some(2. * radius),
            oldest: Some(oldest),
        };
        f.hybrid = Some(Preview {
            estimate: if local { best.p } else { opt.estimate },
            shoulder: if local { best.s } else { opt.shoulder },
            // If several torso hypotheses were used, the exact 8-point
            // diagnostic projection shows one explicit representative
            // shape. Bounds/radius always includes the others.
            hypotheses: Some(best_arc.band()),
            accepted: self.old.observations.len(),
            tilt: self
                .old
                .latest
                .zip(self.old.first_g)
                .map(|(r, g)| angle(r.g, g)),
            ..opt
        });
        f
    }
    #[cfg(test)]
    fn inject(&mut self, b: Bounds, t: Instant) {
        self.witness = Some(Cue { limits: b, at: t });
        self.last_received = Some(t);
        self.gap = false;
    }
}
#[cfg(test)]
#[path = "temporal_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "coverage_audit.rs"]
mod coverage_audit;
