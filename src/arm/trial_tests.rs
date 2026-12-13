//! Sensor values and clock domains below are invented. The tests exercise
//! foreground calibration, not motion capture from a watch.
use super::*;
use std::time::Duration;
pub(crate) fn make(origin: Instant, i: u64, fault: u8) -> Vec<Pair> {
    let ms = i * 100;
    let leg = ms / 8200;
    let offset = ms % 8200;
    let (a, b, gyro) = match if fault == 1 && leg == 2 { 1 } else { leg } {
        0 => ([0, 1200, 0], [0, 0, -1200], [4, -3, 3007]),
        1 => ([0, 1200, 0], [1200, 0, 0], [4, 2997, 7]),
        _ => ([0, 0, -1200], [1200, 0, 0], [3004, -3, 7]),
    };
    (0u16..10)
        .map(|k| {
            let moving = (5000..6000).contains(&offset);
            let angle = ((offset as f64 + 10. * f64::from(k) - 4990.) / 1000.).clamp(0., 1.)
                * std::f64::consts::FRAC_PI_2;
            let acc = std::array::from_fn(|j| {
                (f64::from(a[j]) * angle.cos() + f64::from(b[j]) * angle.sin()).round() as i16
            });
            Pair {
                session: 7,
                stream: 8,
                sequence: i * 10 + u64::from(k) + 1,
                received: origin + Duration::from_millis(ms),
                tick: 1000 + ms,
                gyro_tick: 2000 + ms,
                utc_ms: 1_800_000_000_000 + ms,
                gyro_utc_ms: 1_800_000_000_000 + ms + i % 2,
                batch_index: k,
                batch_count: 10,
                acc,
                gyro: if moving { gyro } else { [4, -3, 7] },
            }
        })
        .collect()
}
#[test]
fn foreground_three_independent_right_angles_use_only_the_third_for_validation() {
    let t = Instant::now();
    let mut capture = Capture::new((7, 8));
    let mut report = None;
    for i in 0..=246 {
        let v = make(t, i, 0);
        let now = v[0].received;
        report = capture.ingest(now, &v).unwrap();
        if i < 246 {
            assert!(report.is_none());
            let (step, stage, left) = capture.cue();
            assert_eq!(step, i as usize / 82);
            let want = match i % 82 {
                0..=29 => Phase::Prepare,
                30..=41 => Phase::Still,
                42..=69 => Phase::Turn,
                _ => Phase::Hold,
            };
            assert_eq!(stage, want);
            assert!(left > 0 && left <= 3000);
        }
    }
    assert!(report.unwrap().max_error < 0.1);
    assert!(capture.ingest(t, &[]).is_err());
}
#[test]
fn third_duplicate_axis_or_wrong_gyro_gain_never_produces_a_report() {
    for fault in [1, 2, 3] {
        let t = Instant::now();
        let mut capture = Capture::new((7, 8));
        let mut failed = false;
        for i in 0..=246 {
            let mut rows = make(t, i, fault);
            for p in &mut rows {
                if fault == 2 && (214..224).contains(&i) {
                    p.gyro[0] /= 2;
                }
                if fault == 3 {
                    p.acc = [0, 1200, 0];
                }
            }
            match capture.ingest(rows[0].received, &rows) {
                Ok(None) => {}
                Ok(Some(_)) => panic!("fabricated calibration"),
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        assert!(failed);
    }
}
#[test]
fn aborts_on_sequence_stamp_member_clipping_drift_timing_owner_and_source_loss() {
    let t = Instant::now();
    for mode in 0..14 {
        let mut capture = Capture::new((7, 8));
        assert!(capture.ingest(t, &make(t, 0, 0)).is_ok());
        let mut r = make(t, 1, 0);
        let mut now = r[0].received;
        match mode {
            0 => r[0].session = 999,
            1 => r[9].stream = 0,
            2 => r[0].sequence = 20,
            3 => r[2].batch_index = 4,
            4 => r[3].batch_count = 8,
            5 => r[0].acc[2] = i16::MIN,
            6 => r[2].gyro[2] = i16::MAX,
            7 => r[0].tick += 30,
            8 => r[0].gyro_utc_ms += 4,
            9 => {
                r.pop();
            }
            10 => {
                r.clear();
                now = t + Duration::from_millis(201);
            }
            11 => now = t + Duration::from_millis(302),
            12 => now = t,
            _ => r[7].received = t,
        }
        assert!(capture.ingest(now, &r).is_err(), "rejected {mode}");
        let correct = make(t, 1, 0);
        assert!(capture.ingest(correct[0].received, &correct).is_err());
    }
}
#[test]
fn accepts_full_multi_batch_drains_never_half_a_batch() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    let mut report = None;
    for i in (0..=246).step_by(2) {
        let mut data = make(t, i, 0);
        if i < 246 {
            data.extend(make(t, i + 1, 0));
        }
        report = c.ingest(data.last().unwrap().received, &data).unwrap();
    }
    assert!(report.is_some());
}

#[test]
fn arm_cadence_rejects_joint_loss_with_reconstructed_sequential_numbers() {
    for gap in [1u64, 35, 53, 75, 147, 238] {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        let mut rejected = false;
        for i in 0..=246 {
            if i == gap {
                continue;
            }
            let mut rows = make(t, i, 0);
            if i > gap {
                for row in &mut rows {
                    row.sequence -= 10;
                }
            }
            match c.ingest(rows[0].received, &rows) {
                Ok(None) => {}
                Ok(Some(_)) => panic!("joint loss accepted at {gap}"),
                Err(reason) => {
                    assert!(
                        reason == CLOCK || reason.starts_with("U05") || reason.starts_with("H04")
                    );
                    rejected = true;
                    break;
                }
            }
        }
        assert!(rejected);
    }
}

#[test]
fn arm_clock_accepts_monotonic_unknown_tick_units_with_measured_batch_dimensions() {
    let t = Instant::now();
    for (a, g) in [(1, 1), (1000, 1000), (10, 1000)] {
        let mut c = Capture::new((7, 8));
        for i in 0u64..=16 {
            let mut v = make(t, i, 0);
            let ms = (1015 * i) / 10;
            let host = ms + (51 * i / 16);
            for r in &mut v {
                r.received = t + Duration::from_millis(host);
                r.utc_ms = 1_800_000_000_000 + ms;
                r.gyro_utc_ms = r.utc_ms + u64::from(i == 5);
                r.tick = 500 + ms * a;
                r.gyro_tick = 700 + ms * g;
            }
            assert!(
                c.ingest(v[0].received, &v).is_ok(),
                "tick ratio {a}:{g} batch {i}"
            );
        }
    }
}
#[test]
fn arm_clock_tick_scale_does_not_change_the_integral_or_holdout() {
    let t = Instant::now();
    for (a, g) in [(1000, 1000), (1000, 1), (10, 1000000)] {
        let mut c = Capture::new((7, 8));
        let mut report = None;
        for i in 0..=246 {
            let mut rows = make(t, i, 0);
            for p in &mut rows {
                p.tick *= a;
                p.gyro_tick *= g;
            }
            report = c.ingest(rows[0].received, &rows).unwrap();
        }
        assert!(report.unwrap().max_error < 0.1);
    }
}

#[test]
fn arm_clock_reasons_are_specific_and_summary_is_only_differences() {
    let t = Instant::now();
    for (mode, reason) in [
        "T01", "T02", "U03", "U04", "U02", "H01", "H02", "H04", "U05", "B03", "B02", "U07", "H05",
    ]
    .iter()
    .enumerate()
    {
        let mut c = Capture::new((7, 8));
        c.ingest(t, &make(t, 0, 0)).unwrap();
        let u = make(t, 1, 0);
        c.ingest(u[0].received, &u).unwrap();
        let mut x = make(t, 2, 0);
        let mut now = x[0].received;
        for p in &mut x {
            match mode {
                0 => p.tick = u[0].tick,
                1 => p.gyro_tick = u[0].gyro_tick - 1,
                2 => {
                    p.utc_ms = u[0].utc_ms;
                    p.gyro_utc_ms = u[0].gyro_utc_ms;
                }
                3 => {
                    p.utc_ms = u[0].utc_ms + 1;
                    p.gyro_utc_ms = u[0].gyro_utc_ms;
                }
                4 => p.gyro_utc_ms += 2,
                5 => now = t + Duration::from_millis(330),
                6 => now = t + Duration::from_millis(402),
                7 => {
                    p.received = t + Duration::from_millis(301);
                    now = p.received;
                }
                8 => {
                    p.utc_ms += 105;
                    p.gyro_utc_ms += 105;
                }
                10 => p.batch_count = 9,
                11 => {
                    p.utc_ms += 64;
                    p.gyro_utc_ms += 64;
                }
                12 => {
                    p.utc_ms += 99;
                    p.gyro_utc_ms += 99;
                }
                _ => {}
            }
        }
        if mode == 5 {
            x.clear();
        }
        if mode == 9 || mode == 10 {
            x.pop();
        }
        if mode == 12 {
            // At most a full 200ms UTC per interval; induce drift from
            // receiving the two endpoints early, not by guessing tick units.
            let mut c2 = Capture::new((7, 8));
            c2.ingest(t, &make(t, 0, 0)).unwrap();
            let mut b = make(t, 1, 0);
            for p in &mut b {
                p.received = t;
            }
            c2.ingest(t, &b).unwrap();
            c = c2;
            for p in &mut x {
                p.received = t;
            }
            now = t;
        }
        let err = c.ingest(now, &x).unwrap_err();
        assert!(err.starts_with(reason), "{mode} {err}");
        let summary = c.timing().lines().join(" ");
        assert!(
            !summary.contains("1800000000")
                && !summary.contains("session")
                && !summary.contains("stream")
        );
        assert!(summary.contains("UTC A/G") && summary.contains("Tick A/G"));
    }
}

#[test]
fn arm_clock_complete_trial_across_offset_reversal_and_different_tick_units() {
    // Synthetic motion. Only the aggregate timing of the first 17 pairs
    // models the short probe: 1624 ms on the device, 1675 ms at the PC.
    // The remaining turns are predictions, not a physical calibration.
    let origin = Instant::now();
    let mut capture = Capture::new((7, 8));
    let mut report = None;
    for i in 0_u64..=243 {
        let ms = i * 1015 / 10;
        let mut batch = make(origin, (i / 81) * 82 + i % 81, 0);
        let host = ms + ((i % 17) * 51 / 16);
        let offset = match i {
            5 | 40 | 90 => 1,
            41 | 89 => -1,
            _ => 0,
        };
        for p in &mut batch {
            p.sequence = i * 10 + u64::from(p.batch_index) + 1;
            p.received = origin + Duration::from_millis(host);
            p.utc_ms = 1_800_000_000_000 + ms;
            p.gyro_utc_ms = p.utc_ms.checked_add_signed(offset).unwrap();
            p.tick = 50_000 + ms * 1_000;
            p.gyro_tick = 500 + i;
        }
        let now = batch[0].received + Duration::from_millis(8);
        report = capture.ingest(now, &batch).unwrap();
        assert_eq!(report.is_some(), i == 243);
    }
    let report = report.unwrap();
    assert!(report.has_case_axes());
    assert!(report.errors_deg().iter().all(|v| *v < 0.1));
    assert_eq!(capture.timing().batches, 244);
}
