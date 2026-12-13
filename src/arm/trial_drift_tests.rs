//! Synthetic cases use known gyro scale, not a reconstruction of any wearer.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Form {
    Static,
    Terminal,
    StepBias,
    LinearBias,
    LateSpin,
    TrueYaw,
    BackYaw,
    ReversingYaw,
    Reverse,
    OffAxis,
    Slip,
}
pub(crate) fn signal(
    t: Instant,
    i: u64,
    k: i64,
    main: i64,
    tail: i64,
    step: usize,
    units: f64,
    delta: f64,
    form: Form,
) -> Vec<Pair> {
    let mut b = make(t, i, 0);
    let at = |idx: u64| idx * 1015 / 10;
    let ms = at(i);
    let dt = if i == 0 {
        0.01015
    } else {
        (ms - at(i - 1)) as f64 * 1e-4
    };
    let axis = 2 - step;
    let a = if step == 2 {
        [0., 0., -1.]
    } else {
        [0., 1., 0.]
    };
    let y = if step == 0 {
        [0., 0., -1.]
    } else {
        [1., 0., 0.]
    };
    let deg = [80., 75., 86.][step];
    let end = 10 * (main + tail);
    for (j, p) in b.iter_mut().enumerate() {
        let n = 10 * k + j as i64;
        let f = |i: f64| {
            let r = (i / (main * 10) as f64).clamp(0., 1.);
            let smooth = |z: f64| z * z * z * (10. + z * (-15. + 6. * z));
            let mut x = deg * smooth(r);
            if form == Form::Reverse && r > 0.5 {
                x += 12. * (std::f64::consts::TAU * (r - 0.5)).sin().powi(2);
            }
            x
        };
        let q = n as f64;
        let (s, c) = f(q + 0.5).to_radians().sin_cos();
        p.acc = std::array::from_fn(|m| (1024. * (a[m] * c + y[m] * s)).round() as i16);
        let mut w = [0.; 3];
        w[axis] = units * (f(q + 1.) - f(q)) / dt;
        if form == Form::OffAxis && k >= 3 && k < main - 3 {
            w[(axis + 1) % 3] = w[axis] * 0.6;
        }
        if form == Form::Slip && k >= 3 && k < main - 3 {
            p.acc[0] += 220;
        }
        // A lateral perturbation in the first two sweeps and a component
        // along gravity on the control. The true gyro path
        // is independently known and can be offset, pure, or spinning.
        if k >= main && k < main + tail {
            let span = 30;
            p.acc[if step == 0 { 0 } else { 2 }] += if k % 2 == 0 { span } else { -span };
        }
        let mut shift = match form {
            Form::Static => 0.,
            Form::LinearBias => delta * (q / end as f64).clamp(0., 1.),
            Form::Terminal => {
                if n >= end {
                    delta
                } else {
                    0.
                }
            }

            _ => {
                if k >= main {
                    delta
                } else {
                    0.
                }
            }
        };
        let idx = if form == Form::LateSpin {
            (axis + 1) % 3
        } else {
            axis
        };
        if k < 0 {
            shift = if j % 2 == 0 { delta / 2. } else { -delta / 2. };
        }
        let quantized = (shift * (n + 1) as f64).round() - (shift * n as f64).round();
        if matches!(form, Form::TrueYaw | Form::BackYaw | Form::ReversingYaw) && k >= main {
            // Rotate about the unchanged gravity vector itself, in the gyro frame.
            // One count precision, preserving long-term rate without fixtures' rounding drift.
            let g: [f64; 3] = std::array::from_fn(|m| a[m] * c + y[m] * s);
            let dir =
                if form == Form::BackYaw || (form == Form::ReversingYaw && k >= main + tail / 2) {
                    -1.
                } else {
                    1.
                };
            for m in 0..3 {
                let v = dir * g[(m + 1) % 3] * delta;
                w[m] += (v * (n + 1) as f64).round() - (v * n as f64).round();
            }
        } else {
            w[idx] += quantized;
        }
        p.gyro = std::array::from_fn(|m| [4, -3, 7][m] + w[m].round() as i16);
        p.utc_ms = 1_800_000_000_000 + ms;
        p.gyro_utc_ms = p.utc_ms;
        p.tick = 3000 + ms;
        p.gyro_tick = 6000 + ms;
        p.received = t + Duration::from_millis(ms);
    }
    b
}

