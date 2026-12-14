
"""Offline-only geometry contracts. No SteamVR, hardware, process or network access."""
from dataclasses import dataclass
from math import acos, cos, isfinite, sin, sqrt

Vec = tuple[float, float, float]
Mat = tuple[Vec, Vec, Vec]
IDENTITY: Mat = ((1., 0., 0.), (0., 1., 0.), (0., 0., 1.))
ZERO: Vec = (0., 0., 0.)


def transpose(a):
    return tuple(zip(*a))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b, strict=True))


def add(a, b):
    return tuple(x + y for x, y in zip(a, b, strict=True))


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b, strict=True))


def scale(a, k):
    return tuple(x * k for x in a)


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return (y*w-z*v, z*u-x*w, x*v-y*u)


def norm(a):
    return sqrt(dot(a, a))


def mul(a, b):
    return tuple(tuple(dot(row, col) for col in transpose(b)) for row in a)


def vec(a, v):
    return tuple(dot(row, v) for row in a)


def rotation(axis: int, angle: float) -> Mat:
    c, s = cos(angle), sin(angle)
    return (((1., 0., 0.), (0., c, -s), (0., s, c)),
            ((c, 0., s), (0., 1., 0.), (-s, 0., c)),
            ((c, -s, 0.), (s, c, 0.), (0., 0., 1.)))[axis]


@dataclass(frozen=True)
class Pose:
    p: Vec
    r: Mat


def compose(a: Pose, b: Pose) -> Pose:
    return Pose(add(a.p, vec(a.r, b.p)), mul(a.r, b.r))


def inverse(a: Pose) -> Pose:
    rt = transpose(a.r)
    return Pose(scale(vec(rt, a.p), -1), rt)


def error(a: Pose, b: Pose):
    r = mul(a.r, transpose(b.r))
    c = (sum(r[i][i] for i in range(3))-1)/2
    return (norm(sub(a.p, b.p)), acos(max(-1., min(1., c))))


@dataclass(frozen=True)
class Epoch:
    runtime: str
    universe: int
    origin: int
    writer: str
    reference: str
    hand: str


@dataclass(frozen=True)
class Observation:
    epoch: Epoch
    capture: int
    qpc_ns: int
    space: str
    source: str
    pose: Pose


@dataclass(frozen=True)
class Pair:
    writer: Observation
    observed: Observation


@dataclass(frozen=True)
class Registration:
    epoch: Epoch
    writer_to_standing: Pose
    fit_max: tuple[float, float]
    independent_max: tuple[float, float]

    def project(self, pose: Pose, epoch: Epoch) -> Pose:
        if epoch != self.epoch:
            raise ValueError("basis expired")
        return compose(self.writer_to_standing, pose)



MAX_PAIR_NS = 2_000_000  # Synthetic verification budget, not a sensor claim.
POS_BUDGET_M = .002
ROT_BUDGET_RAD = .005


def valid_pose(pose: Pose) -> bool:
    p, r = pose.p, pose.r
    if len(p) != 3 or len(r) != 3 or any(len(row) != 3 for row in r):
        return False
    if not all(isfinite(x) and abs(x) <= 64 for v in (p, *r) for x in v):
        return False
    return (all(abs(dot(a, b) - (i == j)) < 1.e-6
                for i, a in enumerate(r) for j, b in enumerate(r))
            and abs(dot(cross(r[0], r[1]), r[2])-1.) < 1.e-6)


def pairs_for(epoch: Epoch, fit: list[Pair], blind: list[Pair]):
    if (not epoch.runtime or epoch.universe <= 0 or epoch.origin <= 0
            or not epoch.writer or not epoch.reference or epoch.hand not in ("left", "right")):
        raise ValueError("unqualified binding")
    if not 3 <= len(fit) <= 64 or not 2 <= len(blind) <= 64:
        raise ValueError("independent fit and holdout sets are required")
    prev_capture = prev_a = prev_b = 0
    for pair in (*fit, *blind):
        a, b = pair.writer, pair.observed
        if a.epoch != epoch or b.epoch != epoch:
            raise ValueError("writer/Standing binding changed")
        if ((a.space, a.source, b.space, b.source) !=
                ("writer", "authenticated_write_echo", "standing", "independent_same_reference_observer")):
            raise ValueError("expected independent echo of this exact writer reference")
        if (a.capture != b.capture or a.capture <= prev_capture or a.qpc_ns <= prev_a or b.qpc_ns <= prev_b
                or abs(a.qpc_ns-b.qpc_ns) > MAX_PAIR_NS):
            raise ValueError("missing, reordered, duplicate or unpaired capture")
        if not valid_pose(a.pose) or not valid_pose(b.pose):
            raise ValueError("reflecting, nonrigid or nonfinite observation")
        prev_capture, prev_a, prev_b = a.capture, a.qpc_ns, b.qpc_ns


