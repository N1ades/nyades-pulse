//! Clean background SteamVR forearm / elbow virtual tracker engine.
//!
//! Runs continuously inside `Runtime` (stays active when VRChat has focus or
//! Pulse is minimized to the tray). Computes a smooth virtual tracker between
//! the wrist and elbow from SteamVR HMD + controller (+ optional Waist tracker
//! + optional Watch D3 IMU), converts Standing -> Raw coordinates, and writes
//! poses into shared memory read by `driver_nyades_pulse_forearm.dll`.

use crate::config::TrackerSettings;
use crate::runtime::TrackerSnapshot;
use crate::watch::arm_api::Pair;
use std::ffi::c_void;
use std::fs;
use std::mem::{size_of, transmute};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type V3 = [f64; 3];
type M3 = [V3; 3]; // columns [x, y, z]
type Q4 = [f64; 4]; // [x, y, z, w]

const SHM_NAME: &str = "Local\\NyadesPulseForearmPoseV1";
const SHM_MAGIC: u32 = 0x4E50_4631; // "NPF1"
const SHM_VERSION: u32 = 1;
const DRIVER_HEARTBEAT_TIMEOUT_MS: u64 = 2000;

#[repr(C)]
struct TrackerSlot {
    seq: AtomicU32,
    active: u32,
    updated_ms: u64,
    pos: [f64; 3],
    rot: [f64; 4], // x, y, z, w
    vel: [f64; 3],
}

#[repr(C)]
struct SharedState {
    magic: u32,
    version: u32,
    driver_heartbeat_ms: AtomicU64,
    driver_active_mask: AtomicU32,
    reserved: u32,
    slot: [TrackerSlot; 2],
}

const _: () = assert!(size_of::<TrackerSlot>() == 96);
const _: () = assert!(size_of::<SharedState>() == 216);

// ---------------------------------------------------------------------------
// Vector / Quaternion / Rigid transform math
// ---------------------------------------------------------------------------

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn lerp3(a: V3, b: V3, t: f64) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: V3) -> Option<V3> {
    let n = len(a);
    (n.is_finite() && n > 1e-7).then(|| mul(a, 1.0 / n))
}

fn horiz(a: V3) -> Option<V3> {
    unit([a[0], 0.0, a[2]])
}