#[test]
fn calibrated_scale_and_full_window_r7d_are_independent() {
    let t = Instant::now();
    for tail in [0, 5, 55, 162] {
        let mut c = Capture::new((7, 8));
        let mut accepted = false;
        for k in -10..15 + tail + 22 {
            let rows = signal(
                t,
                (k + 10) as u64,
                k,
                15,
                tail,
                0,
                16.,
                14.66667,
                Form::StepBias,
            );
            c.ingest(rows[0].received, &rows).unwrap();
            if c.cue().0 > 0 {
                let turn = c.0.as_ref().unwrap().turns[0].unwrap();
                assert!((turn.reference_degrees() * 16. / norm(turn.raw) - 1.).abs() < 0.01);
                accepted = true;
                break;
            }
            if c.cue().1 == Phase::Retry {
                break;
            }
        }
        let p = c.progress();
        if tail == 5 {
            assert!(!accepted);
            assert_eq!(p.gate, RestGate::Drift);
        } else {
            assert!(
                accepted,
                "tail={tail}, {:?}/{:?} {:?}",
                p.issue, p.gate, p.check
            );
        }
    }
    assert!(sequence25(Form::LinearBias, 0, 16., 162, 0, 14.66667, 15).is_err());
}

fn sequence25(
    form: Form,
    target: usize,
    units: f64,
    tail: i64,
    defect: i32,
    delta: f64,
    main: i64,
) -> Result<(f64, f64), (usize, Phase, String)> {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    let mut i = 0u64;
    for step in 0..3 {
        let n = if step == target { tail } else { 0 };
        let m = if step == target { main } else { 20 };
        let mode = if step == target { form } else { Form::Static };
        for k in -10..m + n + 22 {
            let mut b = signal(t, i, k, m, n, step, units, delta, mode);
            i += 1;
            if step == target {
                for (j, p) in b.iter_mut().enumerate() {
                    let axis = 2 - step;
                    match defect {
                        1 if k >= m && k < m + n && k % 10 == 0 && j == 5 => {
                            p.gyro[axis] += (units * 12.).round() as i16;
                        }
                        2 if k >= m && k < m + n && k % 10 < 4 => {
                            p.acc[0] += 30;
                        }
                        3 if k >= m && k < m + n && k % 23 == 1 => {
                            p.acc[1] += 100;
                        }
                        4 if k >= m && k < m + n => {
                            p.gyro[(axis + 1) % 3] += (units * 0.6).round() as i16;
                        }
                        5 if k >= 0 && k < m => {
                            p.gyro[axis] = ((p.gyro[axis] as f64) * 1.12).round() as i16;
                        }
                        6 if k >= m && k < m + n => {
                            p.acc[0] += (16. * ((k - m) as f64 / (n as f64))).round() as i16;
                        }
                        _ => (),
                    }
                }
            }
            let z = c.ingest(b[0].received, &b).unwrap();
            if let Some(report) = z {
                return Ok((
                    100. * (report.fit.gyro_scale() * units * 180. / std::f64::consts::PI - 1.),
                    report.max_error,
                ));
            }
            if c.cue().0 > step {
                break;
            }
            if c.cue().1 == Phase::Retry {
                return Err((
                    step,
                    Phase::Retry,
                    format!("{:?}/{:?}", c.progress().issue, c.progress().gate),
                ));
            }
        }
        if c.cue().0 == step {
            return Err((
                step,
                c.cue().1,
                format!("{:?}/{:?}", c.progress().issue, c.progress().gate),
            ));
        }
    }
    panic!("lost turn")
}
#[test]
fn full_matrix_keeps_known_scale_and_rejects_all_396_corruptions() {
    let mut good = 0;
    let mut bad = 0;
    let mut worst: f64 = 0.;
    for step in 0..3 {
        for units in [5., 10., 16., 33.] {
            let dt = units * 0.91666;
            for tail in [55, 92, 162] {
                for (form, fault) in [
                    (Form::StepBias, 0),
                    (Form::LateSpin, 0),
                    (Form::Terminal, 0),
                    (Form::Reverse, 0),
                    (Form::OffAxis, 0),
                    (Form::Slip, 0),
                    (Form::StepBias, 1),
                    (Form::StepBias, 2),
                    (Form::StepBias, 3),
                    (Form::StepBias, 4),
                    (Form::StepBias, 5),
                    (Form::StepBias, 6),
                ] {
                    let r = sequence25(form, step, units, tail, fault, dt, 15);
                    if form == Form::StepBias && fault == 0 {
                        if let Ok((gain, angle)) = r {
                            good += 1;
                            worst = worst.max(gain.abs());
                            assert!(gain.abs() < 1. && angle < 1.5);
                        } else {
                            println!("reject s={step} scale={units} tail={tail} {r:?}");
                        }
                    } else if r.is_ok() {
                        bad += 1;
                        println!(
                            "BAD s={step} scale={units} tail={tail} mode={form:?} fault={fault} {r:?}"
                        );
                    }
                }
            }
        }
    }
    println!("good={good}/36 worst={worst:.5} BAD={bad}/396");
    assert_eq!((good, bad), (36, 0));
}