def mean(vectors):
    vectors = list(vectors)
    return tuple(sum(axis) / len(vectors) for axis in zip(*vectors))


def unit(v):
    size = norm(v)
    if size < 1.e-6:
        raise ValueError("inconsistent orientation witnesses")
    return scale(v, 1/size)


def maximum_residual(transform: Pose, pairs, label):
    values = [error(compose(transform, p.writer.pose), p.observed.pose) for p in pairs]
    maxima = tuple(max(values_col) for values_col in zip(*values))
    if maxima[0] > POS_BUDGET_M or maxima[1] > ROT_BUDGET_RAD:
        raise ValueError(f"{label} registration residual exceeds the demonstration budget")
    return maxima


def register(epoch: Epoch, fit: list[Pair], blind: list[Pair]) -> Registration:
    """Fit once against paired writer/Standing witnesses. Never tune on blind."""
    pairs_for(epoch, fit, blind)
    anchor = fit[0].writer.pose
    displacements = [sub(p.writer.pose.p, anchor.p) for p in fit[1:]]
    if (max(norm(cross(a, b)) for a in displacements for b in displacements) <= .015
            or max(error(p.writer.pose, anchor)[1] for p in fit) <= .12):
        raise ValueError("reference did not span independent positions and orientations")

    # Each pair supplies the same R_standing<-writer. Do not mix opposite axes,
    # average unrelated serials, or treat a same-universe HMD transform as this R.
    candidates = [mul(p.observed.pose.r, transpose(p.writer.pose.r)) for p in fit]
    cols = list(map(transpose, candidates))
    c0 = unit(mean(c[0] for c in cols))
    c1_guess = mean(c[1] for c in cols)
    c1 = unit(sub(c1_guess, scale(c0, dot(c0, c1_guess))))
    r = transpose((c0, c1, cross(c0, c1)))
    offset = mean(sub(p.observed.pose.p, vec(r, p.writer.pose.p)) for p in fit)
    transform = Pose(offset, r)
    return Registration(epoch, transform, maximum_residual(transform, fit, "fit"),
                        maximum_residual(transform, blind, "independent holdout"))


@dataclass(frozen=True)
class SensorIdentity:
    serial: str
    hardware_id: str


@dataclass(frozen=True)
class UpperArmReference:
    sensor: SensorIdentity
    tracked: Observation
    reference_to_upper_arm: Pose


def score_arm(registration: Registration, model: Observation, reference: UpperArmReference,
              model_inputs: list[SensorIdentity]) -> tuple[float, float]:
    """Score only against a separate optical reference; never re-fit the transform."""
    sensor = reference.sensor
    inputs = tuple(model_inputs)
    if not inputs or any(not s.serial.strip() or not s.hardware_id.strip() for s in (*inputs, sensor)):
        raise ValueError("unverified input/reference identity")
    serial, hardware = sensor.serial.strip().casefold(), sensor.hardware_id.strip().casefold()
    if serial == registration.epoch.reference.strip().casefold():
        raise ValueError("virtual writer echo is not an anatomical reference")
    if any(s.serial.strip().casefold() == serial or s.hardware_id.strip().casefold() == hardware
           for s in inputs):
        raise ValueError("reference is also an estimator input")

    b = reference.tracked
    if (model.epoch != registration.epoch or b.epoch != registration.epoch
            or (model.space, model.source, b.space, b.source) !=
            ("writer", "model_upper_arm", "standing", "independent_upper_arm_optical")):
        raise ValueError("unqualified model/reference binding")
    if (model.capture <= 0 or model.capture != b.capture or min(model.qpc_ns, b.qpc_ns) <= 0
            or abs(model.qpc_ns-b.qpc_ns) > MAX_PAIR_NS):
        raise ValueError("model and optical truth do not describe the same capture")
    if not all(map(valid_pose, (model.pose, b.pose, reference.reference_to_upper_arm))):
        raise ValueError("invalid measured rigid reference or mount relation")

    return error(registration.project(model.pose, model.epoch),
                 compose(b.pose, reference.reference_to_upper_arm))
