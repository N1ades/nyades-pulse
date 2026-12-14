//! All counts, intervals and rotations are synthetic. No watch is used.
use super::*;
const X: V = [1., 0., 0.];
const Y: V = [0., 1., 0.];
const Z: V = [0., 0., 1.];
const GAIN: f64 = 0.0004;
const B: V = [31., -23., 17.];
type Row = ([i16; 3], [i16; 3], f64);

fn quant(v: V) -> [i16; 3] {
    v.map(|a| a.round() as i16)
}
fn accel(v: V) -> [i16; 3] {
    quant(mul(v, 12000.))
}
fn stationary(u: V) -> Rest {
    Rest::from_counts(&[(accel(u), quant(B)); 60]).unwrap()
}
// GYRO uses a different, right-handed basis from ACC.
fn sweep(u: V, h: V, deg: f64, n: usize) -> (Rest, Rest, Vec<Row>) {
    let rad = deg.to_radians();
    let endpoint = |f: f64| rotate(axis_angle(h, -rad * f).unwrap(), u);
    let w = rotate(axis_angle(unit([1., 2., 3.]).unwrap(), 0.74).unwrap(), h);
    let gyro = quant(add(B, mul(w, rad / (n as f64 * 0.01 * GAIN))));
    (
        stationary(u),
        stationary(endpoint(1.)),
        (1..=n)
            .map(|i| (accel(endpoint(i as f64 / n as f64)), gyro, 0.01))
            .collect(),
    )
}
fn accepted(u: V, h: V, deg: f64) -> Turn {
    let (a, b, d) = sweep(u, h, deg, 120);
    Turn::natural(a, b, &d).unwrap()
}
#[test]
fn natural_actual_angles_do_not_target_ninety_or_train_on_the_control() {
    let a = accepted(Z, X, 93.04);
    let b = accepted(Z, mul(Y, -1.), 61.);
    let c = accepted(Y, Z, 78.);
    assert!((a.reference_degrees() - 93.04).abs() < 0.01);
    assert!(Fit::consistent_references(a, b));
    assert!(Fit::third_start(a, b, Y));
    assert!(Fit::third_axis(a, b, Z));
    let f = Fit::train(a, b, c).unwrap();
    assert!(f.case.is_some());
    assert!((f.gain / GAIN - 1.).abs() < 0.001);
    let f2 = Fit::train(a, b, accepted(Y, Z, 100.)).unwrap();
    assert_eq!(f.gain, f2.gain);
    assert_eq!(f.gyro, f2.gyro);
    assert_eq!(f.acc, f2.acc);
}

