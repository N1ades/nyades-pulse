//! Diagnostic endpoints. The V1 transport and temporal history remain raw-only.
//! Never infer an anatomical offset from a device pose or a controller name.
use super::*;

/// A controller-relative drawing, not a landmark. Kept distinct by construction.
#[derive(Clone, Copy)]
struct ControllerOrigin(V);
/// A checked model-space bone placed by its own action pose; never measured anatomy.
#[derive(Clone, Copy)]
struct EstimatedWrist(V);
#[derive(Clone, Copy)]
enum End {
    Raw(ControllerOrigin),
    Wrist(EstimatedWrist),
}
impl End {
    fn circle(self, shoulder: V) -> Option<Circle> {
        // Drawing conventions, not fitted link lengths. 26 cm is the independent
        // forearm length used by the dashboard teaching mannequin. The previous
        // 33 cm lower link includes a hand/controller proxy and stays raw-only.
        match self {
            Self::Raw(ControllerOrigin(v)) => Circle::from_points(shoulder, v, ARM, LOWER),
            Self::Wrist(EstimatedWrist(v)) => Circle::from_points(shoulder, v, ARM, 0.26),
        }
    }
}

pub(super) fn raw_circle(shoulder: V, p: Pose) -> Option<Circle> {
    End::Raw(ControllerOrigin(p.hand)).circle(shoulder)
}
#[derive(Clone, Copy)]
pub(crate) struct WristEvidence {
    pub(crate) epoch: u64,
    pub(crate) origin: u64,
    pub(crate) index: u32,
    pub(crate) side: u32,
    pub(crate) level: u32,
    pub(crate) age_ms: u32,
    pub(crate) position: V,
}

/// Kept separate from Preview/Diagnostic. It is impossible to push a wrist
/// through this function into the old controller-based watch, belt or IPC model.
pub(crate) fn wrist_preview(
    now: Instant,
    p: Pose,
    left: bool,
    evidence: WristEvidence,
) -> Option<(V, V)> {
    if !usable(now, p)
        || evidence.epoch != p.epoch
        || evidence.origin == 0
        || !(1..64).contains(&evidence.index)
        || evidence.side != u32::from(!left)
        || !matches!(evidence.level, 1 | 2)
        || Duration::from_millis(u64::from(evidence.age_ms)) > POSE_AGE
        || !evidence.position.iter().all(|v| v.is_finite())
        || len(evidence.position) < 1e-6
        || len(sub(evidence.position, p.hand)) > 0.30
    {
        return None;
    }
    // A broad co-location check only. No fixed translation is applied.
    let (dir, shoulder) = neutral_shoulder(p, left)?;
    let circle = End::Wrist(EstimatedWrist(evidence.position)).circle(shoulder)?;
    Some((shoulder, circle.prior(dir)?))
}
