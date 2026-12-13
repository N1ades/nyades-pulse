//! No recordings. Every sample comes from a differentiable support path;
//! the rate is its signed discrete derivative in a different sensor basis.
use super::*;
#[test]
fn resting_noise_never_alias_two_alternating_support_directions() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for k in 0..100 {
        let mut b = paced(t, k, 0, -1, 10, 90.);
        for p in &mut b {
            p.acc = if k % 2 == 0 {
                [200, 0, 4096]
            } else {
                [0, 0, 4096]
            };
        }
        assert!(c.ingest(b[0].received, &b).unwrap().is_none());
        assert_eq!(c.cue().1, Phase::Prepare, "alias at {k}");
    }
}

const SPAN: i64 = 34;
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Stress {
    Quiet,
    Quantized,
    Sway,
    SlowSway,
    Shift,
    PreWait,
    Yaw,
    Jolt,
    BalancedJolt,
    Slipped,
    Warped,
}
pub(crate) fn sweep(
    t: Instant,
    i: u64,
    k: i64,
    step: usize,
    units: f64,
    stress: Stress,
) -> Vec<Pair> {
    let mut batch = make(t, i, 0);
    let elapsed = |n: u64| (n * 1015) / 10;
    let ms = elapsed(i);
    let dt = if i == 0 {
        0.01015
    } else {
        (ms - elapsed(i - 1)) as f64 / 10000.
    };
    let axis = 2 - step;
    let a = if step == 2 {
        [0., 0., -1.]
    } else {
        [0., 1., 0.]
    };
    let towards = if step == 0 {
        [0., 0., -1.]
    } else {
        [1., 0., 0.]
    };
    let degrees = [93.04, 79., 85.][step];
    let span = SPAN as f64 * 10.;
    for (j, p) in batch.iter_mut().enumerate() {
        let q = (10 * k + j as i64) as f64;
        let pos = |n: f64| {
            let frac = (n / span).clamp(0., 1.);
            let mut ang = degrees * frac.powi(3) * (10. + frac * (-15. + 6. * frac));
            let over = ((n - span) * 0.01015).max(0.);
            let tau = std::f64::consts::TAU;
            if matches!(stress, Stress::Sway | Stress::SlowSway | Stress::PreWait) {
                let (radius, hz) = match stress {
                    Stress::Sway => (0.078, 3.2),
                    Stress::PreWait => (0.068, 1.3),
                    _ => (0.34, 0.57),
                };
                let time = if stress == Stress::PreWait {
                    n * 0.01015
                } else {
                    over
                };
                ang += radius * (tau * hz * time).sin();
            }
            ang
        };
        let direction = pos(q + 0.5).to_radians();
        let signal = (pos(q + 1.) - pos(q)) / dt;
        let (s, c) = direction.sin_cos();
        // One-bit dither on a one-g vector plus finite resolution.
        p.acc = std::array::from_fn(|m| {
            (1024. * (a[m] * c + towards[m] * s)).round() as i16
                + ((73 * i + 77 * j as u64 + 81 * m as u64) % 3) as i16
                - 1
        });
        p.gyro = [4, -3, 7];
        p.gyro[axis] += (units
            * signal
            * (if stress == Stress::Warped && step == 2 {
                1.16
            } else {
                1.
            }))
        .round() as i16;
        if stress == Stress::Quantized && k >= SPAN && (k - SPAN) % 6 == 0 && j == 4 {
            p.gyro[axis] += 2;
        }
        if stress == Stress::Shift && k >= SPAN {
            p.gyro[axis] += (units * 1.6).round() as i16;
        }
        if stress == Stress::Yaw && k >= SPAN {
            p.gyro[(axis + 1) % 3] += (units * 7.).round() as i16;
        }
        if stress == Stress::BalancedJolt && k >= SPAN && (j == 4 || j == 5) {
            p.gyro[axis] += if j == 4 {
                (units * 30.).round() as i16
            } else {
                -(units * 30.).round() as i16
            };
        }
        if stress == Stress::Jolt && k >= SPAN && j == 4 {
            p.gyro[axis] += (units * 30.).round() as i16;
        }
        if stress == Stress::Slipped && (10..24).contains(&k) {
            p.acc[0] += 250;
        }
        p.utc_ms = 1_800_000_000_000 + ms;
        p.gyro_utc_ms = p.utc_ms + u64::from(i % 10 == 3);
        p.tick = 3000 + ms;
        p.gyro_tick = 6000 + ms;
        p.received = t + Duration::from_millis(ms);
    }
    batch
}
fn replay(stress: Stress, units: f64) -> (usize, Option<Report>, String) {
    let mut r = Run::new();
    let mut entered = [false; 12];
    for step in 0..3 {
        for k in (if stress == Stress::PreWait { -110 } else { -18 })..SPAN + 32 {
            let batch = sweep(r.t, r.i, k, step, units, stress);
            r.i += 1;
            let fit = r.c.ingest(batch[0].received, &batch).unwrap();
            let p = r.c.progress();
            entered[p.gate as usize] = true;
            if let Some(report) = fit {
                return (3, Some(report), String::new());
            }
            if r.c.cue().0 > step {
                break;
            }
        }
        if r.c.cue().0 <= step {
            return (
                step,
                None,
                format!("{:?} {:?} {entered:?}", r.c.cue(), r.c.progress()),
            );
        }
    }
    (2, None, String::new())
}
#[test]
fn resting_noise_real_motion_support_and_independent_control() {
    let mut failed = Vec::new();
    for units in [5., 16., 33.] {
        for mode in [
            Stress::Quiet,
            Stress::Quantized,
            Stress::Sway,
            Stress::SlowSway,
            Stress::PreWait,
        ] {
            let (n, fit, why) = replay(mode, units);
            if let Some(report) = fit {
                let gain_error =
                    (report.fit.gyro_scale() * units * 180. / std::f64::consts::PI - 1.).abs();
                assert!(gain_error < 0.02, "{mode:?} {units}: {gain_error}");
                assert!(report.max_error < 2.);
            } else {
                failed.push((mode, units, n, why))
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
#[test]
fn resting_noise_no_pass_for_shift_spin_spikes_linear_force_or_bad_holdout() {
    for units in [5., 16., 33.] {
        for mode in [
            Stress::Shift,
            Stress::Yaw,
            Stress::Jolt,
            Stress::BalancedJolt,
            Stress::Slipped,
            Stress::Warped,
        ] {
            let (n, fit, why) = replay(mode, units);
            assert!(fit.is_none(), "{mode:?}/{units}");
            assert_eq!(
                n,
                if mode == Stress::Warped { 2 } else { 0 },
                "{mode:?}/{units}: {why}"
            );
        }
    }
}

#[test]
fn resting_noise_large_window_sweeps_are_not_a_rest() {
    // Smooth synthetic motion with only the magnitude of the observed
    // rejected windows, not a reconstruction of any actual wrist data.
    for sweep_deg in [7.328_f64, 11.647] {
        let mut c = Capture::new((7, 8));
        let t = Instant::now();
        for i in 0..34 {
            let mut rows = sweep(t, i, -1, 0, 16., Stress::Quiet);
            let (s, k) = (sweep_deg * i as f64 / 5.).to_radians().sin_cos();
            for p in &mut rows {
                p.acc = [(1024. * s).round() as i16, (1024. * k).round() as i16, 0];
            }
            assert!(c.ingest(rows[0].received, &rows).unwrap().is_none());
            assert_eq!(c.cue().1, Phase::Prepare);
            if i >= 6 {
                assert_eq!(c.progress().gate, RestGate::Tilt);
            }
        }
    }
}
