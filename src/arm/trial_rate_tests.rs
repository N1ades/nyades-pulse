//! Quantized synthetic signals, not recordings. Stationary radial force
//! alone cannot tell a single transient from rotation around gravity.
use super::*;
const MAIN: i64 = 34;
const UNITS: f64 = 16.02;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stress {
    Isolated,
    Small,
    LongYaw,
    SparseYaw,
    Tremor,
    CarryOver,
    Quiet,
    Rapid,
    Drifting,
    Double,
    SpunBack,
    Spike,
    Slipped,
    Rumble,
    ControlError,
}
pub(crate) fn burst(t: Instant, i: u64, k: i64, step: usize, mode: Stress) -> Vec<Pair> {
    variant(t, i, k, step, mode, UNITS, 0, false)
}
fn variant(
    t: Instant,
    i: u64,
    k: i64,
    step: usize,
    mode: Stress,
    scale: f64,
    phase: i64,
    minus: bool,
) -> Vec<Pair> {
    let delta = if mode == Stress::CarryOver {
        14.66667
    } else {
        0.
    };
    let mut batch = drift::signal(t, i, k, MAIN, 0, step, scale, delta, drift::Form::Static);
    let at = k - MAIN;
    let axis = 2 - step;
    let d = [80_f64, 75., 86.][step].to_radians();
    let g = match step {
        0 => [d.cos(), -d.sin(), 0.],
        1 => [d.cos(), 0., d.sin()],
        _ => [0., -d.cos(), d.sin()],
    };
    let sign = if minus { -1 } else { 1 };
    for (j, p) in batch.iter_mut().enumerate() {
        if k >= 0 && k < MAIN && mode == Stress::ControlError {
            p.gyro[axis] = ((p.gyro[axis] as f64) * 1.12).round() as i16;
        }
        if k >= 9 && k < 16 && mode == Stress::Slipped {
            p.acc[0] += 300;
        }
        if at < 0 {
            continue;
        }
        let n = at * 10 + j as i64;
        let pos = (n + 60 - phase) % 60;
        let large = matches!(
            mode,
            Stress::Isolated | Stress::SparseYaw | Stress::ControlError | Stress::Slipped
        );
        let omega = if large { 0.093114_f64 } else { 0.052629_f64 };
        let peak = (omega.to_degrees() * scale * 60. / 59.).round() as i16;
        let dir = if (n + 60 - phase) / 60 % 2 == 0 {
            1
        } else {
            -1
        };
        if mode == Stress::CarryOver {
            p.gyro[axis] += 15;
            if j == 3 && (at == 0 || at == 10) {
                p.gyro[axis] += 50;
            }
            continue;
        }
        let yaw = match mode {
            Stress::SparseYaw => 0.012,
            Stress::LongYaw => 0.052629,
            Stress::SpunBack => {
                if n % 60 < 30 {
                    0.052629
                } else {
                    -0.052629
                }
            }
            _ => 0_f64,
        };
        for m in 0..3 {
            p.gyro[m] += (yaw.to_degrees() * scale * g[m]).round() as i16;
        }
        let rate = match mode {
            Stress::Isolated
            | Stress::Small
            | Stress::SparseYaw
            | Stress::ControlError
            | Stress::Slipped
                if pos == 3 =>
            {
                peak * dir
            }
            Stress::Drifting if pos == 3 => peak * dir + 4,
            Stress::Drifting => 4,
            Stress::Tremor if pos < 20 => peak,
            Stress::Tremor if pos < 40 => -peak,
            Stress::Rapid if pos < 40 => {
                if j % 2 == 0 {
                    peak
                } else {
                    -peak
                }
            }
            Stress::Double if pos == 3 || pos == 4 => peak * dir,
            Stress::Spike if pos == 3 => 3 * peak * dir,
            Stress::Rumble if pos == 12 || pos == 43 => peak * dir,
            _ => 0,
        };
        p.gyro[axis] += rate * sign;
    }
    batch
}
#[test]
fn fresh_noise_after_an_intervening_drift_must_not_reuse_the_old_witness() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    let mut phases = vec![];
    for k in -10i64..=MAIN + 10 {
        let rows = variant(t, (k + 10) as u64, k, 0, Stress::CarryOver, 16., 0, false);
        c.ingest(rows[0].received, &rows).unwrap();
        let p = c.progress();
        if k >= MAIN {
            if phases.last() != Some(&p.gate) {
                phases.push(p.gate);
            }
            if k >= MAIN + 6 {
                println!("+{} {:?} {:?} {:?}", k - MAIN, c.cue().1, p.gate, p.check);
            }
        }
    }
    let p = c.progress();
    assert!(
        phases.ends_with(&[RestGate::Noise, RestGate::Drift, RestGate::Noise]),
        "{phases:?}"
    );
    assert_eq!(p.check.pairs, 100);
    assert_eq!(p.check.ms, 914);
    assert!(
        p.rates
            .is_some_and(|r| r.rms > 0. && r.max_events > 0 && r.excursion_deg > 0.)
    );
    assert_eq!(c.cue().0, 0);
    assert_eq!(
        c.cue().1,
        Phase::Hold,
        "a new hold, not a second disjoint failure: {:?}",
        p.check
    );
}
fn one_case(
    mode: Stress,
    scale: f64,
    phase: i64,
    minus: bool,
    target: usize,
) -> Result<f64, String> {
    let t = Instant::now();
    let mut i = 0u64;
    let mut adaptive = false;
    let mut c = Capture::new((7, 8));
    for step in 0..3 {
        let current = if step == target { mode } else { Stress::Quiet };
        for k in -12..70 {
            let rows = variant(t, i, k, step, current, scale, phase, minus);
            i += 1;
            let result = c.ingest(rows[0].received, &rows).unwrap();
            adaptive |= c
                .timing()
                .fallback
                .is_some_and(|r| r.outcome == TailResult::Sparse);
            if let Some(report) = result {
                if !matches!(mode, Stress::Small | Stress::Isolated | Stress::Quiet) {
                    // Two classes rounded below the cutoff in the unchanged
                    // centered-peak path on rc.25 as well. Require NO
                    // relaxation and an independently tight angular check.
                    assert!(!adaptive, "new adaptive pass on {mode:?}");
                    assert!(report.max_error < 1., "{mode:?} {}", report.max_error);
                }
                return Ok(
                    100. * (report.fit.gyro_scale() * scale * 180. / std::f64::consts::PI - 1.)
                );
            }
            if c.cue().0 > step {
                break;
            }
            if c.cue().1 == Phase::Retry {
                break;
            }
        }
        if c.cue().0 <= step {
            let p = c.progress();
            return Err(format!(
                "step {step} {:?} {:?} {:?} {:?}",
                c.cue().1,
                p.issue,
                p.gate,
                p.check
            ));
        }
    }
    panic!("lost report");
}
#[test]
fn isolated_events_allow_a_full_fit_without_raising_the_rate_bound() {
    for mode in [Stress::Small, Stress::Isolated] {
        let result = one_case(mode, UNITS, 0, false, 0);
        println!("{mode:?} {result:?}");
        assert!(
            matches!(result,Ok(error) if error.abs()<1.),
            "{mode:?} {result:?}"
        );
    }
}
#[test]
fn repeated_oscillation_yaw_or_contamination_is_not_a_quiet_plateau() {
    for mode in [
        Stress::Tremor,
        Stress::Rapid,
        Stress::Drifting,
        Stress::Spike,
        Stress::Double,
        Stress::SpunBack,
        Stress::LongYaw,
        Stress::SparseYaw,
        Stress::Rumble,
        Stress::Slipped,
        Stress::ControlError,
    ] {
        let result = one_case(mode, UNITS, 0, false, 0);
        println!("{mode:?} {result:?}");
        assert!(result.is_err(), "{mode:?} {result:?}");
    }
}

