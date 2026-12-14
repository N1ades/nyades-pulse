//! Read-only coordinate witness. This verifies a common tracking basis, not an
//! estimator, an anatomical mounting, or OpenVR's physical acquisition time.
#![allow(dead_code)] // Not yet called by an enrolled estimator.

pub(super) type Matrix = [[f32; 4]; 3];
type V = [f64; 3];
type Q = [f64; 4]; // x, y, z, w
type Pose6 = (V, Q);

const MAX_COORD: f64 = 64.;
const BASIS_ERROR: f64 = 0.0004;
const MAX_BRACKET_NS: u64 = 5_000_000;
pub(super) const MAX_AGE_NS: u64 = 80_000_000;
// Two zero-prediction snapshots are sequential, not simultaneous.
// Small disagreement is motion/error; larger disagreement cannot attest space.
const MAX_RESIDUAL_METRES: f64 = 0.04;
const MIN_ROTATION_DOT: f64 = 0.9975640502598242; // cos(8 degrees / 2)

fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn bounded(p: V) -> bool {
    p.into_iter().all(|n| n.is_finite() && n.abs() <= MAX_COORD)
}
fn normalized(q: Q) -> Option<Q> {
    let squared = dot(q, q);
    if !squared.is_finite() || (squared - 1.).abs() > 0.002 {
        return None;
    }
    Some(q.map(|v| v / squared.sqrt()))
}
fn mul(a: Q, b: Q) -> Q {
    let [x, y, z, w] = a;
    let [u, v, t, s] = b;
    [
        w * u + x * s + y * t - z * v,
        w * v - x * t + y * s + z * u,
        w * t + x * v - y * u + z * s,
        w * s - x * u - y * v - z * t,
    ]
}

