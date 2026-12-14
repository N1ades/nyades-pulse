use super::*;

const BASE: u64 = 10_000_000_000;
const MILLIS: u64 = 1_000_000;
fn identity() -> Identity {
    Identity {
        generation: 11,
        watch_session: 12,
        watch_stream: 13,
        optical_epoch: 14,
        origin_epoch: 15,
        mount_profile: 16,
        universe: 17,
    }
}
fn lease(hand: Hand) -> Lease {
    Lease::new(hand, identity()).unwrap()
}
fn challenge(hand: Hand) -> [u8; 40] {
    let mut bytes = [0x93; 40];
    bytes[..8].copy_from_slice(b"NYP2\x02\0\0\0");
    bytes[5] = hand as u8;
    bytes
}
fn ack(hand: Hand, t: u64) -> [u8; 64] {
    let mut bytes = [0x93; 64];
    bytes[..8].copy_from_slice(b"NYA2\x02\x01\0\0");
    bytes[6] = hand as u8;
    bytes[40..48].copy_from_slice(&11_u64.to_le_bytes());
    bytes[48..56].copy_from_slice(&t.to_le_bytes());
    bytes[56..64].copy_from_slice(&17_u64.to_le_bytes());
    bytes
}
fn sign(_: &[u8; 256]) -> Option<[u8; 64]> {
    Some([0xA7; 64])
}
fn clocks(at: u64) -> Times {
    Times {
        fused: at,
        optical: at,
        imu_lower: at - 2 * MILLIS,
        imu_upper: at - 1_500_000,
        arrival: at - MILLIS,
    }
}
fn geometry(hand: Hand) -> Geometry {
    let x = if hand == Hand::Left { -1. } else { 1. };
    Geometry {
        position: [x * 0.28, 1.38, -0.16],
        rotation_xyzw: [0., 0.6 * x, 0., 0.8],
        head: [0., 1.64, 0.],
        wrist: [x * 0.4, 1.3, -0.25],
    }
}
fn armed(hand: Hand) -> Session {
    let mut s = Session::new(lease(hand), challenge(hand)).unwrap();
    assert!(s.arm(BASE, sign).is_some());
    assert!(s.accept_ack(ack(hand, BASE + MILLIS), BASE + 2 * MILLIS));
    s
}
fn read_number(p: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(p[offset..offset + 8].try_into().unwrap())
}
fn read_vector(p: &[u8], start: usize, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| f64::from_bits(read_number(p, start + 8 * i)))
        .collect()
}

#[test]
fn signed_commands_are_exact_and_pose_authenticates_every_wire_byte() {
    for h in [Hand::Left, Hand::Right] {
        let mut s = Session::new(lease(h), challenge(h)).unwrap();
        let arm = s.arm(BASE, sign).unwrap();
        assert_eq!(&arm[..8], &[b'N', b'Y', b'E', b'2', 2, 1, h as u8, 0]);
        assert_eq!(&arm[8..40], &[0x93; 32]);
        assert_eq!(
            [40, 48, 56, 64, 72, 80, 88, 96, 248].map(|i| read_number(&arm, i)),
            [1, BASE, 11, 12, 13, 14, 15, 16, 17]
        );
        assert_eq!(&arm[104..248], &[0; 144]);
        assert_eq!(&arm[256..], &[0xA7; 64]);
        assert!(s.accept_ack(ack(h, BASE + MILLIS), BASE + 2 * MILLIS));
        let g = geometry(h);
        let t = BASE + 5 * MILLIS;
        let f = RawUpperArm::new(lease(h), clocks(t), g).unwrap();
        let mut signed = None;
        let packet = s
            .pose(f, t + 20, |data| {
                signed = Some(*data);
                sign(data)
            })
            .unwrap();
        assert_eq!(signed.as_ref().unwrap().as_slice(), &packet[..256]);
        assert_eq!(&packet[..8], &[b'N', b'Y', b'E', b'2', 2, 2, h as u8, 1]);
        assert_eq!(
            [40, 48, 104, 112, 120, 128, 136, 248].map(|i| read_number(&packet, i)),
            [
                2,
                t + 20,
                t,
                t,
                t - 2 * MILLIS,
                t - 1_500_000,
                t - MILLIS,
                17
            ]
        );
        assert_eq!(read_vector(&packet, 144, 3), g.position);
        assert_eq!(read_vector(&packet, 168, 4), g.rotation_xyzw);
        assert_eq!(read_vector(&packet, 200, 3), g.head);
        assert_eq!(read_vector(&packet, 224, 3), g.wrist);
        let stop = s.stop(t + 21, sign).unwrap();
        assert_eq!(&stop[..8], &[b'N', b'Y', b'E', b'2', 2, 3, h as u8, 0]);
        assert_eq!(read_number(&stop, 40), 3);
        assert_eq!(&stop[104..248], &[0; 144]);
        assert!(s.stop(t + 22, sign).is_none());
    }
}

