//! Independent, invented motion exercised through the real receive and segment path.
//! No trace from a person or device. The device profile is never read or saved.
use super::*;
use crate::arm::calibration::{axis_angle, rotate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Clean,
    Hand,
    Cup,
    Twist,
    Yaw,
    WrongSign,
    Impulse,
    Translation,
    Stuck,
    Warn,
    Snap,
    Timing,
    Gain,
}

fn hand_chunk(
    r: &Run,
    step: usize,
    phase: i64,
    span: usize,
    end_deg: f64,
    mode: Motion,
) -> Vec<Pair> {
    let i = r.i;
    let mut b = make(r.t, i, 0);
    // Matches the approximately 100 ms / ten samples timing profile, without
    // assuming individual timestamps from the real watch.
    let ms = i * 1015 / 10;
    let skew = u64::from(i % 10 == 1);
    let elapsed = (ms - i.saturating_sub(1) * 1015 / 10).max(1) as f64 / 1000.;
    let per = elapsed / 10.;
    let jitter = match i % 10 {
        1 => 42,
        2 => 45,
        3 => 2,
        _ => 0,
    };
    let (a, toward) = match step {
        0 => ([0., 1., 0.], [0., 0., -1.]),
        1 => ([0., 1., 0.], [1., 0., 0.]),
        _ => ([0., 0., -1.], [1., 0., 0.]),
    };
    let mut axis = cross(toward, a);
    if mode == Motion::Twist {
        axis = unit(add(axis, mul(a, 0.65))).unwrap();
    }
    if mode == Motion::Yaw {
        axis = a;
    }
    let discretize = |t: f64| {
        let p = (t / (span * 10) as f64).clamp(0., 1.);
        let progress = if mode == Motion::Cup {
            p * p * p * (10. + p * (-15. + 6. * p))
        } else if mode == Motion::Snap {
            ((t - 9.) / 12.).clamp(0., 1.)
        } else if mode == Motion::Clean {
            p
        } else {
            p - 0.8 * (p * std::f64::consts::TAU).sin() / std::f64::consts::TAU
        };
        progress * end_deg.to_radians()
    };
    for (j, p) in b.iter_mut().enumerate() {
        p.utc_ms = 1_800_000_000_000 + ms - skew;
        p.gyro_utc_ms = 1_800_000_000_000 + ms;
        p.tick = 3000 + ms - skew;
        p.gyro_tick = 5000 + ms;
        p.received = r.t + Duration::from_millis(ms + jitter);
        let sample = (phase * 10 + j as i64) as f64;
        let delta = discretize(sample + 1.) - discretize(sample);
        let theta = discretize(sample + 0.5);
        let active = delta > 0.;
        let mut acc = mul(rotate(axis_angle(axis, -theta).unwrap(), a), 1024.);
        let mut speed = delta / per;
        if active {
            match mode {
                Motion::Impulse if phase as usize == span / 2 => acc = mul(acc, 1.42),
                Motion::Translation
                    if phase as usize >= span / 3 && (phase as usize) < 2 * span / 3 =>
                {
                    acc = add(acc, mul(axis, 280.))
                }
                Motion::Stuck => acc = mul(a, 1024.),
                Motion::WrongSign => speed = -speed,
                Motion::Warn if phase as usize == span / 2 => speed = -speed,
                Motion::Timing => {
                    speed *= if (phase as usize) < span / 2 {
                        0.12
                    } else {
                        1.88
                    }
                }
                Motion::Gain => speed *= 1.24,
                _ => (),
            }
        }
        let noise = |k: u64| {
            if matches!(mode, Motion::Hand | Motion::Cup) {
                ((i * 73 + j as u64 * 157 + k * 587) % 5) as f64 - 2.
            } else {
                0.
            }
        };
        p.acc = std::array::from_fn(|k| (acc[k] + noise(k as u64)).round() as i16);
        let scaled = mul(axis, speed * 3000. / std::f64::consts::FRAC_PI_2);
        // Keep the true, asymmetric sensor basis independent of gravity.
        p.gyro = std::array::from_fn(|k| {
            ([4., -3., 7.][k] + scaled[(k + 1) % 3] + noise(k as u64 + 1)).round() as i16
        });
    }
    b
}
fn perform(r: &mut Run, step: usize, span: usize, degrees: f64, mode: Motion) -> Option<Report> {
    for k in -15..span as i64 + 13 {
        let v = hand_chunk(r, step, k, span, degrees, mode);
        r.i += 1;
        if let Some(report) =
            r.c.ingest(v[0].received + Duration::from_millis(32), &v)
                .unwrap()
        {
            return Some(report);
        }
    }
    None
}