#[test]
fn natural_nonvertical_edges_are_projected_not_required_to_be_perpendicular_endpoints() {
    for (first, second, third) in [
        (55., 55., 55.),
        (64., 73., 102.),
        (105., 106., 110.),
        (90., 90., 90.),
        (93.04, 81., 98.),
    ] {
        let a = accepted(Z, X, first);
        let b = accepted(Z, mul(Y, -1.), second);
        let c = accepted(Y, Z, third);
        let f = Fit::train(a, b, c).expect("horizontal arcs on independent axes");
        assert!(f.max_error_deg() < 0.12);
        let case = f.case.expect("named axes independently confirmed");
        for (got, want) in case.axes.into_iter().zip([X, Y, Z]) {
            assert!(dot(got, want) > 0.99999)
        }
        assert_eq!(case.support_sign, 1);
    }
}
#[test]
fn natural_rejects_repeated_wrong_or_reversed_control_and_scale_leakage() {
    let a = accepted(Z, X, 79.);
    let b = accepted(Z, mul(Y, -1.), 80.);
    assert!(!Fit::consistent_references(a, a));
    assert!(!Fit::third_start(a, b, Z));
    assert!(!Fit::third_start(a, b, mul(Y, -1.)));
    assert!(!Fit::third_axis(a, b, mul(Z, -1.)));
    assert!(Fit::train(a, b, accepted(Y, mul(Z, -1.), 70.)).is_none());
    let (c0, c1, mut d) = sweep(Y, Z, 83., 120);
    for p in &mut d {
        p.1 = quant(add(B, mul(sub(signed(p.1).unwrap(), B), 1.1)))
    }
    let c = Turn::natural(c0, c1, &d).expect("self-consistent control by itself");
    assert!(
        Fit::train(a, b, c).is_none(),
        "independent rate error must fail"
    );
}
#[test]
fn natural_bounded_coverage_clipping_and_clock_checks() {
    for n in [615, 2500, 5120] {
        let (a, b, rows) = sweep(Z, X, 75., n);
        assert!(
            Turn::natural(a, b, &rows).is_ok(),
            "valid long sweep: {n} samples"
        );
    }
    for (deg, n, err) in [
        (44., 120, NaturalError::Short),
        (115., 120, NaturalError::Long),
        (75., 22, NaturalError::TooFast),
    ] {
        let (a, b, d) = sweep(Z, X, deg, n);
        assert_eq!(Turn::natural(a, b, &d).err(), Some(err));
    }
    let (a, b, mut d) = sweep(Z, X, 80., 120);
    d[17].2 = f64::NAN;
    assert!(Turn::natural(a, b, &d).is_err());
    d[17].2 = 0.01;
    d[22].0[0] = i16::MIN;
    assert!(Turn::natural(a, b, &d).is_err());
    d[22].0[0] = 0;
    d[31].1[1] = i16::MAX;
    assert!(Turn::natural(a, b, &d).is_err());
}
#[test]
fn natural_short_impulse_cannot_hide_inside_long_empty_flanks() {
    let (a, b, d) = sweep(Z, X, 75., 12);
    let mut padded = vec![(accel(Z), quant(B), 0.01); 19];
    padded.extend(d);
    padded.extend(vec![(accel(unit(b.a).unwrap()), quant(B), 0.01); 20]);
    assert_eq!(
        Turn::natural(a, b, &padded).err(),
        Some(NaturalError::TooFast)
    );
}
#[test]
fn natural_mid_arc_rate_and_plane_mismatch_despite_perfect_endpoint_integral() {
    let (a, b, good) = sweep(Z, X, 90., 120);
    for mode in 0..4 {
        let mut d = good.clone();
        for (i, p) in d.iter_mut().enumerate() {
            let center = (35..85).contains(&i);
            match mode {
                0 if center => {
                    p.0 =
                        accel(unit(add(unit(signed(p.0).unwrap()).unwrap(), mul(X, 0.12))).unwrap())
                }
                1 => {
                    p.1 = quant(add(
                        B,
                        mul(
                            sub(signed(p.1).unwrap(), B),
                            if i < 60 { 1.45 } else { 0.55 },
                        ),
                    ))
                }
                2 if center => p.0 = quant(mul(signed(p.0).unwrap(), 1.25)),
                3 if center => {
                    p.0 = if i < 60 {
                        accel(Z)
                    } else {
                        accel(unit(b.a).unwrap())
                    }
                }
                _ => {}
            }
        }
        assert!(Turn::natural(a, b, &d).is_err(), "mid-arc case {mode}");
    }
}
#[test]
fn natural_pause_and_variable_speed_need_no_nominal_time_or_perfect_sampling() {
    let (a, b, d) = sweep(Z, X, 72., 120);
    let mut pause = d[..60].to_vec();
    pause.extend(vec![(d[59].0, quant(B), 0.01); 65]);
    pause.extend(&d[60..]);
    assert!(Turn::natural(a, b, &pause).is_ok());
    let mut eased = vec![];
    let mut prev = 0.;
    for i in 1..=180 {
        let t = i as f64 / 180.;
        let a = (t * t * (3. - 2. * t)) * 72_f64.to_radians();
        let dt = if i % 2 == 0 { 0.0102 } else { 0.0101 };
        let w = rotate(axis_angle(unit([1., 2., 3.]).unwrap(), 0.74).unwrap(), X);
        let u = rotate(axis_angle(X, -a).unwrap(), Z);
        let sensor = add(mul(u, 12000.), [i as f64 % 9. - 4., -4., 3.]);
        eased.push((
            quant(sensor),
            quant(add(B, mul(w, (a - prev) / (GAIN * dt)))),
            dt,
        ));
        prev = a;
    }
    assert!(Turn::natural(a, b, &eased).is_ok());
}
// Equal angles and a proper, common basis change can hide the same gain
// error on all three endpoints. Only intermediate samples expose this here.
#[test]
fn natural_false_perfect_endpoint_fit_is_not_a_valid_arc() {
    let apparent = 75_f64.to_radians();
    let beta = 20_f64.to_radians();
    let actual = 2. * ((apparent / 2.).tan() / beta.cos()).atan();
    let twist = ((3. * beta.cos() - 1.) / 2.).acos();
    let mut legacy = vec![];
    for h in [X, mul(Y, -1.), Z] {
        let k = rotate(axis_angle([1., 1., 1.], twist).unwrap(), h);
        let m = unit(sub(k, mul(h, dot(h, k)))).unwrap();
        let u = add(
            mul(m, (apparent / 2.).cos()),
            mul(cross(h, m), (apparent / 2.).sin()),
        );
        let (a, b, d) = sweep(u, k, actual.to_degrees(), 140);
        let rows = d.iter().map(|p| (p.1, p.2)).collect::<Vec<_>>();
        legacy.push(Turn::from_counts(a, b, 75., &rows).unwrap());
        assert_eq!(Turn::natural(a, b, &d).err(), Some(NaturalError::Bend));
    }
    let wrong = Fit::train(legacy[0], legacy[1], legacy[2]).unwrap();
    assert!(wrong.max_error_deg() < 0.15);
    assert!((wrong.gain / GAIN - 0.9558).abs() < 0.001);
}

