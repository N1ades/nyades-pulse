use super::*;
use std::net::UdpSocket;
const ID: [u8; 6] = [2, 1, 2, 3, 4, 5];
const B: [i16; 3] = [4, -3, 7];
const H: [i16; 3] = [0, 1200, 0];
const X: [i16; 3] = [1200, 0, 0];
const Z: [i16; 3] = [0, 0, 1200];
const NZ: [i16; 3] = [0, 0, -1200];
const NX: [i16; 3] = [-1200, 0, 0];
fn at(t: Instant, ms: u64) -> Instant {
    t + Duration::from_millis(ms)
}
fn hold(g: [i16; 3]) -> Rest {
    Rest::from_counts(&[(g, B); 100]).unwrap()
}
// Inject a synthetic cyclic permutation. Sensor gyro z→x, x→y, y→z.
// Full-scale test angle = 90 degrees at 3,000 counts in one second.
fn turn(a: [i16; 3], b: [i16; 3], raw: [i16; 3]) -> Turn {
    Turn::from_counts(hold(a), hold(b), 90., &[(raw, 0.01); 100]).unwrap()
}
fn fit() -> Fit {
    Fit::train(
        turn(H, NZ, [4, -3, 3007]),
        turn(H, X, [4, 2997, 7]),
        turn(Z, NX, [3004, -3, 7]),
    )
    .unwrap()
}
fn batch(t: Instant, i: u64) -> Vec<Pair> {
    (0..10)
        .map(|k| Pair {
            session: 7,
            stream: 8,
            sequence: i * 10 + u64::from(k) + 1,
            received: at(t, i * 100),
            tick: 1000 + 100 * i,
            gyro_tick: 2000 + 100 * i,
            utc_ms: 1_800_000_000_000 + 100 * i,
            gyro_utc_ms: 1_800_000_000_001 + 100 * i,
            batch_index: k,
            batch_count: 10,
            acc: H,
            gyro: B,
        })
        .collect()
}
fn controller(now: Instant) -> Hand {
    Hand {
        at: now,
        side: Side::Left,
        full: true,
    }
}
fn fake_hello() -> Vec<u8> {
    let mut a = b"\x03Hey OVR =D 5".to_vec();
    a.resize(64, 0);
    a
}
fn start(t: Instant) -> Link {
    let (mut a, hello) =
        Link::begin(t, Side::Left, ID, 7, 8, Some(fit()), [1., 0., 0., 0.]).unwrap();
    assert_eq!(hello.len(), 57);
    assert_eq!(&hello[51..], ID);
    assert_eq!(
        a.reply(t, &fake_hello()).unwrap(),
        vec![0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 13, 0]
    );
    assert_eq!(a.reply(t, &[0, 0, 0, 15, 0, 1]), None);
    a
}
fn qfrom(msg: &[u8]) -> [f64; 4] {
    assert_eq!(msg.len(), 31);
    assert_eq!(&msg[..4], &[0, 0, 0, 17]);
    assert_eq!(&msg[12..14], &[0, 1]);
    assert_eq!(msg[30], 0);
    let vals: Vec<f64> = msg[14..30]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_be_bytes(*b) as f64)
        .collect();
    // Independent server-side left multiplication by Rx(-90).
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let (x, y, z, w) = (vals[0], vals[1], vals[2], vals[3]);
    [h * (w + x), h * (x - w), h * (y + z), h * (z - y)]
}
fn closed(msg: Option<Vec<u8>>) {
    let s = msg.unwrap();
    assert_eq!(s.len(), 20);
    assert_eq!(s[3], 15);
    assert_eq!(s[13], 0);
    assert_eq!(s[18], 13)
}
#[test]
fn calibration_reads_distinct_frames_and_gain() {
    let fit = fit();
    assert!((fit.gain - std::f64::consts::FRAC_PI_2 / 3000.).abs() < 1e-10);
    assert!((fit.one_g - 1200.).abs() < 1e-9);
    let a = fit.rate([4, -3, 3007]).unwrap();
    assert!((a[0] - std::f64::consts::FRAC_PI_2).abs() < 1e-10);
    assert!(fit.rate([32767, 0, 0]).is_none());
    assert!(fit.rate([-32768, 0, 0]).is_none());
}
#[test]
fn calibration_rejects_bad_axis_wrong_gain_or_unknown_input() {
    let a = turn(H, NZ, [4, -3, 3007]);
    let b = turn(H, X, [4, 2997, 7]);
    assert!(Fit::train(a, a, b).is_none());
    assert!(Fit::train(a, b, turn(Z, NX, [-2996, -3, 7])).is_none());
    assert!(Fit::train(a, b, turn(Z, NX, [3404, -3, 7])).is_none());
    assert!(Turn::from_counts(hold(H), hold(H), 90., &[([4, -3, 3007], 0.01); 100]).is_none());
    assert!(Turn::from_counts(hold(H), hold(NZ), 60., &[([4, -3, 3007], 0.01); 100]).is_none());
    assert!(Rest::from_counts(&[(H, B); 4]).is_none());
    let mut noise = [(H, B); 100];
    noise[19].0 = X;
    assert!(Rest::from_counts(&noise).is_none());
    let t = Instant::now();
    assert!(Link::begin(t, Side::Left, ID, 7, 8, None, [1., 0., 0., 0.]).is_none());
    assert!(Link::begin(t, Side::Left, ID, 7, 8, Some(fit()), [0.; 4]).is_none());
    assert!(
        Link::begin(
            t,
            Side::Left,
            [0xff; 6],
            7,
            8,
            Some(fit()),
            [1., 0., 0., 0.]
        )
        .is_none()
    );
}
#[test]
fn no_output_without_approval_or_with_wrong_side() {
    let t = Instant::now();
    let (mut link, _) =
        Link::begin(t, Side::Right, ID, 7, 8, Some(fit()), [1., 0., 0., 0.]).unwrap();
    assert_eq!(link.reply(t, &[0, 0, 0, 15, 0, 1]), None);
    assert!(link.batch(t, controller(t), &batch(t, 0)).is_none());
    let v = link.reply(t, &fake_hello()).unwrap();
    assert_eq!(v[18], 14);
    assert!(link.reply(t, &[0, 0, 0, 15, 1, 1]).is_none());
    assert!(link.reply(t, &[0, 0, 0, 15, 0, 1]).is_none());
    let stop = link.batch(t, controller(t), &batch(t, 0)).unwrap();
    assert_eq!((stop[13], stop[18]), (0, 14));
}
#[test]
fn variable_tilt_replay_and_correct_wire() {
    let now = Instant::now();
    let mut l = start(now);
    assert!(l.batch(now, controller(now), &batch(now, 0)).is_none());
    for i in 1..=10 {
        let t = at(now, i * 100);
        let mut b = batch(now, i);
        for x in &mut b {
            let angle = (x.sequence - 10) as f64 * std::f64::consts::FRAC_PI_2 / 100.;
            x.gyro = [4, -3, 3007];
            x.acc = [
                0,
                (1200. * angle.cos()).round() as i16,
                (-1200. * angle.sin()).round() as i16,
            ];
        }
        let q = qfrom(&l.batch(t, controller(t), &b).unwrap());
        let a = (i as f64) * std::f64::consts::FRAC_PI_2 / 20.;
        assert!(
            (q[0] - a.cos()).abs() < 0.0001
                && (q[1] - a.sin()).abs() < 0.0001
                && q[2].abs() + q[3].abs() < 0.0001
        );
    }
    closed(l.stop());
    assert_eq!(l.stop(), None);
}
#[test]
fn any_unsafe_gap_retires_the_link_without_stale_packets() {
    let t = Instant::now();
    for n in 0..18 {
        let mut l = start(t);
        l.batch(t, controller(t), &batch(t, 0));
        let mut now = at(t, 100);
        let mut b = batch(t, 1);
        let mut h = controller(now);
        match n {
            0 => b[0].session = 10,
            1 => b[1].stream = 9,
            2 => b[0].sequence = 2,
            3 => b[4].batch_index = 2,
            4 => b[7].gyro_utc_ms += 2,
            5 => b[3].batch_count = 0,
            6 => b[3].acc = [32767, 0, 0],
            7 => b[7].gyro = [0, 0, -32768],
            8 => h.full = false,
            9 => h.at = t,
            10 => {
                b.pop();
            }
            11 => b.iter_mut().for_each(|p| p.gyro_tick = 1),
            12 => b.iter_mut().for_each(|p| p.gyro_utc_ms += 4),
            13 => b[7].received = t,
            14 => {
                now = at(t, 320);
                h.at = now
            }
            15 => b[9].utc_ms -= 1,
            16 => b.iter_mut().for_each(|p| {
                p.utc_ms += 80;
                p.gyro_utc_ms += 80
            }),
            _ => b[0].received = at(t, 101),
        }
        closed(l.batch(now, h, &b));
        assert_eq!(l.stop(), None);
        assert_eq!(l.batch(now, controller(now), &batch(t, 1)), None);
    }
}