#[test]
fn natural_realistic_motion_matrix_no_angle_target_or_holdout_leak() {
    let mut accepted = 0;
    for mode in [Motion::Hand, Motion::Clean] {
        for starts in [
            [93.04, 69., 81.],
            [60., 67., 72.],
            [79., 97., 63.],
            [102., 74., 96.],
            [86., 93.1, 90.],
        ] {
            for spans in [[10, 18, 24], [24, 13, 16], [19, 31, 14]] {
                let mut r = Run::new();
                for step in 0..3 {
                    let result = perform(&mut r, step, spans[step], starts[step], mode);
                    let status = r.c.progress();
                    if step != 2 {
                        assert!(result.is_none());
                        assert_eq!(
                            r.c.cue().0,
                            step + 1,
                            "{mode:?} {starts:?} {spans:?} {status:?}"
                        );
                        assert!(
                            (r.c.0.as_ref().unwrap().turns[step]
                                .unwrap()
                                .reference_degrees()
                                - starts[step])
                                .abs()
                                < 0.8
                        );
                    } else {
                        let report = result
                            .unwrap_or_else(|| panic!("{mode:?} {starts:?} {spans:?} {status:?}"));
                        assert!(report.has_case_axes());
                        assert!(
                            (report.fit.gyro_scale() * 3000. / std::f64::consts::FRAC_PI_2 - 1.)
                                .abs()
                                < 0.02
                        );
                        assert!(report.max_error < 2.);
                        accepted += 1;
                    }
                }
            }
        }
    }
    assert_eq!(accepted, 30);
}

#[test]
fn natural_synthetic_yaw_tilt_translation_braking_clock_and_wrong_control_do_not_pass() {
    for mode in [
        Motion::Twist,
        Motion::Yaw,
        Motion::Impulse,
        Motion::Translation,
        Motion::Warn,
        Motion::Stuck,
        Motion::Snap,
        Motion::Timing,
        Motion::WrongSign,
        Motion::Gain,
    ] {
        let mut r = Run::new();
        if matches!(mode, Motion::WrongSign | Motion::Gain) {
            assert!(perform(&mut r, 0, 16, 77., Motion::Clean).is_none());
            assert!(perform(&mut r, 1, 16, 88., Motion::Clean).is_none());
            assert_eq!(r.c.cue().0, 2);
            assert!(
                perform(&mut r, 2, 16, 93.04, mode).is_none(),
                "wrong validation {mode:?}"
            );
        } else {
            assert!(perform(&mut r, 0, 16, 78., mode).is_none());
            assert_eq!(r.c.cue().0, 0, "unsafe {mode:?} {:?}", r.c.progress());
        }
    }
}