fn qnorm(q: Q4) -> Q4 {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n.is_finite() && n > 1e-8 {
        [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn qmul(a: Q4, b: Q4) -> Q4 {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    qnorm([
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ])
}

fn qconj(q: Q4) -> Q4 {
    [-q[0], -q[1], -q[2], q[3]]
}

fn qslerp(a: Q4, b_in: Q4, t: f64) -> Q4 {
    let mut b = b_in;
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        d = -d;
        b = [-b[0], -b[1], -b[2], -b[3]];
    }
    let t = t.clamp(0.0, 1.0);
    if d > 0.9995 {
        return qnorm([
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ]);
    }
    let theta = d.clamp(-1.0, 1.0).acos();
    let s = theta.sin();
    let w0 = ((1.0 - t) * theta).sin() / s;
    let w1 = (t * theta).sin() / s;
    qnorm([
        a[0] * w0 + b[0] * w1,
        a[1] * w0 + b[1] * w1,
        a[2] * w0 + b[2] * w1,
        a[3] * w0 + b[3] * w1,
    ])
}

fn basis_to_quat(cols: M3) -> Q4 {
    // cols[0] = X column, cols[1] = Y column, cols[2] = Z column
    let [cx, cy, cz] = cols;
    let (m00, m01, m02) = (cx[0], cy[0], cz[0]);
    let (m10, m11, m12) = (cx[1], cy[1], cz[1]);
    let (m20, m21, m22) = (cx[2], cy[2], cz[2]);
    let tr = m00 + m11 + m22;
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    qnorm(q)
}

#[derive(Clone, Copy)]
pub(crate) struct Rigid {
    cols: M3,
    pos: V3,
    rot: Q4,
}

impl Default for Rigid {
    fn default() -> Self {
        Self {
            cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            pos: [0.0, 0.0, 0.0],
            rot: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl Rigid {
    fn from_matrix(m: [[f32; 4]; 3]) -> Option<Self> {
        if m.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        let col = |j: usize| [f64::from(m[0][j]), f64::from(m[1][j]), f64::from(m[2][j])];
        let x = unit(col(0))?;
        let y = unit(col(1))?;
        let z = unit(col(2))?;
        let cols = [x, y, z];
        let pos = col(3);
        let rot = basis_to_quat(cols);
        Some(Self { cols, pos, rot })
    }

    /// Maps a point from this transform's output space back into its input space.
    /// If `self` is `T_standing_from_raw`, this computes `p_raw = R^T * (p_standing - t)`.
    fn inverse_point(self, p: V3) -> V3 {
        let d = sub(p, self.pos);
        [dot(self.cols[0], d), dot(self.cols[1], d), dot(self.cols[2], d)]
    }

    fn inverse_vec(self, v: V3) -> V3 {
        [dot(self.cols[0], v), dot(self.cols[1], v), dot(self.cols[2], v)]
    }

    fn inverse_rot(self, q: Q4) -> Q4 {
        qmul(qconj(self.rot), q)
    }
}

// ---------------------------------------------------------------------------
// Watch D3 IMU elevation filter (auto-aligns online or on 1-click Zero)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct WatchImuFilter {
    gravity: Option<V3>,
    acc_norm_ema: f64,
    last_sample: Option<Instant>,
    // Online 3x3 Ridge normal equations A * axis = b fitting dot(axis, g) = h
    ata: [[f64; 3]; 3],
    atb: V3,
    weight_sum: f64,
    sum_h: f64,
    sum_h2: f64,
    samples: u32,
    axis: Option<V3>,
    axis_locked: bool,
    smooth_elev: Option<f64>,
    last_eval: Option<Instant>,
}

impl WatchImuFilter {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn reset_alignment(&mut self) {
        self.ata = [[0.0; 3]; 3];
        self.atb = [0.0; 3];
        self.weight_sum = 0.0;
        self.sum_h = 0.0;
        self.sum_h2 = 0.0;
        self.samples = 0;
        self.axis = None;
        self.axis_locked = false;
        self.smooth_elev = None;
        self.last_eval = None;
    }

    fn ingest(&mut self, pairs: &[Pair], smoothing_pct: u8, now: Instant) {
        let s = f64::from(smoothing_pct.min(100)) / 100.0;
        let g_alpha = 0.06 + 0.28 * (1.0 - s) * (1.0 - s);
        for p in pairs {
            let acc = [f64::from(p.acc[0]), f64::from(p.acc[1]), f64::from(p.acc[2])];
            let mag = len(acc);
            if !mag.is_finite() || mag < 100.0 {
                continue;
            }
            if self.acc_norm_ema <= 1.0 {
                self.acc_norm_ema = mag;
            }
            let ratio = mag / self.acc_norm_ema;
            // Only trust gravity direction when acceleration is near 1g.
            if (0.80..=1.22).contains(&ratio) {
                self.acc_norm_ema = self.acc_norm_ema * 0.995 + mag * 0.005;
                if let Some(g_new) = unit(acc) {
                    self.gravity = Some(match self.gravity {
                        Some(prev) => unit(lerp3(prev, g_new, g_alpha)).unwrap_or(g_new),
                        None => g_new,
                    });
                }
            }
            self.last_sample = Some(now);
        }
    }

    fn is_fresh(&self, now: Instant) -> bool {
        self.last_sample
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(900))
            && self.gravity.is_some()
    }

    /// Feeds watch-free forearm elevation `h_geom = (wrist.y - elbow_geom.y) / L2`
    /// with geometric confidence `weight` to align the watch strap axis along the forearm.
    /// Rejects axes with high fit residual so wrist pronation/roll never hijacks the elbow.
    fn learn(&mut self, h_geom: f64, weight: f64, now: Instant) {
        let Some(g) = self.gravity.filter(|_| self.is_fresh(now)) else {
            return;
        };
        if !h_geom.is_finite() || !weight.is_finite() || weight <= 0.0 {
            return;
        }
        // Once verified & locked, only gently refine during extended-arm poses where
        // shoulder->wrist geometry pins forearm elevation independently of wrist bend.
        if self.axis_locked && weight < 1.5 {
            return;
        }
        let h = h_geom.clamp(-0.98, 0.98);
        let decay = if self.samples < 400 { 0.997 } else { 0.9996 };
        for r in 0..3 {
            self.atb[r] = self.atb[r] * decay + weight * g[r] * h;
            for c in 0..3 {
                self.ata[r][c] = self.ata[r][c] * decay + weight * g[r] * g[c];
            }
        }
        self.weight_sum = self.weight_sum * decay + weight;
        self.sum_h = self.sum_h * decay + weight * h;
        self.sum_h2 = self.sum_h2 * decay + weight * h * h;
        self.samples = self.samples.saturating_add(1);
        if self.samples >= 32 && self.samples % 4 == 0 && self.weight_sum > 6.0 {
            let mean_h = self.sum_h / self.weight_sum;
            let var_h = (self.sum_h2 / self.weight_sum - mean_h * mean_h).max(0.0);
            if var_h >= 0.015
                && let Some(sol) = solve_3x3_ridge(self.ata, self.atb, 0.25)
                && len(sol) >= 0.45
                && let Some(ax) = unit(sol)
            {
                let rms = fit_rms(self.ata, self.atb, self.sum_h2, self.weight_sum, ax);
                if rms < 0.24 {
                    self.axis = Some(ax);
                    if var_h >= 0.025 && self.samples >= 80 && rms < 0.20 {
                        self.axis_locked = true;
                    }
                }
            }
        }
    }

    /// Returns smoothly interpolated watch-estimated forearm elevation `(W.y - E.y) / L2`,
    /// eliminating 10 Hz RFCOMM batch stair-stepping.
    fn forearm_elevation(&mut self, smoothing_pct: u8, now: Instant) -> Option<f64> {
        if !self.is_fresh(now) {
            self.smooth_elev = None;
            self.last_eval = None;
            return None;
        }
        let g = self.gravity?;
        let ax = self.axis?;
        let raw_h = dot(ax, g).clamp(-0.98, 0.98);
        let dt = self
            .last_eval
            .map_or(0.006, |prev| now.saturating_duration_since(prev).as_secs_f64())
            .clamp(0.001, 0.1);
        self.last_eval = Some(now);
        let s = f64::from(smoothing_pct.min(100)) / 100.0;
        let tau = 0.020 + 0.060 * s + 0.120 * s * s;
        let alpha = 1.0 - (-dt / tau).exp();
        let next = match self.smooth_elev {
            Some(prev) => prev + (raw_h - prev) * alpha,
            None => raw_h,
        };
        self.smooth_elev = Some(next);
        Some(next)
    }

    fn aligned(&self, now: Instant) -> bool {
        self.is_fresh(now) && self.axis.is_some()
    }
}

fn fit_rms(ata: [[f64; 3]; 3], atb: V3, sum_h2: f64, weight_sum: f64, ax: V3) -> f64 {
    if weight_sum <= 1e-6 {
        return 1.0;
    }
    let a_ax = [
        ata[0][0] * ax[0] + ata[0][1] * ax[1] + ata[0][2] * ax[2],
        ata[1][0] * ax[0] + ata[1][1] * ax[1] + ata[1][2] * ax[2],
        ata[2][0] * ax[0] + ata[2][1] * ax[1] + ata[2][2] * ax[2],
    ];
    let mse = (dot(ax, a_ax) - 2.0 * dot(atb, ax) + sum_h2) / weight_sum;
    mse.max(0.0).sqrt()
}

fn solve_3x3_ridge(mut a: [[f64; 3]; 3], mut b: V3, ridge: f64) -> Option<V3> {
    for (i, row) in a.iter_mut().enumerate() {
        row[i] += ridge;
    }
    // Gaussian elimination with partial pivoting for 3x3 system.
    for col in 0..3 {
        let mut pivot = col;
        let mut best = a[col][col].abs();
        for row in (col + 1)..3 {
            let v = a[row][col].abs();
            if v > best {
                best = v;
                pivot = row;
            }
        }
        if !best.is_finite() || best < 1e-6 {
            return None;
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let diag = a[col][col];
        for row in (col + 1)..3 {
            let factor = a[row][col] / diag;
            b[row] -= factor * b[col];
            for k in col..3 {
                a[row][k] -= factor * a[col][k];
            }
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let mut sum = b[i];
        for j in (i + 1)..3 {
            sum -= a[i][j] * x[j];
        }
        x[i] = sum / a[i][i];
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}

// ---------------------------------------------------------------------------
// 2-Bone Forearm / Elbow Solver (Standing space)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ControllerKind {
    #[default]
    Generic,
    Knuckles,
}

fn ctrl_local_point(ctrl: Rigid, local: V3) -> V3 {
    add(
        ctrl.pos,
        add(
            mul(ctrl.cols[0], local[0]),
            add(mul(ctrl.cols[1], local[1]), mul(ctrl.cols[2], local[2])),
        ),
    )
}

fn ctrl_local_dir(ctrl: Rigid, local: V3) -> V3 {
    unit(add(
        mul(ctrl.cols[0], local[0]),
        add(mul(ctrl.cols[1], local[1]), mul(ctrl.cols[2], local[2])),
    ))
    .unwrap_or(ctrl.cols[2])
}

/// Computes the anatomical wrist joint position and forearm-back direction
/// (pointing from wrist toward elbow) from the raw OpenVR controller pose.
///
/// For Valve Index Controllers (`knuckles`), OpenVR's `GetDeviceToAbsoluteTrackingPose`
/// reports the `gdc2015` tip origin ~13 cm ahead of the palm with `+Z` pitched +40 deg
/// downward relative to the hand/forearm (`openxr_handmodel`: origin `[+-0.015, -0.015, 0.13]`,
/// `rotate_xyz: [-40, +-5, 0]`).
pub(crate) fn wrist_and_forearm(left: bool, ctrl: Rigid, kind: ControllerKind, scale: f64) -> (V3, V3) {
    let side_sign = if left { -1.0 } else { 1.0 };
    match kind {
        ControllerKind::Knuckles => {
            let forearm_local = unit([side_sign * 0.067, 0.6428, 0.7630]).unwrap_or([0.0, 0.643, 0.766]);
            let palm_local = [side_sign * 0.015, -0.015, 0.130];
            let wrist_local = add(palm_local, mul(forearm_local, 0.075 * scale));
            (ctrl_local_point(ctrl, wrist_local), ctrl_local_dir(ctrl, forearm_local))
        }
        ControllerKind::Generic => {
            let forearm_local = unit([0.0, 0.342, 0.940]).unwrap_or([0.0, 0.0, 1.0]);
            let wrist_local = [0.0, 0.015 * scale, 0.095 * scale];
            (ctrl_local_point(ctrl, wrist_local), ctrl_local_dir(ctrl, forearm_local))
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SolvedPose {
    pub pos: V3,
    pub rot: Q4,
    pub vel: V3,
    pub elbow: V3,
    pub wrist: V3,
    pub h_geom: f64,
    pub geom_weight: f64,
}

#[derive(Default)]
pub(crate) struct ArmSolver {
    torso_fwd: Option<V3>,
    prev_elbow_dir: Option<V3>,
    prev_up: Option<V3>,
    prev_pos: Option<V3>,
    smooth_vel: V3,
    smooth_rot: Option<Q4>,
    last_time: Option<Instant>,
}

impl ArmSolver {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn solve(
        &mut self,
        left: bool,
        head: Rigid,
        ctrl: Rigid,
        ctrl_kind: ControllerKind,
        other_wrist: Option<V3>,
        waist: Option<Rigid>,
        watch_elev: Option<f64>,
        cfg: TrackerSettings,
        now: Instant,
    ) -> SolvedPose {
        const Y: V3 = [0.0, 1.0, 0.0];
        let dt = self
            .last_time
            .map_or(0.011, |prev| now.saturating_duration_since(prev).as_secs_f64())
            .clamp(0.002, 0.1);
        self.last_time = Some(now);

        let scale = f64::from(cfg.arm_scale_pct.clamp(80, 120)) / 100.0;
        let shoulder_side = 0.175 * scale;
        let shoulder_drop_from_neck = 0.125 * scale;
        let upper_len = 0.29 * scale;
        let forearm_len = 0.26 * scale;
        let side_sign = if left { -1.0 } else { 1.0 };

        // 1. Anatomical wrist & forearm-back direction from controller
        let (wrist, forearm_back) = wrist_and_forearm(left, ctrl, ctrl_kind, scale);

        // 2. Neck pivot (stays anchored when looking down at your own arm)
        let neck = add(
            head.pos,
            add(mul(head.cols[2], 0.08 * scale), mul(head.cols[1], -0.09 * scale)),
        );

        // 3. Torso heading & spine from HMD (+ optional Waist tracker + optional opposite hand)
        let head_fwd_3d = mul(head.cols[2], -1.0);
        let head_fwd = horiz(head_fwd_3d).unwrap_or([0.0, 0.0, -1.0]);
        let head_right = horiz(head.cols[0]).unwrap_or([1.0, 0.0, 0.0]);

        let (torso_right, torso_up, torso_fwd) = if let Some(w) = waist {
            let spine = sub(neck, w.pos);
            let spine_len = len(spine);
            let up = if spine[1] > 0.20 && (0.25..=1.20).contains(&spine_len) {
                unit(lerp3(Y, unit(spine).unwrap_or(Y), 0.55)).unwrap_or(Y)
            } else {
                Y
            };
            let waist_fwd = horiz(mul(w.cols[2], -1.0))
                .or_else(|| horiz(w.cols[2]))
                .unwrap_or(head_fwd);
            let aligned_waist_fwd = if dot(waist_fwd, head_fwd) >= 0.0 {
                waist_fwd
            } else {
                mul(waist_fwd, -1.0)
            };
            let fwd = horiz(lerp3(head_fwd, aligned_waist_fwd, 0.65)).unwrap_or(head_fwd);
            self.torso_fwd = Some(fwd);
            let right = unit(cross(fwd, up)).unwrap_or(head_right);
            (right, up, fwd)
        } else {
            let hands_fwd = other_wrist.and_then(|ow| {
                let lr = if left { sub(ow, wrist) } else { sub(wrist, ow) };
                let horiz_len = (lr[0] * lr[0] + lr[2] * lr[2]).sqrt();
                if horiz_len < 0.16 {
                    return None;
                }
                let h_right = horiz(lr)?;
                let h_fwd = unit(cross(Y, h_right))?;
                (dot(h_fwd, head_fwd) > 0.25).then_some(h_fwd)
            });
            let target_fwd = match hands_fwd {
                Some(hf) => horiz(lerp3(head_fwd, hf, 0.45)).unwrap_or(head_fwd),
                None => head_fwd,
            };
            // Keep torso heading responsive during normal VR posture; only slow yaw when
            // staring sharply down (>38 deg) directly at your arm or feet.
            let looking_straight_down = head_fwd_3d[1] < -0.62;
            let tau = if looking_straight_down { 0.45 } else { 0.08 };
            let yaw_alpha = 1.0 - (-dt / tau).exp();
            let fwd = match self.torso_fwd {
                Some(prev) => horiz(lerp3(prev, target_fwd, yaw_alpha)).unwrap_or(target_fwd),
                None => target_fwd,
            };
            self.torso_fwd = Some(fwd);
            let right = unit(cross(fwd, Y)).unwrap_or(head_right);
            (right, Y, fwd)
        };

        // 4. Shoulder anchored cleanly below neck pivot
        let shoulder = add(
            neck,
            add(
                mul(torso_right, side_sign * shoulder_side),
                mul(torso_up, -shoulder_drop_from_neck),
            ),
        );

        // 5. 2-bone IK circle around shoulder -> wrist (soft-clamped so it NEVER fails)
        let raw_span = sub(wrist, shoulder);
        let raw_d = len(raw_span);
        let n = unit(raw_span).unwrap_or(mul(Y, -1.0));
        let min_d = (upper_len - forearm_len).abs() + 0.025;
        let max_d = upper_len + forearm_len - 0.004;
        let d = raw_d.clamp(min_d, max_d);
        let along = (upper_len * upper_len - forearm_len * forearm_len + d * d) / (2.0 * d);
        let r = (upper_len * upper_len - along * along).max(0.0).sqrt();
        // Anchor circle from wrist back along -n so forearm length matches wrist closely
        let center = sub(wrist, mul(n, d - along));

        let u1 = unit(sub(Y, mul(n, dot(Y, n))))
            .or_else(|| unit(cross(n, torso_right)))
            .or_else(|| unit(cross(n, [1.0, 0.0, 0.0])))
            .unwrap_or([0.0, 1.0, 0.0]);
        let u2 = unit(cross(n, u1)).unwrap_or([1.0, 0.0, 0.0]);

        // 6. Pole cues: true forearm direction + ergonomic prior + Watch D3 elevation + continuity
        let ergo_pole = unit(add(
            mul(torso_right, 0.65 * side_sign),
            add(mul(Y, -1.0), mul(torso_fwd, -0.35)),
        ))
        .unwrap_or(mul(Y, -1.0));
        let ctrl_elbow_guess = add(wrist, mul(forearm_back, forearm_len));
        let ctrl_pole = unit(sub(ctrl_elbow_guess, center));
        let prev_dir = self.prev_elbow_dir;

        let span_h = (r * u1[1].abs()) / forearm_len;
        let h_center = ((wrist[1] - center[1]) / forearm_len).clamp(-0.98, 0.98);
        let h_ctrl = (-forearm_back[1]).clamp(-0.98, 0.98);
        let center_w = (1.0 - span_h).clamp(0.15, 1.0);
        let h_geom = (h_center * center_w + h_ctrl * (1.0 - center_w)).clamp(-0.98, 0.98);
        let geom_weight = (1.0 / (0.20 + span_h)).clamp(0.4, 5.0);

        let s = f64::from(cfg.smoothing_pct.min(100)) / 100.0;
        let e = f64::from(cfg.estimate_pct.min(100)) / 100.0;
        // Mild anti-branch-flip tiebreaker only (actual smoothing happens cleanly on the circle below).
        let prev_w = 0.18;
        let (ergo_w, ctrl_w, watch_w) = if watch_elev.is_some() {
            // 0% estimate = Watch D3 leads strongly; 100% = strong IK estimation + gentle watch nudge
            let ww = 1.5 + 16.5 * (1.0 - e).powf(1.35);
            (0.35 + 1.00 * e, 0.10 + 1.45 * e, ww)
        } else {
            // Without Watch D3: 0% = direct controller forearm cue, 100% = ergonomic arm estimation
            (0.25 + 1.40 * e, 2.00 - 1.40 * e, 0.0)
        };

        let eval_cost = |theta: f64| -> (f64, V3, V3) {
            let dir = add(mul(u1, theta.cos()), mul(u2, theta.sin()));
            let elbow = add(center, mul(dir, r));
            let mut cost = ergo_w * (1.0 - dot(dir, ergo_pole));
            if let Some(cp) = ctrl_pole {
                cost += ctrl_w * (1.0 - dot(dir, cp));
            }
            if let Some(prev) = prev_dir {
                cost += prev_w * (1.0 - dot(dir, prev));
            }
            if let Some(h_target) = watch_elev {
                let h_cand = ((wrist[1] - elbow[1]) / forearm_len).clamp(-1.0, 1.0);
                let err = h_cand - h_target;
                cost += watch_w * err * err;
            }
            (cost, dir, elbow)
        };

        // Coarse search (36 samples) + local refinement (6 steps)
        const SAMPLES: usize = 36;
        let step = std::f64::consts::TAU / SAMPLES as f64;
        let mut best_theta = 0.0;
        let (mut best_cost, mut best_dir, mut _best_elbow) = eval_cost(0.0);
        for i in 1..SAMPLES {
            let th = i as f64 * step;
            let (c, dir, el) = eval_cost(th);
            if c < best_cost {
                best_cost = c;
                best_theta = th;
                best_dir = dir;
                _best_elbow = el;
            }
        }
        let mut delta = step * 0.5;
        for _ in 0..6 {
            for candidate in [best_theta - delta, best_theta + delta] {
                let (c, dir, el) = eval_cost(candidate);
                if c < best_cost {
                    best_cost = c;
                    best_theta = candidate;
                    best_dir = dir;
                    _best_elbow = el;
                }
            }
            delta *= 0.5;
        }

        // 7. Smooth ONLY the elbow swivel direction on the (u1, u2) circle — NEVER lag the Lighthouse wrist!
        // This locks forearm length identically to `forearm_len` and eliminates rubber-band hand lag.
        let tau_swivel = 0.004 + 0.036 * s + 0.140 * s * s;
        let alpha = 1.0 - (-dt / tau_swivel).exp();
        let smooth_dir = match self.prev_elbow_dir {
            Some(prev) => {
                let blended = lerp3(prev, best_dir, alpha);
                let p1 = dot(blended, u1);
                let p2 = dot(blended, u2);
                let pn = p1.hypot(p2);
                if pn > 1e-6 {
                    add(mul(u1, p1 / pn), mul(u2, p2 / pn))
                } else {
                    best_dir
                }
            }
            None => best_dir,
        };
        self.prev_elbow_dir = Some(smooth_dir);
        let smooth_elbow = add(center, mul(smooth_dir, r));

        let t = f64::from(cfg.position_pct.min(100)) / 100.0;
        let pos = lerp3(wrist, smooth_elbow, t);

        // 8. Flip-free forearm orientation (Z = wrist -> elbow, Y = bend outward / parallel transport)
        let z_axis = unit(sub(smooth_elbow, wrist)).unwrap_or(forearm_back);
        let bend_hint = unit(add(mul(smooth_dir, 0.75), mul(Y, 0.25))).unwrap_or(Y);
        let up_seed = match self.prev_up {
            Some(prev) => unit(lerp3(prev, bend_hint, 0.25)).unwrap_or(bend_hint),
            None => bend_hint,
        };
        let up_perp = sub(up_seed, mul(z_axis, dot(up_seed, z_axis)));
        let y_axis = unit(up_perp)
            .or_else(|| unit(cross(z_axis, torso_right)))
            .or_else(|| unit(cross(z_axis, [1.0, 0.0, 0.0])))
            .unwrap_or(Y);
        let x_axis = unit(cross(y_axis, z_axis)).unwrap_or([1.0, 0.0, 0.0]);
        let y_axis = unit(cross(z_axis, x_axis)).unwrap_or(y_axis);
        self.prev_up = Some(y_axis);
        let target_rot = basis_to_quat([x_axis, y_axis, z_axis]);

        // 9. Smooth orientation slerp & filtered velocity (no raw finite-diff jitter spikes to SteamVR)
        let rot = match self.smooth_rot {
            Some(prev_rot) => qslerp(prev_rot, target_rot, alpha),
            None => target_rot,
        };
        self.smooth_rot = Some(rot);

        let raw_vel = match self.prev_pos {
            Some(prev) => mul(sub(pos, prev), 1.0 / dt),
            None => [0.0; 3],
        };
        self.prev_pos = Some(pos);
        let vel_alpha = 1.0 - (-dt / 0.028).exp();
        let mut vel = lerp3(self.smooth_vel, raw_vel, vel_alpha);
        let speed = len(vel);
        if speed > 3.0 {
            vel = mul(vel, 3.0 / speed);
        }
        self.smooth_vel = vel;

        SolvedPose {
            pos,
            rot,
            vel,
            elbow: smooth_elbow,
            wrist,
            h_geom,
            geom_weight,
        }
    }
}

// ---------------------------------------------------------------------------
// Windows Shared Memory bridge (matches driver.cpp ABI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod shm {
    use super::*;

    const PAGE_READWRITE: u32 = 0x04;
    const FILE_MAP_ALL_ACCESS: u32 = 0x000F_001F;
    const ERROR_ALREADY_EXISTS: u32 = 183;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileMappingW(
            file: isize,
            attr: *const c_void,
            protect: u32,
            max_hi: u32,
            max_lo: u32,
            name: *const u16,
        ) -> isize;
        fn MapViewOfFile(
            mapping: isize,
            access: u32,
            off_hi: u32,
            off_lo: u32,
            bytes: usize,
        ) -> *mut c_void;
        fn UnmapViewOfFile(base: *const c_void) -> i32;
        fn CloseHandle(h: isize) -> i32;
        fn GetLastError() -> u32;
        pub(super) fn GetTickCount64() -> u64;
    }

    pub(super) struct ShmWriter {
        handle: isize,
        ptr: *mut SharedState,
    }

    // SAFETY: `ptr` points to a mapped Windows pagefile section owned for the lifetime of `ShmWriter`.
    unsafe impl Send for ShmWriter {}

    impl ShmWriter {
        pub(super) fn open() -> Option<Self> {
            let name: Vec<u16> = SHM_NAME.encode_utf16().chain([0]).collect();
            let handle = unsafe {
                CreateFileMappingW(
                    -1,
                    ptr::null(),
                    PAGE_READWRITE,
                    0,
                    size_of::<SharedState>() as u32,
                    name.as_ptr(),
                )
            };
            if handle == 0 {
                return None;
            }
            let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<SharedState>()) };
            if view.is_null() {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return None;
            }
            let state = view.cast::<SharedState>();
            unsafe {
                if !already || (*state).magic != SHM_MAGIC || (*state).version != SHM_VERSION {
                    ptr::write_bytes(view, 0, size_of::<SharedState>());
                    (*state).magic = SHM_MAGIC;
                    (*state).version = SHM_VERSION;
                }
            }
            Some(Self { handle, ptr: state })
        }

        pub(super) fn driver_alive(&self) -> bool {
            let now = unsafe { GetTickCount64() };
            let beat = unsafe { (*self.ptr).driver_heartbeat_ms.load(Ordering::Acquire) };
            beat > 0 && now.saturating_sub(beat) <= DRIVER_HEARTBEAT_TIMEOUT_MS
        }

        pub(super) fn write_slot(&self, side: usize, active: bool, pos: V3, rot: Q4, vel: V3) {
            if side >= 2 {
                return;
            }
            let now = unsafe { GetTickCount64() };
            unsafe {
                let slot = &mut (*self.ptr).slot[side];
                let seq = slot.seq.load(Ordering::Relaxed);
                slot.seq.store(seq.wrapping_add(1) | 1, Ordering::Release);
                fence(Ordering::Release);
                slot.active = u32::from(active);
                slot.updated_ms = now;
                slot.pos = pos;
                slot.rot = rot;
                slot.vel = vel;
                fence(Ordering::Release);
                slot.seq.store((seq.wrapping_add(1) | 1).wrapping_add(1), Ordering::Release);
            }
        }

        pub(super) fn clear_all(&self) {
            for side in 0..2 {
                self.write_slot(side, false, [0.0; 3], [0.0, 0.0, 0.0, 1.0], [0.0; 3]);
            }
        }
    }

    impl Drop for ShmWriter {
        fn drop(&mut self) {
            self.clear_all();
            unsafe {
                let _ = UnmapViewOfFile(self.ptr.cast());
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Clean dynamic OpenVR background reader (NO hardcoded SteamVR hashes!)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod openvr {
    use super::*;

    const DEVICE_COUNT: usize = 64;
    const HMD_INDEX: u32 = 0;
    const CLASS_HMD: i32 = 1;
    const CLASS_CONTROLLER: i32 = 2;
    const CLASS_TRACKER: i32 = 3;
    const ROLE_LEFT: i32 = 1;
    const ROLE_RIGHT: i32 = 2;
    const STANDING: i32 = 1;
    const RUNNING_OK: i32 = 200;
    const PROP_TRACKING_SYSTEM: i32 = 1000;
    const PROP_SERIAL_NUMBER: i32 = 1002;
    const PROP_CONTROLLER_TYPE: i32 = 7000;
    const PROP_OK: i32 = 0;
    const VR_APP_BACKGROUND: i32 = 3;
    const LOAD_SAFE: u32 = 0x0000_0100 | 0x0000_0800;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct TrackingPose {
        matrix: [[f32; 4]; 3],
        velocity: [f32; 3],
        omega: [f32; 3],
        result: i32,
        valid: u8,
        connected: u8,
    }

    #[repr(C)]
    #[derive(Default)]
    struct VrEvent {
        kind: u32,
        device: u32,
        age: f32,
        data: [u64; 6],
    }

    #[repr(C)]
    struct HmdMatrix34 {
        m: [[f32; 4]; 3],
    }

    type FnInit = unsafe extern "C" fn(*mut i32, i32, *const u8) -> u32;
    type FnGetInterface = unsafe extern "C" fn(*const u8, *mut i32) -> *const FunctionTable;
    type FnIsValid = unsafe extern "C" fn(*const u8) -> u8;
    type FnShutdown = unsafe extern "C" fn();

    type FnPoses = unsafe extern "system" fn(i32, f32, *mut TrackingPose, u32);
    type FnRawToStanding = unsafe extern "system" fn() -> HmdMatrix34;
    type FnHint = unsafe extern "system" fn(i32) -> u32;
    type FnRole = unsafe extern "system" fn(u32) -> i32;
    type FnClass = unsafe extern "system" fn(u32) -> i32;
    type FnConnected = unsafe extern "system" fn(u32) -> u8;
    type FnStringProp = unsafe extern "system" fn(u32, i32, *mut u8, u32, *mut i32) -> u32;
    type FnPoll = unsafe extern "system" fn(*mut VrEvent, u32) -> u8;

    #[repr(C)]
    struct FunctionTable {
        _before_poses: [usize; 12],
        poses: Option<FnPoses>,
        _seated_to_standing: usize,
        raw_to_standing: Option<FnRawToStanding>,
        _before_hint: [usize; 3],
        hint: Option<FnHint>,
        role: Option<FnRole>,
        class: Option<FnClass>,
        connected: Option<FnConnected>,
        _before_string: [usize; 6],
        string_prop: Option<FnStringProp>,
        _before_poll: usize,
        poll: Option<FnPoll>,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
        fn FreeLibrary(module: isize) -> i32;
    }

    pub(super) struct VrFrame {
        pub head: Option<Rigid>,
        pub left: Option<(Rigid, ControllerKind)>,
        pub right: Option<(Rigid, ControllerKind)>,
        pub waist: Option<Rigid>,
        pub standing_from_raw: Rigid,
    }

    pub(super) struct Session {
        module: isize,
        shutdown: FnShutdown,
        poses: FnPoses,
        raw_to_standing: FnRawToStanding,
        hint: FnHint,
        role: FnRole,
        class: FnClass,
        connected: FnConnected,
        string_prop: Option<FnStringProp>,
        poll: FnPoll,
        waist_serials: Vec<String>,
        last_waist_refresh: Instant,
    }

    // SAFETY: `Session` owns its OpenVR runtime connection exclusively on the tracker worker thread.
    unsafe impl Send for Session {}

    impl Session {
        pub(super) fn try_connect() -> Option<Self> {
            let dll_path = find_openvr_api_dll()?;
            let wide: Vec<u16> = dll_path.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
            let module = unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), LOAD_SAFE) };
            if module == 0 {
                return None;
            }
            macro_rules! load_fn {
                ($sym:literal, $ty:ty) => {{
                    let p = unsafe { GetProcAddress(module, $sym.as_ptr()) };
                    if p.is_null() {
                        unsafe {
                            let _ = FreeLibrary(module);
                        }
                        return None;
                    }
                    unsafe { transmute::<*const c_void, $ty>(p) }
                }};
            }
            let init = load_fn!(b"VR_InitInternal2\0", FnInit);
            let get_if = load_fn!(b"VR_GetGenericInterface\0", FnGetInterface);
            let is_valid = load_fn!(b"VR_IsInterfaceVersionValid\0", FnIsValid);
            let shutdown = load_fn!(b"VR_ShutdownInternal\0", FnShutdown);

            let mut err = -1;
            let token = unsafe { init(&raw mut err, VR_APP_BACKGROUND, ptr::null()) };
            if err != 0 || token == 0 {
                unsafe {
                    let _ = FreeLibrary(module);
                }
                return None;
            }

            // Try IVRSystem_026 (SteamVR 2.18+) then older compatible versions.
            let mut tbl_ptr: *const FunctionTable = ptr::null();
            for (ver, fn_ver) in [
                (b"IVRSystem_026\0".as_slice(), b"FnTable:IVRSystem_026\0".as_slice()),
                (b"IVRSystem_025\0".as_slice(), b"FnTable:IVRSystem_025\0".as_slice()),
                (b"IVRSystem_022\0".as_slice(), b"FnTable:IVRSystem_022\0".as_slice()),
            ] {
                if unsafe { is_valid(ver.as_ptr()) } == 1 {
                    err = -1;
                    let raw = unsafe { get_if(fn_ver.as_ptr(), &raw mut err) };
                    if err == 0 && !raw.is_null() && raw.is_aligned() {
                        tbl_ptr = raw;
                        break;
                    }
                }
            }
            if tbl_ptr.is_null() {
                unsafe {
                    shutdown();
                    let _ = FreeLibrary(module);
                }
                return None;
            }
            let tbl = unsafe { &*tbl_ptr };
            let (Some(poses), Some(raw_to_standing), Some(hint), Some(role), Some(class), Some(connected), Some(poll)) = (
                tbl.poses,
                tbl.raw_to_standing,
                tbl.hint,
                tbl.role,
                tbl.class,
                tbl.connected,
                tbl.poll,
            ) else {
                unsafe {
                    shutdown();
                    let _ = FreeLibrary(module);
                }
                return None;
            };
            Some(Self {
                module,
                shutdown,
                poses,
                raw_to_standing,
                hint,
                role,
                class,
                connected,
                string_prop: tbl.string_prop,
                poll,
                waist_serials: read_waist_tracker_serials(),
                last_waist_refresh: Instant::now(),
            })
        }

        fn string(&self, idx: u32, prop: i32) -> Option<String> {
            let f = self.string_prop?;
            let mut buf = [0u8; 128];
            let mut err = -1;
            let n = unsafe { f(idx, prop, buf.as_mut_ptr(), buf.len() as u32, &raw mut err) };
            if err != PROP_OK || n == 0 {
                return None;
            }
            let slice = buf.get(..(n as usize).min(buf.len()))?;
            let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
            std::str::from_utf8(trimmed).ok().map(str::to_owned)
        }

        /// Returns `None` if SteamVR signalled quit.
        pub(super) fn poll_frame(&mut self) -> Option<VrFrame> {
            for _ in 0..32 {
                let mut ev = VrEvent::default();
                if unsafe { (self.poll)(&raw mut ev, size_of::<VrEvent>() as u32) } == 0 {
                    break;
                }
                if matches!(ev.kind, 700 | 704 | 705) {
                    return None;
                }
            }
            if self.last_waist_refresh.elapsed() >= Duration::from_secs(5) {
                self.last_waist_refresh = Instant::now();
                self.waist_serials = read_waist_tracker_serials();
            }

            let mut rows = [TrackingPose::default(); DEVICE_COUNT];
            // Request 14 ms Valve Lighthouse photon prediction so virtual forearm moves
            // in exact lockstep with rendered Index controllers in SteamVR / VRChat.
            unsafe { (self.poses)(STANDING, 0.014, rows.as_mut_ptr(), DEVICE_COUNT as u32) };
            let raw_mat = unsafe { (self.raw_to_standing)() };
            let standing_from_raw = Rigid::from_matrix(raw_mat.m).unwrap_or_default();

            let valid_pose = |idx: u32| -> Option<Rigid> {
                let r = rows.get(idx as usize)?;
                if r.connected != 1 || r.valid != 1 || r.result != RUNNING_OK {
                    return None;
                }
                Rigid::from_matrix(r.matrix)
            };

            let head = if unsafe { (self.class)(HMD_INDEX) == CLASS_HMD && (self.connected)(HMD_INDEX) == 1 } {
                valid_pose(HMD_INDEX)
            } else {
                None
            };

            let kind_of = |idx: u32| -> ControllerKind {
                if self.string(idx, PROP_CONTROLLER_TYPE).is_some_and(|s| {
                    let lo = s.to_ascii_lowercase();
                    lo.contains("knuckles") || lo.contains("index")
                }) {
                    ControllerKind::Knuckles
                } else {
                    ControllerKind::Generic
                }
            };

            let find_hand = |target_role: i32| -> Option<(Rigid, ControllerKind)> {
                let h = unsafe { (self.hint)(target_role) };
                if (1..DEVICE_COUNT as u32).contains(&h)
                    && unsafe { (self.class)(h) == CLASS_CONTROLLER && (self.connected)(h) == 1 }
                {
                    if let Some(p) = valid_pose(h) {
                        return Some((p, kind_of(h)));
                    }
                }
                for idx in 1..DEVICE_COUNT as u32 {
                    if unsafe {
                        (self.class)(idx) == CLASS_CONTROLLER
                            && (self.role)(idx) == target_role
                            && (self.connected)(idx) == 1
                    } {
                        if let Some(p) = valid_pose(idx) {
                            return Some((p, kind_of(idx)));
                        }
                    }
                }
                None
            };

            let left = find_hand(ROLE_LEFT);
            let right = find_hand(ROLE_RIGHT);

            let mut waist = None;
            for idx in 1..DEVICE_COUNT as u32 {
                if unsafe { (self.class)(idx) != CLASS_TRACKER || (self.connected)(idx) != 1 } {
                    continue;
                }
                if self.string(idx, PROP_TRACKING_SYSTEM).as_deref() == Some("nyades_pulse_forearm") {
                    continue;
                }
                let by_type = self
                    .string(idx, PROP_CONTROLLER_TYPE)
                    .is_some_and(|s| s.to_ascii_lowercase().contains("waist"));
                let by_serial = !self.waist_serials.is_empty()
                    && self
                        .string(idx, PROP_SERIAL_NUMBER)
                        .is_some_and(|ser| self.waist_serials.iter().any(|w| w.eq_ignore_ascii_case(&ser)));
                if by_type || by_serial {
                    waist = valid_pose(idx);
                    if waist.is_some() {
                        break;
                    }
                }
            }

            Some(VrFrame {
                head,
                left,
                right,
                waist,
                standing_from_raw,
            })
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                (self.shutdown)();
                let _ = FreeLibrary(self.module);
            }
        }
    }

    fn read_waist_tracker_serials() -> Vec<String> {
        let mut out = Vec::new();
        let Some(vrpath) = openvrpaths_file() else {
            return out;
        };
        let Ok(raw) = fs::read_to_string(&vrpath) else {
            return out;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return out;
        };
        let Some(cfg_dir) = json
            .get("config")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
        else {
            return out;
        };
        let Ok(sraw) = fs::read_to_string(PathBuf::from(cfg_dir).join("steamvr.vrsettings")) else {
            return out;
        };
        let Ok(sjson) = serde_json::from_str::<serde_json::Value>(&sraw) else {
            return out;
        };
        if let Some(trackers) = sjson.get("trackers").and_then(|v| v.as_object()) {
            for (k, v) in trackers {
                if v.as_str().is_some_and(|r| r.eq_ignore_ascii_case("TrackerRole_Waist"))
                    && let Some(serial) = k.rsplit('/').next()
                    && !serial.is_empty()
                {
                    out.push(serial.to_owned());
                }
            }
        }
        out
    }

    fn find_openvr_api_dll() -> Option<PathBuf> {
        if let Some(vrpath) = openvrpaths_file()
            && let Ok(text) = fs::read_to_string(&vrpath)
            && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(runtimes) = json.get("runtime").and_then(|v| v.as_array())
        {
            for item in runtimes {
                if let Some(dir) = item.as_str() {
                    let candidate = PathBuf::from(dir).join("bin").join("win64").join("openvr_api.dll");
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        let fallback = PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\openvr_api.dll");
        fallback.is_file().then_some(fallback)
    }
}

// ---------------------------------------------------------------------------
// Driver discovery & 1-click registration
// ---------------------------------------------------------------------------

fn openvrpaths_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("openvr").join("openvrpaths.vrpath"))
}

pub(crate) fn find_driver_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for rel in [
            Path::new("driver").join("nyades_pulse_forearm"),
            Path::new("nyades_pulse_forearm").to_path_buf(),
            Path::new("..").join("..").join("vr-driver").join("nyades_pulse_forearm"),
        ] {
            let candidate = parent.join(rel);
            if candidate
                .join("bin")
                .join("win64")
                .join("driver_nyades_pulse_forearm.dll")
                .is_file()
            {
                return fs::canonicalize(&candidate).ok().or(Some(candidate));
            }
        }
    }
    None
}

fn strip_unc_prefix(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
}

pub(crate) fn is_driver_installed() -> bool {
    let Some(expected) = find_driver_dir().map(|p| strip_unc_prefix(&p)) else {
        return false;
    };
    let Some(vrpath) = openvrpaths_file() else {
        return false;
    };
    let Ok(text) = fs::read_to_string(&vrpath) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    json.get("external_drivers")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .any(|entry| entry.eq_ignore_ascii_case(&expected))
        })
}

pub(crate) fn install_driver() -> Result<String, String> {
    let driver_dir = find_driver_dir()
        .ok_or_else(|| "SteamVR driver files not found next to Nyades Pulse.".to_owned())?;
    let clean_path = strip_unc_prefix(&driver_dir);
    let vrpath = openvrpaths_file().ok_or_else(|| "Could not find SteamVR openvrpaths.vrpath.".to_owned())?;
    let raw = fs::read_to_string(&vrpath)
        .map_err(|_| "SteamVR has not been run yet (openvrpaths.vrpath missing).".to_owned())?;
    let mut json: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Could not parse openvrpaths.vrpath: {e}"))?;

    let list = json
        .as_object_mut()
        .ok_or_else(|| "Invalid openvrpaths.vrpath structure.".to_owned())?
        .entry("external_drivers")
        .or_insert_with(|| serde_json::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| "external_drivers is not a list.".to_owned())?;

    // Remove any stale Nyades Pulse forearm/elbow entries (like old QA folders).
    list.retain(|item| {
        !item.as_str().is_some_and(|s| {
            let lower = s.to_ascii_lowercase();
            lower.contains("nyades_pulse_forearm") || lower.contains("nyades_pulse_elbow")
        })
    });
    list.push(serde_json::Value::String(clean_path.clone()));

    let updated =
        serde_json::to_string_pretty(&json).map_err(|e| format!("Failed to encode openvrpaths.vrpath: {e}"))?;
    let tmp = vrpath.with_extension("vrpath.tmp");
    fs::write(&tmp, updated).map_err(|e| format!("Failed to write openvrpaths.vrpath: {e}"))?;
    fs::rename(&tmp, &vrpath).map_err(|e| format!("Failed to save openvrpaths.vrpath: {e}"))?;

    // Best-effort: pre-configure elbow roles & enable driver in steamvr.vrsettings
    // without touching any existing Vive tracker roles.
    if let Some(cfg_dir) = json
        .get("config")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    {
        let settings_path = PathBuf::from(cfg_dir).join("steamvr.vrsettings");
        if let Ok(sraw) = fs::read_to_string(&settings_path)
            && let Ok(mut sjson) = serde_json::from_str::<serde_json::Value>(&sraw)
            && let Some(root) = sjson.as_object_mut()
        {
            let drv = root
                .entry("driver_nyades_pulse_forearm")
                .or_insert_with(|| serde_json::json!({}));
            if let Some(obj) = drv.as_object_mut() {
                obj.insert("enable".into(), serde_json::Value::Bool(true));
            }
            let trackers = root.entry("trackers").or_insert_with(|| serde_json::json!({}));
            if let Some(obj) = trackers.as_object_mut() {
                obj.entry("/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-L")
                    .or_insert_with(|| serde_json::Value::String("TrackerRole_LeftElbow".into()));
                obj.entry("/devices/nyades_pulse_forearm/NYADES-PULSE-FOREARM-R")
                    .or_insert_with(|| serde_json::Value::String("TrackerRole_RightElbow".into()));
            }
            if let Ok(encoded) = serde_json::to_string_pretty(&sjson) {
                let stmp = settings_path.with_extension("vrsettings.tmp");
                if fs::write(&stmp, encoded).is_ok() {
                    let _ = fs::rename(&stmp, &settings_path);
                }
            }
        }
    }

    Ok(format!("Driver installed ({clean_path}). Restart SteamVR to activate."))
}

// ---------------------------------------------------------------------------
// Background Tracker Service owned by Runtime
// ---------------------------------------------------------------------------

pub(crate) struct Service {
    cfg: Arc<Mutex<TrackerSettings>>,
    snap: Arc<Mutex<TrackerSnapshot>>,
    zero_req: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
}

impl Service {
    pub(crate) fn start(
        initial: TrackerSettings,
        watch_session: Arc<dyn Fn() -> Option<u64> + Send + Sync>,
        start_arm: Arc<dyn Fn(u64) -> Option<crate::watch::arm_api::ArmRequest> + Send + Sync>,
    ) -> Self {
        let cfg = Arc::new(Mutex::new(initial));
        let snap = Arc::new(Mutex::new(TrackerSnapshot {
            enabled: initial.enabled,
            driver_installed: is_driver_installed(),
            ..TrackerSnapshot::default()
        }));
        let zero_req = Arc::new(AtomicBool::new(false));
        let stopping = Arc::new(AtomicBool::new(false));

        let c2 = Arc::clone(&cfg);
        let s2 = Arc::clone(&snap);
        let z2 = Arc::clone(&zero_req);
        let stop2 = Arc::clone(&stopping);

        let _ = std::thread::Builder::new()
            .name("vr-elbow-tracker".into())
            .spawn(move || {
                run_loop(&c2, &s2, &z2, &stop2, &*watch_session, &*start_arm);
            });

        Self {
            cfg,
            snap,
            zero_req,
            stopping,
        }
    }

    pub(crate) fn update(&self, next: TrackerSettings) {
        if let Ok(mut g) = self.cfg.lock() {
            *g = next;
        }
    }

    pub(crate) fn zero_watch(&self) {
        self.zero_req.store(true, Ordering::Release);
    }

    pub(crate) fn snapshot(&self) -> TrackerSnapshot {
        self.snap.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(not(windows))]
fn run_loop(
    _cfg: &Mutex<TrackerSettings>,
    _snap: &Mutex<TrackerSnapshot>,
    _zero: &AtomicBool,
    _stopping: &AtomicBool,
    _watch_session: &(dyn Fn() -> Option<u64> + Send + Sync),
    _start_arm: &(dyn Fn(u64) -> Option<crate::watch::arm_api::ArmRequest> + Send + Sync),
) {
}

#[cfg(windows)]
struct HighResTimer;

#[cfg(windows)]
impl HighResTimer {
    fn acquire() -> Self {
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn timeBeginPeriod(period: u32) -> u32;
        }
        unsafe {
            let _ = timeBeginPeriod(1);
        }
        Self
    }
}

#[cfg(windows)]
impl Drop for HighResTimer {
    fn drop(&mut self) {
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn timeEndPeriod(period: u32) -> u32;
        }
        unsafe {
            let _ = timeEndPeriod(1);
        }
    }
}