#[test]
fn timer_retires_pose_when_source_stops_or_controller_stales() {
    let t = Instant::now();
    for n in 0..3 {
        let mut l = start(t);
        l.batch(t, controller(t), &batch(t, 0));
        let now = at(t, if n == 0 { 201 } else { 60 });
        let h = if n == 1 {
            controller(t)
        } else {
            controller(now)
        };
        closed(l.tick(now, h, n != 2));
        assert!(l.tick(now, controller(now), true).is_none());
    }
}
#[test]
fn one_real_loopback_peer_pair_only() {
    let fd = || {
        let s = UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert!(s.local_addr().unwrap().ip().is_loopback());
        assert_ne!(s.local_addr().unwrap().port(), 6969);
        s
    };
    let a = fd();
    let b = fd();
    a.connect(b.local_addr().unwrap()).unwrap();
    b.connect(a.local_addr().unwrap()).unwrap();
    let pass = |tx: &UdpSocket, rx: &UdpSocket, bytes: &[u8]| {
        let mut buf = [0; 512];
        assert_eq!(tx.send(bytes).unwrap(), bytes.len());
        let n = rx.recv(&mut buf).unwrap();
        buf[..n].to_vec()
    };
    let t = Instant::now();
    let (mut l, hello) =
        Link::begin(t, Side::Left, ID, 7, 8, Some(fit()), [1., 0., 0., 0.]).unwrap();
    let h = pass(&a, &b, &hello);
    assert_eq!(&h[..4], &[0, 0, 0, 3]);
    assert_eq!(&h[36..41], &[0, 0, 0, 22, 10]);
    let reg = l.reply(t, &pass(&b, &a, &fake_hello())).unwrap();
    let u = pass(&a, &b, &reg);
    assert_eq!(u[18], 13);
    assert_eq!(u[13], 1);
    let reply = pass(&b, &a, &[0, 0, 0, 15, 0, 1]);
    assert!(l.reply(t, &reply).is_none());
    assert!(l.batch(t, controller(t), &batch(t, 0)).is_none());
    for i in 1..=15 {
        let now = at(t, 100 * i);
        let packet = pass(
            &a,
            &b,
            &l.batch(now, controller(now), &batch(t, i)).unwrap(),
        );
        assert_eq!(u64::from_be_bytes(packet[4..12].try_into().unwrap()), 1 + i);
        let q = qfrom(&packet);
        assert!((q[0] - 1.).abs() < 1e-6 && q[1..].iter().all(|x| x.abs() < 1e-6));
    }
    let expiry = at(t, 1701);
    let result = pass(&a, &b, &l.tick(expiry, controller(expiry), true).unwrap());
    closed(Some(result));
    let t2 = at(t, 1810);
    assert!(l.reply(t2, &fake_hello()).is_none());
    assert!(l.batch(t2, controller(t2), &batch(t, 18)).is_none());
    a.set_nonblocking(true).unwrap();
    b.set_nonblocking(true).unwrap();
    let mut buf = [0u8; 32];
    assert_eq!(
        b.recv(&mut buf).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        a.recv(&mut buf).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    println!(
        "private_loopback=true registrations=1 orientation_datagrams=15 exits=1 stale_after=0"
    );
}

#[test]
fn no_automatic_recovery_or_late_reapproval() {
    let t = Instant::now();
    let (mut l, _) = Link::begin(t, Side::Left, ID, 7, 8, Some(fit()), [1., 0., 0., 0.]).unwrap();
    let mut bad = fake_hello();
    bad[63] = 1;
    assert!(l.reply(t, &bad).is_none());
    assert!(l.reply(t, &fake_hello()).is_some());
    closed(l.reply(at(t, 201), &[0, 0, 0, 15, 0, 1]));
    assert!(l.reply(at(t, 202), &fake_hello()).is_none());
    assert!(
        l.batch(at(t, 210), controller(at(t, 210)), &batch(t, 2))
            .is_none()
    );
    let (mut l, _) = Link::begin(t, Side::Left, ID, 7, 8, Some(fit()), [1., 0., 0., 0.]).unwrap();
    assert!(l.tick(t, controller(t), false).is_none());
    assert!(l.reply(t, &fake_hello()).is_none());
}

#[test]
fn no_bursts_or_old_backlog() {
    let t = Instant::now();
    let mut l = start(t);
    let now = at(t, 200);
    let drain: Vec<_> = (0..=2).flat_map(|i| batch(t, i)).collect();
    let p = l.batch(now, controller(now), &drain).unwrap();
    assert_eq!(u64::from_be_bytes(p[4..12].try_into().unwrap()), 2);
    assert_eq!(l.batch(now, controller(now), &[]), None);
    closed(l.batch(now, controller(now), &drain));
    let mut l = start(t);
    l.batch(t, controller(t), &batch(t, 0));
    for i in 1..=4 {
        let now = at(t, i * 155);
        let mut b = batch(t, i);
        for x in &mut b {
            x.received = now
        }
        let out = l.batch(now, controller(now), &b);
        if i < 4 {
            assert_eq!(out.unwrap().len(), 31)
        } else {
            closed(out)
        }
    }
}

#[test]
fn gravity_does_not_observe_yaw_or_grip_angle() {
    let t = Instant::now();
    let mut l = start(t);
    l.batch(t, controller(t), &batch(t, 0));
    for i in 1..=10 {
        let now = at(t, 100 * i);
        let mut b = batch(t, i);
        for p in &mut b {
            p.gyro = [3004, -3, 7]
        }
        let q = qfrom(&l.batch(now, controller(now), &b).unwrap());
        let a = (i as f64) * std::f64::consts::FRAC_PI_2 / 20.;
        assert!((q[0] - a.cos()).abs() < 1e-6 && (q[2] - a.sin()).abs() < 1e-6);
        assert!(q[1].abs() + q[3].abs() < 1e-6);
    }
}

#[test]
fn provisional_clock_constraints_and_startup_pose() {
    let t = Instant::now();
    for case in 0..7 {
        let mut l = start(t);
        let mut a = batch(t, 0);
        let mut b = batch(t, 1);
        match case {
            0 => a[0].acc = NX,
            1 => a[2].gyro = [3004, -3, 7],
            2 => b.iter_mut().for_each(|p| p.tick += 4),
            3 => b.iter_mut().for_each(|p| p.gyro_tick += 100000),
            4 => {
                b.pop();
                for p in &mut b {
                    p.batch_count = 9
                }
            }
            5 => b
                .iter_mut()
                .for_each(|p| p.received = t.checked_sub(Duration::from_millis(1)).unwrap()),
            _ => a.iter_mut().for_each(|p| {
                p.utc_ms = 0;
                p.gyro_utc_ms = 0
            }),
        }
        let first = l.batch(t, controller(t), &a);
        let now = at(t, 100);
        let next = l.batch(now, controller(now), &b);
        closed(first.or(next));
        assert_eq!(l.stop(), None)
    }
}

#[test]
fn synthetic_stationary_jitter_and_reversed_travel() {
    let mut rest = [(H, B); 100];
    for (i, p) in rest.iter_mut().enumerate() {
        let n = (i % 3) as i16 - 1;
        p.0[1] += n * 10;
        p.1[0] += n * 2;
    }
    let s = Rest::from_counts(&rest).unwrap();
    let mut sweep = [([4, -3, 3007], 0.01); 100];
    assert!(Turn::from_counts(s, hold(NZ), 90., &sweep).is_some());
    sweep[2].1 = f64::NAN;
    assert!(Turn::from_counts(s, hold(NZ), 90., &sweep).is_none());
    sweep[2].1 = 0.01;
    for v in sweep.iter_mut().take(6) {
        v.0[2] = -2993
    }
    assert!(Turn::from_counts(s, hold(NZ), 90., &sweep).is_none());
}

fn trial(t: Instant, start: [i16; 3], finish: [i16; 3], gyro: [i16; 3]) -> Vec<Pair> {
    (0..24)
        .flat_map(|i| batch(t, i))
        .map(|mut p| {
            let k = p.sequence;
            if (71..=170).contains(&k) {
                let a = (k - 70) as f64 * std::f64::consts::FRAC_PI_2 / 100.;
                p.acc = std::array::from_fn(|i| {
                    (f64::from(start[i]) * a.cos() + f64::from(finish[i]) * a.sin()).round() as i16
                });
                p.gyro = gyro;
            } else {
                p.acc = if k <= 70 { start } else { finish }
            }
            p
        })
        .collect()
}
#[test]
fn guided_trial_on_whole_batches_and_initial_pose() {
    let t = Instant::now();
    let a = trial(t, H, NZ, [4, -3, 3007]);
    let b = trial(t, H, X, [4, 2997, 7]);
    let c = trial(t, Z, NX, [3004, -3, 7]);
    let f = Fit::train(
        Turn::from_batches(&a, 6, 6, 90.).unwrap(),
        Turn::from_batches(&b, 6, 6, 90.).unwrap(),
        Turn::from_batches(&c, 6, 6, 90.).unwrap(),
    )
    .unwrap();
    let q = hold(H)
        .heading_reference([1., 0., 0.], [0., 0., -1.])
        .unwrap();
    let (mut l, _) = Link::begin(t, Side::Left, ID, 7, 8, Some(f), q).unwrap();
    l.reply(t, &fake_hello());
    l.reply(t, &[0, 0, 0, 15, 0, 1]);
    assert_eq!(l.drain(t, controller(t), true, &a[..10]), None);
    let now = at(t, 100);
    let got = qfrom(&l.drain(now, controller(now), true, &a[10..20]).unwrap());
    let z = rotate(got, [1., 0., 0.]);
    assert!((z[2] + 1.).abs() < 1e-6);
    let now = at(t, 200);
    closed(l.drain(now, controller(now), false, &a[20..30]));
    assert!(l.drain(now, controller(now), true, &a[20..30]).is_none());
    assert!(
        hold(H)
            .heading_reference([0., 1., 0.], [0., 0., -1.])
            .is_none()
    );
    assert!(
        hold(H)
            .heading_reference([1., 0., 0.], [0., -1., 0.])
            .is_none()
    );
    let rev = hold([0, -1200, 0])
        .heading_reference([1., 0., 0.], [0., 0., 1.])
        .unwrap();
    assert!(rotate(rev, [0., -1., 0.])[1] > 0.99999);
    assert!(rotate(rev, [1., 0., 0.])[2] > 0.99999);
    println!(
        "cross_axis_holdout_deg={:.8} synthetic_gain={:.9} synthetic_counts_per_g={:.1}",
        f.max_error_deg(),
        f.gyro_scale(),
        f.counts_per_g()
    );
}
#[test]
fn no_calibration_across_discontinuity() {
    let t = Instant::now();
    for case in 0..10 {
        let mut a = trial(t, H, NZ, [4, -3, 3007]);
        match case {
            0 => a[21].session += 1,
            1 => a[11].batch_count -= 1,
            2 => a[3].batch_index = 1,
            3 => a[33].tick += 1,
            4 => a[59].gyro_utc_ms += 4,
            5 => a[70].acc = [i16::MIN, 0, 0],
            6 => a[130].sequence += 1,
            7 => a[3].received = t + Duration::from_secs(8),
            8 => {
                a.pop();
            }
            _ => a.iter_mut().for_each(|p| p.batch_count = 0),
        }
        assert!(Turn::from_batches(&a, 6, 6, 90.).is_none());
    }
}

#[test]
fn irregular_delivery_does_not_set_the_gyro_scale() {
    let t = Instant::now();
    let mut runs = [
        trial(t, H, NZ, [4, -3, 3007]),
        trial(t, H, X, [4, 2997, 7]),
        trial(t, Z, NX, [3004, -3, 7]),
    ];
    let mut fits = Vec::new();
    for run in &mut runs {
        for pair in run.iter_mut() {
            let batch = (pair.sequence - 1) / 10;
            let dt = 101 * batch + batch / 2;
            let jitter = (batch * 7) % 29;
            pair.received = at(t, dt + jitter);
            pair.tick = 500 + dt;
            pair.gyro_tick = 700 + dt;
            pair.utc_ms = 1_800_000_000_000 + dt;
            pair.gyro_utc_ms = pair.utc_ms + u64::from(batch == 2);
        }
        fits.push(Turn::from_batches(run, 6, 6, 90.).unwrap());
    }
    let f = Fit::train(fits[0], fits[1], fits[2]).unwrap();
    assert!((f.gyro_scale() - std::f64::consts::FRAC_PI_2 / (3000. * 1.015)).abs() < 1e-10);
}

#[test]
fn strong_translational_acceleration_does_not_set_tilt() {
    let t = Instant::now();
    let mut l = start(t);
    l.drain(t, controller(t), true, &batch(t, 0));
    for i in 1..=12 {
        let now = at(t, i * 100);
        let mut b = batch(t, i);
        for x in &mut b {
            x.acc = [150, 1800, 0]
        }
        let q = qfrom(&l.drain(now, controller(now), true, &b).unwrap());
        assert!((q[0] - 1.).abs() < 1e-6 && q[1..].iter().all(|v| v.abs() < 1e-6))
    }
}

#[test]
fn synthetic_noise_and_batch_spacing_are_not_absolute_clock_claims() {
    let t = Instant::now();
    let mut a = trial(t, H, NZ, [4, -3, 3007]);
    for row in &mut a {
        let n = i16::try_from(row.sequence % 3).unwrap() - 1;
        row.acc[0] += n * 2;
        row.gyro[1] += n * 3;
    }
    let f = Fit::train(
        Turn::from_batches(&a, 6, 6, 90.).unwrap(),
        turn(H, X, [4, 2997, 7]),
        turn(Z, NX, [3004, -3, 7]),
    )
    .unwrap();
    assert!(f.max_error_deg() < 0.1);
    let mut lo = trial(t, H, NZ, [4, -3, 3007]);
    for x in &mut lo {
        x.gyro_tick *= 1000
    }
    // Independent, strictly increasing counters need not be milliseconds.
    assert!(Turn::from_batches(&lo, 6, 6, 90.).is_some());
    for x in lo.iter_mut().skip(10).take(10) {
        x.gyro_tick = 1;
    }
    assert!(Turn::from_batches(&lo, 6, 6, 90.).is_none());
}

#[test]
fn arm_cadence_peer_retires_when_utc_jumps_but_sequence_is_local_and_continuous() {
    let t = Instant::now();
    let mut l = start(t);
    assert!(l.drain(t, controller(t), true, &batch(t, 0)).is_none());
    let t1 = at(t, 100);
    assert!(l.drain(t1, controller(t1), true, &batch(t, 1)).is_some());
    let t3 = at(t, 300);
    let mut data = batch(t, 3);
    for p in &mut data {
        p.sequence -= 10;
    }
    closed(l.drain(t3, controller(t3), true, &data));
}