#[test]
fn natural_auto_recover_under_observed_or_repeated_axis_after_returning_to_the_start() {
    let mut r = Run::new();
    r.leg(0, 12, 80.);
    assert_eq!(r.c.cue().0, 1);
    let saved = r.c.progress().done[0];
    r.leg(0, 10, 89.);
    assert_eq!(r.c.cue().1, Phase::Retry);
    let remaining = r.c.cue().2;
    for _ in 0..14 {
        r.batch(0, 16, 10, 89.);
    }
    assert_eq!(
        r.c.cue().1,
        Phase::Retry,
        "failed endpoint cannot become start"
    );
    for _ in 0..10 {
        r.batch(1, -1, 10, 69.);
    }
    assert_eq!(r.c.cue().1, Phase::Still);
    assert_eq!(r.c.progress().done[0], saved);
    assert!(
        r.c.cue().2 < remaining,
        "auto reset must not extend radio lifetime"
    );
    assert!(r.leg(1, 10, 70.).is_none());
    assert_eq!(r.c.cue().0, 2);
    assert!(r.leg(2, 13, 74.).unwrap().has_case_axes());
}

#[test]
fn natural_little_nudge_or_return_is_not_a_reference_or_a_new_start_at_its_far_end() {
    for degree in [6., 9., 28.] {
        let mut r = Run::new();
        r.leg(0, 8, degree);
        assert_eq!(r.c.cue().0, 0);
        r.leg(0, 14, 93.05);
        assert_eq!(r.c.cue().0, 1, "{degree}: {:?}", r.c.progress());
    }
}

#[test]
fn natural_cup_sweep_realistic_quintic_easing_and_long_early_acceleration() {
    for span in [28, 30, 37, 42, 45] {
        for deg in [56., 71., 93.04, 107.] {
            let mut r = Run::new();
            for step in 0..3 {
                let got = perform(&mut r, step, span, deg, Motion::Cup);
                if step != 2 {
                    assert_eq!(
                        r.c.cue().0,
                        step + 1,
                        "step {step} {span} {deg} {:?} {:?}",
                        r.c.cue(),
                        r.c.progress()
                    );
                } else {
                    assert!(
                        got.is_some(),
                        "{span} {deg}: {:?} {:?}",
                        r.c.cue(),
                        r.c.progress()
                    );
                }
            }
        }
    }
}

#[test]
fn natural_repeated_small_adjustments_do_not_walk_the_first_ready_reference() {
    let mut r = Run::new();
    for _ in 0..12 {
        r.batch(0, -1, 10, 90.);
    }
    for m in 1..=3 {
        for _ in 0..20 {
            r.batch(0, 20, 10, m as f64 * 9.);
        }
    }
    assert_eq!(r.c.cue().0, 0);
    assert_ne!(r.c.cue().1, Phase::Still);
    for _ in 0..12 {
        r.batch(0, -1, 10, 90.);
    }
    assert_eq!(r.c.cue().1, Phase::Still);
    r.leg(0, 12, 93.04);
    assert_eq!(r.c.cue().0, 1);
}

// rc.21 had independent 6 s integration, 7 s motion and buffer deadlines.
// Use one continuous identity and the real clocks for every rest and resumption.
fn leg_with_pause(
    r: &mut Run,
    step: usize,
    span: usize,
    mid: usize,
    hold: usize,
    target: f64,
    kind: Motion,
) -> Option<Report> {
    fn row_size<T>(_: &[T]) -> usize {
        std::mem::size_of::<T>()
    }
    let mut previous = None;
    for k in -13..(span + hold + 12) as i64 {
        let pausing = (mid as i64..(mid + hold) as i64).contains(&k);
        let phase = if pausing {
            mid as i64 - 1
        } else if k >= (mid + hold) as i64 {
            k - hold as i64
        } else {
            k
        };
        let mut b = hand_chunk(r, step, phase, span, target, kind);
        if pausing {
            let at_rest = hand_chunk(r, step, -1, span, target, kind);
            let held_acc = previous.unwrap();
            for (p, s) in b.iter_mut().zip(at_rest) {
                p.acc = held_acc;
                p.gyro = s.gyro;
            }
        }
        previous = Some(b.last().unwrap().acc);
        r.i += 1;
        let result =
            r.c.ingest(b[0].received + Duration::from_millis(32), &b)
                .unwrap();
        if result.is_some() {
            assert!(step == 2 && !pausing);
            if kind == Motion::Cup {
                // In a quintic stop the last samples become stationary to
                // count resolution before the model's nominal end time.
                // Bound the *whole half-second* by remaining true tilt.
                let a = ((k - hold as i64 - 5) as f64 / span as f64).clamp(0., 1.);
                let residual = target * (1. - a.powi(3) * (10. + a * (-15. + 6. * a)));
                assert!(residual < 0.25, "premature end k={k}/{span}: {residual}");
            } else {
                assert!(
                    k >= (span + hold) as i64 + 4,
                    "early completion k={k}/{span}"
                );
            }
            return result;
        }
        assert!(
            r.c.0.as_ref().unwrap().raw.capacity() * row_size(&r.c.0.as_ref().unwrap().raw)
                <= 128 * 1024
        );
        assert_ne!(
            r.c.cue().1,
            Phase::Retry,
            "reset at {k} of {span} hold={hold} step={step}, {:?}",
            r.c.progress()
        );
        if pausing && k >= mid as i64 + 9 && mid > span / 4 {
            assert_eq!(r.c.cue().0, step);
            assert_eq!(
                r.c.cue().1,
                Phase::Hold,
                "premature end or reset: {k} {step} {:?}",
                r.c.progress()
            );
        }
    }
    None
}