#[test]
fn natural_checked_sensor_fit_does_not_invent_case_alignment() {
    // Measured planes differ by 82 degrees. The two references are
    // independent, but the declared case edges are not precise enough.
    let axis = rotate(axis_angle(Z, 8_f64.to_radians()).unwrap(), X);
    let a = accepted(Z, axis, 76.);
    let b = accepted(Z, mul(Y, -1.), 85.);
    let c = accepted(Y, Z, 73.);
    assert!(Fit::consistent_references(a, b));
    assert!(Fit::third_start(a, b, Y));
    assert!(Fit::third_axis(a, b, Z));
    let fit = Fit::train(a, b, c).expect("the sensor transform is independently consistent");
    assert!(fit.case.is_none());
    assert!((fit.gain / GAIN - 1.).abs() < 0.001);
    assert!(fit.max_error_deg() < 0.12);
}

#[test]
fn natural_control_disallows_old_end_pose_as_start_if_screen_is_not_vertical() {
    let a = accepted(Z, X, 61.);
    let b = accepted(Z, mul(Y, -1.), 70.);
    assert!(
        !Fit::third_start(a, b, a.b.a),
        "61-degree first tilt is not the vertical reference"
    );
    assert!(!Fit::third_start(a, b, X));
    assert!(Fit::third_start(a, b, Y));
    assert!(!Fit::third_axis(a, b, mul(Y, -1.)));
}

// Rigid body in free space; no physical input. Angle, inertia, acceleration,
// axis convention, raw counts, sensor offset and intervals are invented.
fn physical(u: V, h: V, deg: f64, n: usize, r: V) -> Result<Turn, NaturalError> {
    let rad = deg.to_radians();
    let endpoint = |f: f64| rotate(axis_angle(h, -rad * f).unwrap(), u);
    let w = rotate(axis_angle([1., 2., 3.], 0.74).unwrap(), h);
    let dt = 0.01015;
    let total = n as f64 * dt;
    let mut previous = 0.;
    let mut rows = Vec::new();
    for i in 1..=n {
        let s = i as f64 / n as f64;
        let f = s.powi(3) * (10. + s * (-15. + 6. * s));
        let rate = 30. * s.powi(2) * (1. - s).powi(2) * rad / total;
        let alpha = 60. * s * (1. - s) * (1. - 2. * s) * rad / (total * total);
        let tangent = mul(cross(h, r), alpha);
        let centripetal = mul(cross(h, cross(h, r)), rate * rate);
        let specific = add(endpoint(f), mul(add(tangent, centripetal), 1. / 9.80665));
        rows.push((
            accel(specific),
            quant(add(B, mul(w, (f - previous) * rad / (GAIN * dt)))),
            dt,
        ));
        previous = f;
    }
    Turn::natural(stationary(u), stationary(endpoint(1.)), &rows)
}

#[test]
fn natural_slow_elbow_arcs_include_centripetal_and_tangential_terms() {
    // This is a fixed-pivot model, not a hardware validation or a timer.
    for side in [-1., 1.] {
        for span in [0.20, 0.25, 0.30] {
            for deg in [56., 65., 74., 85., 90., 93.1, 100., 109.] {
                let r = [span * side, 0., 0.035];
                let a = physical(Z, X, deg, 300, r).unwrap();
                let b = physical(Z, mul(Y, -1.), deg, 300, r).unwrap();
                let c = physical(Y, Z, deg, 300, r).unwrap();
                let f = Fit::train(a, b, c).unwrap();
                assert!(f.case.is_some());
                assert!((f.gain / GAIN - 1.).abs() < 0.001);
            }
        }
    }
    // A very fast swing contaminates gravity. Reject rather than guess a scale.
    assert!(physical(Z, mul(Y, -1.), 90., 100, [0.25, 0., 0.035]).is_err());
}