#[test]
fn actual_spin_around_gravity_and_return_never_credit_a_turn() {
    for step in 0..3 {
        for u in [5., 10., 16., 33.] {
            for sign in [Form::TrueYaw, Form::BackYaw, Form::ReversingYaw] {
                let r = sequence25(sign, step, u, 162, 0, u * 0.91666, 15);
                assert!(
                    matches!(r,Err((s, Phase::Retry,_)) if s==step),
                    "{sign:?} {step} {u} {r:?}"
                );
            }
        }
    }
}

#[test]
fn outward_and_returning_yaw_before_both_final_witnesses_is_not_a_zero() {
    // Same observed shift and true support in both cases. Add a matched
    // 0.4 deg/s spin over two 2.03 s intervals of opposite sign. Its
    // signed integral is zero at *both* independent witnesses. Peak
    // dither prevents a trivial trigger from locating the spin.
    for spin in [false, true] {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        let mut verdict = None;
        for k in -10i64..200 {
            let mut rows = signal(
                t,
                (k + 10) as u64,
                k,
                15,
                162,
                0,
                16.,
                14.66667,
                Form::StepBias,
            );
            if k >= 15 {
                for (j, p) in rows.iter_mut().enumerate() {
                    let i = 10 * k + j as i64;
                    p.gyro[0] += if j % 2 == 0 { 8 } else { -8 };
                    if spin && (65..105).contains(&k) {
                        let s = if k < 85 { 1. } else { -1. };
                        // Project round gravity onto the calibrated gyro basis.
                        for (m, v) in [80_f64.to_radians().cos(), -80_f64.to_radians().sin()]
                            .iter()
                            .enumerate()
                        {
                            let rate = s * 6.4 * v;
                            let offset = (i - 650) % 200;
                            p.gyro[m] += ((rate * (offset + 1) as f64).round()
                                - (rate * offset as f64).round())
                                as i16;
                        }
                    }
                }
            }
            c.ingest(rows[0].received, &rows).unwrap();
            if let Some(record) = c.timing().fallback {
                verdict = Some(record.outcome);
                break;
            }
        }
        assert_eq!(
            verdict,
            Some(if spin {
                TailResult::Budget
            } else {
                TailResult::Recovered
            })
        );
        assert_eq!(c.cue().0, usize::from(!spin));
    }
}