#[test]
fn patient_smooth_sweep_past_six_seven_and_old_buffer_length() {
    for kind in [Motion::Cup, Motion::Clean] {
        for span in [64, 80, 164, 293, 516] {
            let mut r = Run::new();
            for (index, degrees) in [93.04, 79., 81.].into_iter().enumerate() {
                let got = leg_with_pause(&mut r, index, span, span / 2, 0, degrees, kind);
                if index != 2 {
                    assert!(got.is_none());
                    let v = r.c.0.as_ref().unwrap().turns[index].unwrap();
                    assert_eq!(
                        v.a.b,
                        [4., -3., 7.],
                        "opening rest was replaced by the slow onset"
                    );
                    assert_eq!(r.c.cue().0, index + 1, "{span}, {:?}", r.c.progress());
                } else {
                    let report = got.expect("held-out control and all three long gestures");
                    assert!(report.has_case_axes());
                    assert!(report.max_error < 2.);
                    assert!(
                        (report.fit.gyro_scale() * 3000. / std::f64::consts::FRAC_PI_2 - 1.).abs()
                            < 0.02
                    );
                }
            }
        }
    }
}
#[test]
fn patient_middle_pause_keeps_direction_and_does_not_time_out_or_restart() {
    for (mid, hold) in [(7, 37), (20, 13), (20, 80), (20, 230), (20, 482)] {
        let mut r = Run::new();
        for (index, degrees) in [93.04, 76., 81.].into_iter().enumerate() {
            let got = leg_with_pause(&mut r, index, 40, mid, hold, degrees, Motion::Hand);
            if index != 2 {
                assert!(got.is_none());
                assert_eq!(
                    r.c.cue().0,
                    index + 1,
                    "mid={mid},hold={hold}, {:?}",
                    r.c.progress()
                );
                assert!((r.c.progress().done[index].unwrap() - degrees).abs() < 0.75);
            } else {
                let report = got.expect("paused control finished independently");
                assert!(report.has_case_axes() && report.max_error < 2.);
                assert!(
                    (report.fit.gyro_scale() * 3000. / std::f64::consts::FRAC_PI_2 - 1.).abs()
                        < 0.02
                );
            }
        }
    }
}

#[test]
fn patient_pause_cannot_keep_an_unfinished_step_running() {
    let mut r = Run::new();
    for i in 0..=600 {
        let v = if i < 30 {
            paced(r.t, i, 0, i as i64 - 10, 40, 90.)
        } else {
            paced(r.t, i, 0, 50, 40, 45.)
        };
        let result = r.c.ingest(v[0].received, &v);
        if i == 600 {
            assert!(result.unwrap_err().contains("60 s"));
            assert!(r.c.0.is_none());
        } else {
            assert!(matches!(result, Ok(None)));
            assert_eq!(r.c.cue().2, 60_000 - i * 100);
            if i >= 40 {
                assert_eq!(r.c.cue().1, Phase::Hold);
            }
        }
    }
}

