//! Guarded segmentation for *terminal* scalar-drift rejects only.
//! The start, independent end rests and later shared fit are unchanged.
//! Measure every omitted pair against the final pose; a later cutoff may
//! not be tried if the first physically neutral prefix does not validate.
use super::*;

pub(super) fn qualify(
    motion: &[Sample],
    n: usize,
    pre: Rest,
    post: Rest,
    deg: f64,
    detail: &mut Check,
) -> Result<usize, TailResult> {
    use crate::arm::calibration::{MAX_ARC, MIN_ARC};
    use TailResult::*;
    if n != 10
        || !motion.len().is_multiple_of(n)
        || !(MIN_ARC..=MAX_ARC).contains(&deg)
        || motion.iter().any(|r| r.paused)
    {
        return Err(NoPlateau);
    }

    // Work back to the last gyro-active batch. 'away' is a locator,
    // never a certificate and never grounds for skipping an inner pause.
    let mut cut = motion.len();
    let mut integrated = [0.; 3];
    let mut excursion = 0_f64;
    let mut peak_rate = 0_f64;
    let mut span = 0.;
    for b in motion.chunks_exact(n).rev() {
        if away(b, post) {
            break;
        }
        for p in b.iter().rev() {
            let v = sub(signed(p.gyro).ok_or(NoPlateau)?, post.b);
            peak_rate = peak_rate.max(norm(v));
            integrated = add(integrated, mul(v, p.dt()));
            excursion = excursion.max(norm(integrated));
            span += p.dt();
        }
        cut -= n;
    }
    let (active, tail) = motion.split_at(cut);
    *detail = Check::window(tail, n);
    if active.is_empty() || detail.ms < 500 || tail.len() < 50 {
        return Err(NoPlateau);
    }
    let bias = mul(add(pre.b, post.b), 0.5);
    let mut raw = [0.; 3];
    let mut support = 0.;
    let mut duration = 0.;
    for p in active {
        let v = signed(p.gyro).ok_or(NoPlateau)?;
        raw = add(raw, mul(sub(v, bias), p.dt()));
        support += norm(sub(v, pre.b)) * p.dt();
        duration += p.dt();
    }
    let axis = unit(raw).ok_or(NoPlateau)?;
    let delta = sub(post.b, pre.b);
    let angle = deg.to_radians();
    let gain = angle / norm(raw);
    let baseline = norm(raw).min(support);
    if baseline < 1e-8 || !gain.is_finite() {
        return Err(NoPlateau);
    }
    // Keep the 1% ceiling on the SMALLER of support and signed motion.
    // Charge possible endpoint-bias error over the whole active sweep,
    // off-axis bias over the full interval (yaw can leave g unchanged),
    // and twice the largest suffix integral to bound any subinterval,
    // including a spin which subsequently returns to its starting pose.
    let bias_error = 0.5 * norm(delta) * duration;
    let transverse = norm(cross(axis, delta)) * (span + duration);
    let uncertainty = bias_error + transverse + 2. * excursion;
    let pct = |cost: f64| Some(Criterion::Percent(100. * cost / baseline, 1.));
    *detail = Check {
        pairs: active.len() as u32,
        ms: (duration * 1000.).round() as u32,
        metric: pct(uncertainty),
    };
    if transverse > 0.01 * baseline {
        return Err(Spin);
    }
    if uncertainty >= 0.01 * baseline {
        return Err(Budget);
    }
    if peak_rate * gain > 0.05 {
        *detail = Check::window(tail, n);
        detail.metric = Some(Criterion::Rate(peak_rate * gain, 0.05));
        return Err(Spin);
    }
    // A perpendicular accelerometer deflection can be vibration rather
    // than rotation. Reject any large excursion, and force EACH overlapping
    // full 0.5 s window to agree in magnitude as well as direction. Use
    // both clocks, align to whole batches, and require complete coverage.
    let g = norm(post.a);
    if g <= 0. {
        return Err(Gravity);
    }
    let mut covered = 0;
    let mut worst = 0_f64;
    for start in (0..tail.len()).step_by(n) {
        let mut sum = [0.; 3];
        let (mut ma, mut mg) = (0, 0);
        for (i, b) in tail[start..].chunks_exact(n).enumerate() {
            if i > 0 {
                ma += u32::from(b[0].a_ms);
                mg += u32::from(b[0].g_ms);
            }
            if i == 0 {
                for p in b {
                    let residual = norm(sub(signed(p.acc).ok_or(Gravity)?, post.a)) / g;
                    if residual > 0.06 {
                        *detail = Check::window(tail, n);
                        detail.metric = Some(Criterion::Percent(100. * residual, 6.));
                        return Err(Gravity);
                    }
                }
            }
            sum = add(sum, average(b).ok_or(Gravity)?);
            if (i + 1) * n >= 50 && ma >= 500 && mg >= 500 {
                let mean = mul(sum, 1. / (i + 1) as f64);
                let angle = separation(mean, post.a).ok_or(Gravity)?.to_radians();
                let residual = norm(sub(mean, post.a)) / g;
                worst = worst.max(angle).max(residual.min(1.).asin());
                covered = start + (i + 1) * n;
                break;
            }
        }
    }
    if covered != tail.len() {
        return Err(NoPlateau);
    }
    let cost = uncertainty + worst / gain;
    detail.metric = pct(cost);
    if !cost.is_finite() || cost > 0.01 * baseline {
        return Err(Gravity);
    }
    Ok(cut)
}