#[test]
fn wrong_challenge_side_nonce_and_all_zero_lease_properties_are_rejected() {
    let h = Hand::Right;
    assert!(Session::new(lease(h), challenge(Hand::Left)).is_none());
    for idx in 0..8 {
        let mut b = challenge(h);
        b[idx] ^= 0x40;
        assert!(Session::new(lease(h), b).is_none(), "{idx}");
    }
    let mut b = challenge(h);
    b[8..].fill(0);
    assert!(Session::new(lease(h), b).is_none());
    for invalid in [
        Identity {
            generation: 0,
            ..identity()
        },
        Identity {
            watch_session: 0,
            ..identity()
        },
        Identity {
            watch_stream: 0,
            ..identity()
        },
        Identity {
            optical_epoch: 0,
            ..identity()
        },
        Identity {
            origin_epoch: 0,
            ..identity()
        },
        Identity {
            mount_profile: 0,
            ..identity()
        },
        Identity {
            universe: 0,
            ..identity()
        },
    ] {
        assert!(Lease::new(h, invalid).is_none());
    }
}

#[test]
fn arm_ack_authenticates_context_before_permitting_any_pose() {
    let h = Hand::Left;
    let f = RawUpperArm::new(lease(h), clocks(BASE + 5 * MILLIS), geometry(h)).unwrap();
    let mut start = Session::new(lease(h), challenge(h)).unwrap();
    assert!(start.pose(f, BASE + 8 * MILLIS, sign).is_none());
    for idx in (0..48).chain(56..64) {
        let mut s = Session::new(lease(h), challenge(h)).unwrap();
        assert!(s.arm(BASE, sign).is_some());
        let mut bad = ack(h, BASE + MILLIS);
        bad[idx] ^= 1;
        assert!(!s.accept_ack(bad, BASE + 2 * MILLIS), "{idx}");
        assert!(s.pose(f, BASE + 8 * MILLIS, sign).is_none());
        assert!(!s.accept_ack(ack(h, BASE + MILLIS), BASE + 2 * MILLIS));
    }
    for (server_tick, now) in [
        (0, BASE),
        (BASE - 1, BASE),
        (BASE + 1, BASE),
        (BASE, BASE + 100 * MILLIS),
    ] {
        let mut s = Session::new(lease(h), challenge(h)).unwrap();
        assert!(s.arm(BASE, sign).is_some());
        assert!(!s.accept_ack(ack(h, server_tick), now));
    }
    let mut pending = Session::new(lease(h), challenge(h)).unwrap();
    assert!(pending.arm(BASE, sign).is_some());
    assert!(pending.pose(f, BASE + 8 * MILLIS, sign).is_none());
}