#[test]
fn patient_silent_wait_then_faint_early_movement_keeps_the_trusted_zero() {
    let mut r = Run::new();
    for i in 0..280 {
        let v = hand_chunk(&r, 0, -1, 181, 82., Motion::Cup);
        assert!(r.c.ingest(v[0].received, &v).unwrap().is_none());
        r.i += 1;
        if i > 10 {
            assert!(r.c.0.as_ref().unwrap().raw.len() <= 70);
            assert_eq!(r.c.cue().1, Phase::Still);
        }
    }
    let base = r.c.0.as_ref().unwrap().turn.unwrap();
    for j in 0..35 {
        let v = hand_chunk(&r, 0, j, 181, 82., Motion::Cup);
        assert!(r.c.ingest(v[0].received, &v).unwrap().is_none());
        r.i += 1;
        assert_eq!(r.c.cue().0, 0);
        let t = r.c.0.as_ref().unwrap();
        assert_eq!(t.turn.unwrap().b, base.b);
        assert!(t.turns[0].is_none());
    }
    assert!(r.c.0.as_ref().unwrap().raw.len() >= 250);
    assert!(
        r.c.ingest(
            r.c.0.as_ref().unwrap().last.unwrap().host + Duration::from_millis(201),
            &[]
        )
        .is_err()
    );
    assert!(r.c.0.is_none());
}

#[test]
fn patient_mid_pause_cannot_conceal_reversal_axis_drift_or_source_change() {
    for fault in 0..5 {
        let mut r = Run::new();
        for i in 0..=125 {
            let mut v = if i < 30 {
                paced(r.t, i, 0, i as i64 - 10, 40, 90.)
            } else if i < 100 {
                paced(r.t, i, 0, 50, 40, 45.)
            } else {
                paced(r.t, i, 0, i as i64 - 80, 40, 90.)
            };
            if (50..70).contains(&i) {
                for p in &mut v {
                    match fault {
                        0 => p.acc = [0, 1128, -410],  // obvious backward rest
                        1 => p.acc = [610, 845, -600], // off plane
                        2 => p.gyro[0] += 180,         // large unintended third axis
                        3 => p.stream += 1,
                        _ => p.utc_ms += 4,
                    }
                }
            }
            let result = r.c.ingest(v[0].received, &v);
            if fault >= 3 && i == 50 {
                assert!(result.is_err());
                assert!(r.c.0.is_none());
                break;
            }
            assert!(matches!(result, Ok(None)));
            assert_eq!(r.c.cue().0, 0, "unsafe {fault}/{i}: {:?}", r.c.progress());
            if i == 47 {
                assert_eq!(r.c.progress().issue, Some(Issue::Short));
            }
        }
        if fault < 3 {
            assert_eq!(r.c.cue().1, Phase::Retry, "{fault}");
        }
    }
}

#[test]
fn patient_partway_control_with_wrong_gyro_sign_never_suggests_continuing() {
    let mut r = Run::new();
    // Use the same nonuniform 101/102 ms clock fixture on every leg.
    assert!(perform(&mut r, 0, 20, 85., Motion::Clean).is_none());
    assert!(perform(&mut r, 1, 20, 76., Motion::Clean).is_none());
    let saved = r.c.progress().done;
    assert_eq!(r.c.cue().0, 2);
    assert!(perform(&mut r, 2, 18, 46., Motion::WrongSign).is_none());
    assert_eq!(r.c.cue().1, Phase::Retry);
    assert_eq!(r.c.progress().issue, Some(Issue::Axis));
    assert_eq!(r.c.progress().done, saved);
    assert!(r.c.retry(2));
    assert!(
        perform(&mut r, 2, 25, 81., Motion::Clean)
            .unwrap()
            .has_case_axes()
    );
}