#[test]
fn independent_axes_do_not_trade_repeatability_for_yaw_or_bad_scale() {
    let mut positives = 0;
    let mut accepted = 0;
    let mut invalid = 0;
    let mut baseline_accepted = 0;
    let mut worst = 0_f64;
    let mut misses = Vec::new();
    for step in 0..3 {
        for units in [5., 16.02, 33.] {
            for phase in [0, 17, 32, 55] {
                for minus in [false, true] {
                    for mode in [Stress::Small, Stress::Isolated] {
                        positives += 1;
                        match one_case(mode, units, phase, minus, step) {
                            Ok(error) => {
                                accepted += 1;
                                worst = worst.max(error.abs());
                            }
                            Err(why) => {
                                misses.push(format!(
                                    "s={step} scale={units} ph={phase} {minus} {mode:?} {why}"
                                ));
                            }
                        }
                    }
                    for mode in [
                        Stress::LongYaw,
                        Stress::SparseYaw,
                        Stress::Tremor,
                        Stress::Rapid,
                        Stress::Double,
                        Stress::Spike,
                        Stress::Rumble,
                        Stress::SpunBack,
                        Stress::Drifting,
                        Stress::Slipped,
                        Stress::ControlError,
                    ] {
                        invalid += 1;
                        let r = one_case(mode, units, phase, minus, step);
                        if let Ok(error) = r {
                            assert!(
                                matches!(mode, Stress::Double | Stress::Drifting)
                                    && error.abs() < 1.
                            );
                            baseline_accepted += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "full-fits={accepted}/{positives} worst_scale_pct={worst:.6} adaptive invalid=0/{invalid} unchanged_baseline={baseline_accepted}"
    );
    for m in misses.iter().take(6) {
        println!("{m}");
    }
    assert!(worst < 1.);
    // Exact rc.25 accepted one of the positives, and the same
    // four borderline centered-rate trials. One marginal centered
    // window still fails the standard fitted peak guard.
    assert_eq!(baseline_accepted, 4);
    assert_eq!((accepted, positives, invalid), (143, 144, 792));
}

#[test]
fn crossing_499_to_501_ms_keeps_the_entire_second_plateau() {
    let mut c = Capture::new((7, 8));
    let t = Instant::now();
    for k in -12i64..60 {
        let i = (k + 12) as u64;
        let mut b = burst(t, i, k, 0, Stress::Isolated);
        if k >= 34 {
            let ms = 4669 + (k - 34) as u64 * 100;
            for p in &mut b {
                p.tick = 3000 + ms;
                p.gyro_tick = 6000 + ms;
                p.utc_ms = 1_800_000_000_000 + ms;
                p.gyro_utc_ms = p.utc_ms - u64::from(k == 44);
                p.received = t + Duration::from_millis(ms);
            }
        }
        let at = b[0].received;
        c.ingest(at, &b).unwrap();
        if k == 44 {
            assert_eq!(c.progress().check.pairs, 70);
            assert_eq!(c.cue().1, Phase::Hold);
        }
        if let Some(item) = c.timing().fallback {
            assert_eq!(item.outcome, TailResult::Sparse);
            assert_eq!(item.reduced.pairs, 130);
            assert_eq!(c.cue().0, 1);
            return;
        }
    }
    panic!("longer second window was never checked");
}

#[test]
fn no_rate_join_across_a_fault() {
    for fault in 0..5 {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        for k in -12i64..=42 {
            let mut rows = burst(t, (k + 12) as u64, k, 0, Stress::Isolated);
            if k == 42 {
                assert_eq!(c.cue().0, 0);
                assert_eq!(c.progress().gate, RestGate::Noise);
                match fault {
                    0 => rows[1].sequence += 1,
                    1 => rows[1].sequence -= 1,
                    2 => rows.iter_mut().for_each(|p| p.gyro_utc_ms += 2),
                    3 => rows.iter_mut().for_each(|p| p.stream += 1),
                    4 => {
                        rows.pop();
                    }
                    _ => unreachable!(),
                }
                assert!(c.ingest(rows[0].received, &rows).is_err(), "fault={fault}");
                assert!(c.0.is_none());
                assert!(c.timing().fallback.is_none());
                break;
            }
            assert!(c.ingest(rows[0].received, &rows).unwrap().is_none());
        }
    }
}