#[cfg(windows)]
fn run_loop(
    cfg_lock: &Mutex<TrackerSettings>,
    snap_lock: &Mutex<TrackerSnapshot>,
    zero_req: &AtomicBool,
    stopping: &AtomicBool,
    watch_session: &(dyn Fn() -> Option<u64> + Send + Sync),
    start_arm: &(dyn Fn(u64) -> Option<crate::watch::arm_api::ArmRequest> + Send + Sync),
) {
    let _timer_guard = HighResTimer::acquire();
    let mut shm = shm::ShmWriter::open();
    let mut vr: Option<openvr::Session> = None;
    let mut last_vr_try = Instant::now() - Duration::from_secs(10);
    let mut last_install_check = Instant::now() - Duration::from_secs(10);
    let mut driver_installed = is_driver_installed();

    let mut left_solver = ArmSolver::default();
    let mut right_solver = ArmSolver::default();
    let mut watch_imu = WatchImuFilter::default();
    let mut arm_req: Option<(u64, crate::watch::arm_api::ArmRequest)> = None;
    let mut last_arm_try = Instant::now() - Duration::from_secs(10);
    let mut was_enabled = false;

    while !stopping.load(Ordering::Acquire) {
        let now = Instant::now();
        let cfg = cfg_lock.lock().map(|g| *g).unwrap_or_default();

        if shm.is_none() {
            shm = shm::ShmWriter::open();
        }
        if now.saturating_duration_since(last_install_check) >= Duration::from_secs(2) {
            last_install_check = now;
            driver_installed = is_driver_installed();
        }
        let driver_active = shm.as_ref().is_some_and(shm::ShmWriter::driver_alive);

        if zero_req.swap(false, Ordering::AcqRel) {
            watch_imu.reset_alignment();
        }

        if !cfg.enabled {
            if was_enabled {
                was_enabled = false;
                if let Some(w) = &shm {
                    w.clear_all();
                }
                arm_req = None;
                vr = None;
                left_solver.reset();
                right_solver.reset();
                watch_imu.reset();
            }
            if let Ok(mut s) = snap_lock.lock() {
                *s = TrackerSnapshot {
                    enabled: false,
                    steamvr_connected: driver_active,
                    driver_installed,
                    driver_active,
                    ..TrackerSnapshot::default()
                };
            }
            std::thread::sleep(Duration::from_millis(120));
            continue;
        }
        was_enabled = true;

        // Manage Watch D3 IMU stream cleanly in background when requested & watch connected.
        if cfg.use_watch_imu {
            let current_sess = watch_session();
            if let Some((owned_sess, req)) = &arm_req {
                let view = req.view(now);
                let dead = current_sess != Some(*owned_sess)
                    || matches!(
                        view.phase,
                        crate::watch::arm_api::ArmPhase::Stopped
                            | crate::watch::arm_api::ArmPhase::Unavailable
                            | crate::watch::arm_api::ArmPhase::Unverified
                    );
                if dead {
                    arm_req = None;
                    watch_imu.reset();
                } else {
                    let rows = req.drain(now);
                    if !rows.is_empty() {
                        watch_imu.ingest(&rows, cfg.smoothing_pct, now);
                    }
                }
            } else if let Some(sess) = current_sess
                && now.saturating_duration_since(last_arm_try) >= Duration::from_secs(1)
            {
                last_arm_try = now;
                if let Some(req) = start_arm(sess) {
                    arm_req = Some((sess, req));
                }
            }
        } else if arm_req.is_some() {
            arm_req = None;
            watch_imu.reset();
        }

        // Connect to SteamVR (background role: never launches SteamVR).
        if vr.is_none() && now.saturating_duration_since(last_vr_try) >= Duration::from_millis(750) {
            last_vr_try = now;
            vr = openvr::Session::try_connect();
        }

        let mut next_snap = TrackerSnapshot {
            enabled: true,
            steamvr_connected: vr.is_some(),
            driver_installed,
            driver_active,
            watch_imu_active: watch_imu.is_fresh(now),
            watch_imu_aligned: watch_imu.aligned(now),
            ..TrackerSnapshot::default()
        };

        if let Some(session) = &mut vr {
            if let Some(frame) = session.poll_frame() {
                next_snap.has_head = frame.head.is_some();
                next_snap.has_left_ctrl = frame.left.is_some();
                next_snap.has_right_ctrl = frame.right.is_some();
                next_snap.has_waist = frame.waist.is_some();

                let t_raw = frame.standing_from_raw;
                let watch_elev = watch_imu.forearm_elevation(cfg.smoothing_pct, now);
                let scale = f64::from(cfg.arm_scale_pct.clamp(80, 120)) / 100.0;
                let left_wrist = frame.left.map(|(c, k)| wrist_and_forearm(true, c, k, scale).0);
                let right_wrist = frame.right.map(|(c, k)| wrist_and_forearm(false, c, k, scale).0);

                // Left tracker (slot 0)
                if cfg.arm.has_left()
                    && let (Some(head), Some((ctrl, kind))) = (frame.head, frame.left)
                {
                    let solved =
                        left_solver.solve(true, head, ctrl, kind, right_wrist, frame.waist, watch_elev, cfg, now);
                    if cfg.use_watch_imu && watch_imu.is_fresh(now) {
                        watch_imu.learn(solved.h_geom, solved.geom_weight, now);
                    }
                    if let Some(w) = &shm {
                        w.write_slot(
                            0,
                            true,
                            t_raw.inverse_point(solved.pos),
                            t_raw.inverse_rot(solved.rot),
                            t_raw.inverse_vec(solved.vel),
                        );
                    }
                    next_snap.publishing_left = true;
                } else {
                    left_solver.reset();
                    if let Some(w) = &shm {
                        w.write_slot(0, false, [0.0; 3], [0.0, 0.0, 0.0, 1.0], [0.0; 3]);
                    }
                }

                // Right tracker (slot 1)
                if cfg.arm.has_right()
                    && let (Some(head), Some((ctrl, kind))) = (frame.head, frame.right)
                {
                    let use_watch_here = !cfg.arm.has_left();
                    let solved = right_solver.solve(
                        false,
                        head,
                        ctrl,
                        kind,
                        left_wrist,
                        frame.waist,
                        if use_watch_here { watch_elev } else { None },
                        cfg,
                        now,
                    );
                    if use_watch_here && cfg.use_watch_imu && watch_imu.is_fresh(now) {
                        watch_imu.learn(solved.h_geom, solved.geom_weight, now);
                    }
                    if let Some(w) = &shm {
                        w.write_slot(
                            1,
                            true,
                            t_raw.inverse_point(solved.pos),
                            t_raw.inverse_rot(solved.rot),
                            t_raw.inverse_vec(solved.vel),
                        );
                    }
                    next_snap.publishing_right = true;
                } else {
                    right_solver.reset();
                    if let Some(w) = &shm {
                        w.write_slot(1, false, [0.0; 3], [0.0, 0.0, 0.0, 1.0], [0.0; 3]);
                    }
                }
            } else {
                // SteamVR quit or disconnected.
                vr = None;
                left_solver.reset();
                right_solver.reset();
                if let Some(w) = &shm {
                    w.clear_all();
                }
                next_snap.steamvr_connected = false;
            }
        } else if let Some(w) = &shm {
            w.clear_all();
        }

        if let Ok(mut s) = snap_lock.lock() {
            *s = next_snap;
        }
        std::thread::sleep(Duration::from_millis(if vr.is_some() { 5 } else { 100 }));
    }

    if let Some(w) = &shm {
        w.clear_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigid_inverse_roundtrip_matches_chaperone_yaw_and_translation() {
        let yaw = 0.908_985_6_f32;
        let (s, c) = (yaw.sin(), yaw.cos());
        let mat = [
            [c, 0.0, s, 0.42],
            [0.0, 1.0, 0.0, -0.15],
            [-s, 0.0, c, -1.25],
        ];
        let r = Rigid::from_matrix(mat);
        assert!(r.is_some());
        if let Some(r) = r {
            let p_raw = [0.3, 1.1, -0.4];
            let p_stand = add(
                add(mul(r.cols[0], p_raw[0]), mul(r.cols[1], p_raw[1])),
                add(mul(r.cols[2], p_raw[2]), r.pos),
            );
            let back = r.inverse_point(p_stand);
            for i in 0..3 {
                assert!((back[i] - p_raw[i]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn solver_places_tracker_between_wrist_and_elbow_and_never_fails() {
        let mut solver = ArmSolver::default();
        let head = Rigid {
            pos: [0.0, 1.65, 0.0],
            ..Rigid::default()
        };
        let ctrl = Rigid {
            pos: [-0.22, 1.22, -0.36],
            ..Rigid::default()
        };
        let now = Instant::now();

        let mid = solver.solve(
            true,
            head,
            ctrl,
            ControllerKind::Knuckles,
            None,
            None,
            None,
            TrackerSettings {
                enabled: true,
                position_pct: 50,
                ..TrackerSettings::default()
            },
            now,
        );
        for i in 0..3 {
            let expected = 0.5 * (mid.wrist[i] + mid.elbow[i]);
            assert!((mid.pos[i] - expected).abs() < 1e-6);
        }
        assert!(mid.pos.iter().all(|v| v.is_finite()));
        assert!((qnorm(mid.rot)[0..4].iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-6);

        // Overextended straight-up reach must still produce finite pose without flipping or failing
        let high_ctrl = Rigid {
            pos: [-0.17, 2.35, 0.0],
            ..Rigid::default()
        };
        let high = solver.solve(
            true,
            head,
            high_ctrl,
            ControllerKind::Knuckles,
            None,
            None,
            Some(-0.95),
            TrackerSettings::default(),
            now + Duration::from_millis(16),
        );
        assert!(high.pos.iter().all(|v| v.is_finite()));
        assert!(high.rot.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn knuckles_wrist_and_elbow_match_live_index_controller_geometry() {
        let head = Rigid {
            cols: [[0.45, -0.08, -0.89], [-0.48, 0.82, -0.32], [0.75, 0.57, 0.33]],
            pos: [0.901, 1.344, -0.458],
            rot: [0.0, 0.0, 0.0, 1.0],
        };
        let left_ctrl = Rigid {
            cols: [[0.62, -0.57, -0.54], [0.61, 0.78, -0.12], [0.49, -0.25, 0.83]],
            pos: [0.726, 0.886, -0.396],
            rot: [0.0, 0.0, 0.0, 1.0],
        };
        let mut solver = ArmSolver::default();
        let solved = solver.solve(
            true,
            head,
            left_ctrl,
            ControllerKind::Knuckles,
            None,
            None,
            None,
            TrackerSettings {
                enabled: true,
                position_pct: 50,
                ..TrackerSettings::default()
            },
            Instant::now(),
        );
        // True Knuckles wrist sits ~19 cm behind gdc2015 tip (not at 5.5 cm on the thumbstick)
        let d_tip_wrist = len(sub(solved.wrist, left_ctrl.pos));
        assert!((0.17..=0.21).contains(&d_tip_wrist), "wrist dist={d_tip_wrist}");
        // Midpoint tracker sits ~13 cm behind wrist (~31 cm behind tip), and elbow is ~26 cm behind wrist
        let d_wrist_elbow = len(sub(solved.elbow, solved.wrist));
        assert!((0.25..=0.27).contains(&d_wrist_elbow), "forearm={d_wrist_elbow}");
        let d_wrist_mid = len(sub(solved.pos, solved.wrist));
        assert!((0.12..=0.14).contains(&d_wrist_mid), "mid={d_wrist_mid}");
        // Forearm angles upward toward shoulder (not pitched -40 deg downward with raw handle +Z)
        assert!(solved.elbow[1] > solved.wrist[1] + 0.04, "elbow y={} wrist y={}", solved.elbow[1], solved.wrist[1]);
    }

    #[test]
    fn watch_elevation_visibly_drives_elbow_with_stationary_controller() {
        let head = Rigid {
            pos: [0.0, 1.65, 0.0],
            ..Rigid::default()
        };
        let ctrl = Rigid {
            pos: [-0.20, 1.32, -0.45],
            ..Rigid::default()
        };
        let cfg = TrackerSettings {
            enabled: true,
            position_pct: 50,
            ..TrackerSettings::default()
        };
        let now = Instant::now();
        let mut s_low = ArmSolver::default();
        let low = s_low.solve(true, head, ctrl, ControllerKind::Knuckles, None, None, Some(0.65), cfg, now);
        let mut s_high = ArmSolver::default();
        let high = s_high.solve(true, head, ctrl, ControllerKind::Knuckles, None, None, Some(-0.55), cfg, now);
        // Raising elbow via Watch D3 (negative h = elbow above wrist) must lift tracker > 10 cm
        assert!(
            high.pos[1] - low.pos[1] > 0.10,
            "high.y={} low.y={} delta={}",
            high.pos[1],
            low.pos[1],
            high.pos[1] - low.pos[1]
        );
    }
}
