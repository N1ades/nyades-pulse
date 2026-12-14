use super::*;

const RAW_TO_STANDING: Matrix = [[0., -1., 0., 3.], [1., 0., 0., -2.], [0., 0., 1., 0.75]];
const RAW_HMD: Matrix = [[1., 0., 0., 0.20], [0., 1., 0., 1.65], [0., 0., 1., 0.05]];
const RAW_HAND: Matrix = [[1., 0., 0., -0.5], [0., 1., 0., 1.1], [0., 0., 1., -0.2]];
const STANDING_HMD: Matrix = [[0., -1., 0., 1.35], [1., 0., 0., -1.8], [0., 0., 1., 0.8]];
const STANDING_HAND: Matrix = [[0., -1., 0., 1.9], [1., 0., 0., -2.5], [0., 0., 1., 0.55]];

fn observations() -> Observation {
    Observation {
        before: Basis::new(73, RAW_TO_STANDING).unwrap(),
        after: Basis::new(73, RAW_TO_STANDING).unwrap(),
        began_qpc_ns: 2_000_000_000,
        ended_qpc_ns: 2_001_000_000,
        standing: [STANDING_HMD, STANDING_HAND],
        raw: [RAW_HMD, RAW_HAND],
    }
}

fn close(got: &[f64], expected: &[f64]) {
    assert_eq!(got.len(), expected.len());
    for (&a, &b) in got.iter().zip(expected) {
        assert!((a - b).abs() < 2e-6, "{a} != {b}");
    }
}

#[test]
fn rotate_translate_inverse_quaternion_order_both_sides() {
    for left in [false, true] {
        let o = observations();
        let w = o.witness(left, 91, 47).unwrap();
        let id = w.binding();
        assert_eq!(
            (id.left, id.optical_epoch, id.origin_epoch, id.universe),
            (left, 91, 47, 73)
        );
        let s = 0.5_f64.sqrt();
        let got = w
            .to_raw(id, o.ended_qpc_ns, [2.4, -1.7, 1.0], [0.5, 0.5, 0.5, 0.5])
            .unwrap();
        close(&got.0, &[0.3, 0.6, 0.25]);
        close(&got.1, &[s, 0., 0., s]);
        let got_neg = w
            .to_raw(
                id,
                o.ended_qpc_ns,
                [2.4, -1.7, 1.0],
                [-0.5, -0.5, -0.5, -0.5],
            )
            .unwrap();
        assert!(
            got_neg
                .1
                .iter()
                .zip(got.1)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                .abs()
                > 0.99999
        );
        close(
            &w.point_to_raw(id, o.ended_qpc_ns, [1.9, -2.5, 0.55])
                .unwrap(),
            &[-0.5, 1.1, -0.2],
        );
        assert_eq!(w.read_window_qpc_ns(), (o.began_qpc_ns, o.ended_qpc_ns));
    }
}

#[test]
fn bad_transforms_and_reference_snapshots_fail_closed() {
    let bad_basis = [
        [[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]], // improper basis
        [[1., 0.1, 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]], // shear
        [[2., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],  // scale
        [[1., 0., 0., 1000.], [0., 1., 0., 0.], [0., 0., 1., 0.]], // out-of-envelope
        [[1., 0., 0., 0.], [0., f32::NAN, 0., 0.], [0., 0., 1., 0.]],
    ];
    for bad in bad_basis {
        assert!(Basis::new(73, bad).is_none());
    }
    assert!(Basis::new(0, RAW_TO_STANDING).is_none());
    for i in [0, 1] {
        let mut o = observations();
        o.raw[i][0][3] += 0.5;
        assert!(o.witness(true, 91, 47).is_none());
        let mut o = observations();
        o.raw[i][0][0] = f32::NAN;
        assert!(o.witness(false, 91, 47).is_none());
        let mut o = observations();
        o.raw[i][0][0] = 0.;
        o.raw[i][1][1] = 0.;
        o.raw[i][0][1] = -1.;
        o.raw[i][1][0] = 1.;
        assert!(o.witness(false, 91, 47).is_none());
    }
}

#[test]
fn no_cross_universe_or_stale_future_or_default_pose() {
    let mut o = observations();
    o.after = Basis::new(74, RAW_TO_STANDING).unwrap();
    assert!(o.witness(true, 91, 47).is_none());
    o = observations();
    let mut shifted = RAW_TO_STANDING;
    shifted[0][3] += 0.0001;
    o.after = Basis::new(73, shifted).unwrap();
    assert!(o.witness(false, 91, 47).is_none());
    o = observations();
    assert!(o.witness(true, 0, 47).is_none());
    assert!(o.witness(true, 91, 0).is_none());
    let w = o.witness(true, 91, 47).unwrap();
    let base = w.binding();
    for bad in [
        Binding {
            left: false,
            ..base
        },
        Binding {
            optical_epoch: 90,
            ..base
        },
        Binding {
            origin_epoch: 46,
            ..base
        },
        Binding {
            universe: 72,
            ..base
        },
    ] {
        assert!(w.point_to_raw(bad, o.ended_qpc_ns, [0., 0., 0.]).is_none());
    }
    for bad in [0, o.began_qpc_ns, o.ended_qpc_ns + 80_000_000] {
        assert!(w.point_to_raw(base, bad, [0., 0., 0.]).is_none());
    }
    assert!(
        w.point_to_raw(base, o.ended_qpc_ns + 79_999_999, [0., 0., 0.])
            .is_some()
    );
    assert!(
        w.to_raw(base, o.ended_qpc_ns, [1., 1., 1.], [0., 0., 0., 0.])
            .is_none()
    );
    assert!(
        w.point_to_raw(base, o.ended_qpc_ns, [900., 0., 0.])
            .is_none()
    );
    assert!(
        w.point_to_raw(base, o.ended_qpc_ns, [f64::INFINITY, 0., 0.])
            .is_none()
    );
    o.began_qpc_ns = o.ended_qpc_ns + 1;
    assert!(o.witness(true, 91, 47).is_none());
    o = observations();
    o.ended_qpc_ns = o.began_qpc_ns + 5_000_001;
    assert!(o.witness(true, 91, 47).is_none());
}