#[test]
fn stale_future_prearm_unaligned_and_foreign_measurements_never_reach_signer() {
    let h = Hand::Right;
    let t = BASE + 5 * MILLIS;
    let g = geometry(h);
    let valid = clocks(t);
    for invalid in [
        Times { fused: 0, ..valid },
        Times {
            optical: t - 1,
            ..valid
        },
        Times {
            imu_lower: 0,
            ..valid
        },
        Times {
            imu_upper: valid.imu_lower - 1,
            ..valid
        },
        Times {
            arrival: valid.imu_upper - 1,
            ..valid
        },
        Times {
            arrival: t + 1,
            ..valid
        },
        Times {
            imu_lower: t - 3 * MILLIS,
            imu_upper: t - 999_999,
            arrival: t,
            ..valid
        },
    ] {
        assert!(RawUpperArm::new(lease(h), invalid, g).is_none());
    }
    let future = RawUpperArm::new(lease(h), valid, g).unwrap();
    let prearm = RawUpperArm::new(lease(h), clocks(BASE + 2 * MILLIS), g).unwrap();
    let foreign = RawUpperArm::new(
        Lease::new(
            h,
            Identity {
                origin_epoch: 44,
                ..identity()
            },
        )
        .unwrap(),
        valid,
        g,
    )
    .unwrap();
    let wrong_hand = RawUpperArm::new(lease(Hand::Left), valid, geometry(Hand::Left)).unwrap();
    for (bad, emitted) in [
        (future, t - 1),
        (future, t + 50 * MILLIS),
        (prearm, t),
        (foreign, t),
        (wrong_hand, t),
    ] {
        let mut s = armed(h);
        assert!(
            s.pose(bad, emitted, |_| panic!("rejected data reached signer"))
                .is_none()
        );
    }
    let mut s = armed(h);
    assert!(s.pose(future, t + 50 * MILLIS - 1, sign).is_some());
}

#[test]
fn rejects_nonrigid_outside_room_and_discontinuous_data() {
    let h = Hand::Right;
    let g = geometry(h);
    let t = BASE + 5 * MILLIS;
    for invalid in [
        Geometry {
            rotation_xyzw: [f64::NAN, 0., 0., 1.],
            ..g
        },
        Geometry {
            rotation_xyzw: [0.; 4],
            ..g
        },
        Geometry {
            rotation_xyzw: [0., 0., 0., 1.001],
            ..g
        },
        Geometry {
            position: [64.0001, 1.38, -0.16],
            ..g
        },
        Geometry {
            wrist: g.position,
            ..g
        },
        Geometry {
            head: [0., 3.0, 0.],
            ..g
        },
        Geometry {
            wrist: [g.position[0], 1.38, -2.],
            ..g
        },
    ] {
        assert!(RawUpperArm::new(lease(h), clocks(t), invalid).is_none());
    }
    let initial = RawUpperArm::new(lease(h), clocks(t), g).unwrap();
    let next = t + MILLIS;
    for invalid in [
        RawUpperArm::new(lease(h), clocks(t), g).unwrap(),
        RawUpperArm::new(
            lease(h),
            Times {
                imu_lower: t - 3 * MILLIS,
                imu_upper: t - 2 * MILLIS,
                arrival: t,
                ..clocks(next)
            },
            g,
        )
        .unwrap(),
        RawUpperArm::new(
            lease(h),
            clocks(next),
            Geometry {
                position: [0.41, 1.38, -0.16],
                ..g
            },
        )
        .unwrap(),
        RawUpperArm::new(
            lease(h),
            clocks(next),
            Geometry {
                rotation_xyzw: [0., 1., 0., 0.],
                ..g
            },
        )
        .unwrap(),
    ] {
        let mut s = armed(h);
        assert!(s.pose(initial, t, sign).is_some());
        assert!(
            s.pose(invalid, next, |_| panic!("rejected data reached signer"))
                .is_none()
        );
        assert!(
            s.pose(
                RawUpperArm::new(lease(h), clocks(next + 1), g).unwrap(),
                next + 1,
                sign
            )
            .is_none()
        );
    }
    let mut s = armed(h);
    assert!(s.pose(initial, t, sign).is_some());
    let shared_packet = Times {
        fused: next,
        optical: next,
        ..clocks(t)
    };
    let same_rotation = Geometry {
        rotation_xyzw: g.rotation_xyzw.map(|q| -q),
        ..g
    };
    assert!(
        s.pose(
            RawUpperArm::new(lease(h), shared_packet, same_rotation).unwrap(),
            next,
            sign
        )
        .is_some()
    );
}