#[cfg(feature="private-optical-acceptance")]
pub(super) fn standing_pose(matrix: Matrix) -> Option<crate::optical_acceptance::Pose6> {
    let r=Rigid::new(matrix)?;
    Some(crate::optical_acceptance::Pose6{position_m:r.translation,rotation_xyzw:r.rotation})
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Basis {
    universe: u64,
    raw_to_standing: Matrix,
}

impl Basis {
    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    pub(super) fn universe(self) -> u64 { self.universe }
    #[cfg(any(feature="private-optical-acceptance",feature="steamvr-forearm"))]
    pub(super) fn identity_bits(self) -> [u32;12] {
        std::array::from_fn(|i|self.raw_to_standing[i/4][i%4].to_bits())
    }

    pub(super) fn new(universe: u64, raw_to_standing: Matrix) -> Option<Self> {
        (universe != 0).then_some(())?;
        Rigid::new(raw_to_standing)?;
        Some(Self {
            universe,
            raw_to_standing,
        })
    }
}

#[derive(Clone, Copy)]
struct Rigid {
    rows: [V; 3],
    translation: V,
    rotation: Q,
}

impl Rigid {
    fn new(matrix: Matrix) -> Option<Self> {
        let t = matrix.map(|[_, _, _, p]| f64::from(p));
        let m = matrix.map(|[x, y, z, _]| [f64::from(x), f64::from(y), f64::from(z)]);
        if !bounded(t) || !m.iter().flatten().all(|n| n.is_finite()) {
            return None;
        }
        let [a, b, c] = m;
        if [a, b, c]
            .into_iter()
            .any(|row| (dot(row, row) - 1.).abs() > BASIS_ERROR)
            || [dot(a, b), dot(a, c), dot(b, c)]
                .into_iter()
                .any(|d| d.abs() > BASIS_ERROR)
            || (dot(cross(a, b), c) - 1.).abs() > BASIS_ERROR
        {
            return None;
        }
        let [xx, xy, xz] = a;
        let [yx, yy, yz] = b;
        let [zx, zy, zz] = c;
        let trace = xx + yy + zz;
        let q = if trace > 0. {
            let s = 2. * (1. + trace).sqrt();
            [(zy - yz) / s, (xz - zx) / s, (yx - xy) / s, s / 4.]
        } else if xx >= yy && xx >= zz {
            let s = 2. * (1. + xx - yy - zz).sqrt();
            [s / 4., (xy + yx) / s, (xz + zx) / s, (zy - yz) / s]
        } else if yy >= zz {
            let s = 2. * (1. + yy - xx - zz).sqrt();
            [(xy + yx) / s, s / 4., (yz + zy) / s, (xz - zx) / s]
        } else {
            let s = 2. * (1. + zz - xx - yy).sqrt();
            [(xz + zx) / s, (yz + zy) / s, s / 4., (yx - xy) / s]
        };
        Some(Self {
            rows: m,
            translation: t,
            rotation: normalized(q)?,
        })
    }
    fn transform(self, p: V) -> V {
        add(self.rows.map(|r| dot(r, p)), self.translation)
    }
    fn inverse(self, p: V) -> V {
        let v = sub(p, self.translation);
        std::array::from_fn(|i| dot(self.rows.map(|r| r[i]), v))
    }
    fn agrees(self, standing: Matrix, raw: Matrix) -> bool {
        let Some(s) = Self::new(standing) else {
            return false;
        };
        let Some(r) = Self::new(raw) else {
            return false;
        };
        let residual = sub(self.transform(r.translation), s.translation);
        let q = mul(self.rotation, r.rotation);
        dot(residual, residual) <= MAX_RESIDUAL_METRES.powi(2)
            && dot(q, s.rotation).abs() >= MIN_ROTATION_DOT
    }
}

#[derive(Clone, Copy)]
pub(super) struct Observation {
    pub(super) before: Basis,
    pub(super) after: Basis,
    pub(super) began_qpc_ns: u64,
    pub(super) ended_qpc_ns: u64,
    /// Headset and the selected controller from the standing read.
    pub(super) standing: [Matrix; 2],
    /// The same two indices from the raw read; positive poses only.
    pub(super) raw: [Matrix; 2],
}

impl Observation {
    pub(super) fn witness(
        self,
        left: bool,
        optical_epoch: u64,
        origin_epoch: u64,
    ) -> Option<RawSpace> {
        let span = self.ended_qpc_ns.checked_sub(self.began_qpc_ns)?;
        if self.before != self.after
            || self.began_qpc_ns == 0
            || !(1..=MAX_BRACKET_NS).contains(&span)
            || optical_epoch == 0
            || origin_epoch == 0
        {
            return None;
        }
        let to_standing = Rigid::new(self.before.raw_to_standing)?;
        if !self
            .standing
            .into_iter()
            .zip(self.raw)
            .all(|(s, r)| to_standing.agrees(s, r))
        {
            return None;
        }
        Some(RawSpace {
            binding: Binding {
                left,
                optical_epoch,
                origin_epoch,
                universe: self.before.universe,
            },
            read_window_qpc_ns: (self.began_qpc_ns, self.ended_qpc_ns),
            #[cfg(feature="steamvr-forearm")]
            basis_bits:self.before.identity_bits(),
            to_standing,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Binding {
    pub(crate) left: bool,
    pub(crate) optical_epoch: u64,
    pub(crate) origin_epoch: u64,
    pub(crate) universe: u64,
}

/// Relation witnessed for only the selected HMD/controller within the same
/// optical runtime. Not proof of mixed-driver alignment, another driver's
/// world, calibrated upper-arm motion, or authorization to publish a pose.
#[derive(Clone, Copy)]
pub(crate) struct RawSpace {
    binding: Binding,
    read_window_qpc_ns: (u64, u64),
    #[cfg(feature="steamvr-forearm")]
    basis_bits:[u32;12],
    to_standing: Rigid,
}
impl RawSpace {
    #[cfg(feature="steamvr-forearm")]
    pub(crate) fn basis_bits(self)->[u32;12]{self.basis_bits}
    pub(crate) fn binding(self) -> Binding {
        self.binding
    }
    pub(crate) fn read_window_qpc_ns(self) -> (u64, u64) {
        self.read_window_qpc_ns
    }
    pub(crate) fn point_to_raw(self, binding: Binding, now_qpc_ns: u64, standing: V) -> Option<V> {
        if binding != self.binding
            || !bounded(standing)
            || now_qpc_ns.checked_sub(self.read_window_qpc_ns.1)? >= MAX_AGE_NS
        {
            return None;
        }
        let p = self.to_standing.inverse(standing);
        bounded(p).then_some(p)
    }
    pub(crate) fn to_raw(
        self,
        binding: Binding,
        now_qpc_ns: u64,
        standing: V,
        rotation_xyzw: Q,
    ) -> Option<Pose6> {
        let p = self.point_to_raw(binding, now_qpc_ns, standing)?;
        let [x, y, z, w] = self.to_standing.rotation;
        let q = mul([-x, -y, -z, w], normalized(rotation_xyzw)?);
        Some((p, normalized(q)?))
    }
}

#[cfg(test)]
#[path = "vr_space_tests.rs"]
mod tests;
