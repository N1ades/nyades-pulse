//! Sensor values and clock domains below are invented. The tests exercise
//! foreground calibration, not motion capture from a watch.
use super::*;
use std::time::Duration;

/// Mixed early and late action. Stable waits are real inputs, not evidence
/// of a zero-degree turn, and must not be added to the motion integral.
pub(crate) fn paced(
    origin: Instant,
    i: u64,
    step: u64,
    relative: i64,
    batches: u64,
    degrees: f64,
) -> Vec<Pair> {
    let mut samples = make(origin, i, 0);
    let a = make(origin, step * 82, 0)[0].acc;
    let b = make(origin, if step == 2 { 246 } else { step * 82 + 70 }, 0)[0].acc;
    let gyro = make(origin, if step == 2 { 231 } else { step * 82 + 50 }, 0)[0].gyro;
    let base = [4, -3, 7];
    for (j, p) in samples.iter_mut().enumerate() {
        let theta = ((relative * 10 + j as i64 + 1) as f64 / (10 * batches) as f64).clamp(0., 1.)
            * degrees.to_radians();
        p.acc = std::array::from_fn(|k| {
            (f64::from(a[k]) * theta.cos() + f64::from(b[k]) * theta.sin()).round() as i16
        });
        p.gyro = if (0..batches as i64).contains(&relative) {
            std::array::from_fn(|k| {
                base[k]
                    + (f64::from(gyro[k] - base[k]) * 10. / batches as f64 * degrees / 90.).round()
                        as i16
            })
        } else {
            base
        };
    }
    samples
}
#[test]
fn arm_event_guide_replays_first_82_batches_without_a_made_up_tilt() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for i in 0..82 {
        let mut b = paced(t, i, 0, -1, 10, 90.);
        let ms = i * 1015 / 10;
        for p in &mut b {
            // Same extrema and lengths as the failing screenshot.
            // These are invented intervals and invented *stationary* vectors.
            let delta = u64::from(i % 10 == 1);
            p.utc_ms = 1_800_000_000_000 + ms - delta;
            p.gyro_utc_ms = 1_800_000_000_000 + ms;
            p.tick = 3000 + ms - delta;
            p.gyro_tick = 5000 + ms;
            let jitter = match i % 10 {
                1 => 42,
                2 => 45,
                3 => 2,
                _ => 0,
            };
            p.received = t + Duration::from_millis(ms + jitter);
        }
        let now = b[0].received + Duration::from_millis(78);
        let got = c.ingest(now, &b);
        assert!(matches!(got, Ok(None)), "batch {i}: {:?}", got);
    }
    assert_eq!(c.cue().0, 0);
    assert_eq!(c.cue().1, Phase::Still);
    let status = c.timing().lines().join(" ");
    for k in [
        "82 batches, n 10",
        "UTC A/G 100..103 / 101..102 ms",
        "offset max 1 ms",
        "Tick A/G 100..103 / 101..102",
        "PC 58..143 ms",
        "age 78 ms",
        "drift 45 ms",
    ] {
        assert!(status.contains(k), "{status}");
    }
}
#[test]
fn arm_event_guide_three_turns_are_not_tied_to_an_8200ms_deadline() {
    let t = Instant::now();
    let mut i = 0;
    let mut c = Capture::new((7, 8));
    for (step, wait, sweep) in [(0, 13, 5), (1, 119, 20), (2, 34, 40)] {
        for k in 0..wait + sweep + 14 {
            let b = paced(t, i, step, k as i64 - wait as i64, sweep, 90.);
            if let Some(report) = c.ingest(b[0].received, &b).unwrap() {
                assert_eq!(step, 2);
                assert!(report.has_case_axes());
                assert!(report.max_error < 0.25);
                return;
            }
            i += 1;
        }
    }
    panic!("The three correctly labelled turns must finish outside the old windows");
}
pub(crate) fn make(origin: Instant, i: u64, fault: u8) -> Vec<Pair> {
    let ms = i * 100;
    // Run the control turn later so existing encrypted 25-second
    // fixtures still exercise long streams, including their final hold.
    let leg = (ms / 8200).min(2);
    let offset = if leg == 2 {
        ms.saturating_sub(18_100)
    } else {
        ms % 8200
    };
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
                gyro_utc_ms: 1_800_000_000_000 + ms + (i % 2) * u64::from(i < 241),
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
            assert_eq!(
                step,
                if i < 65 {
                    0
                } else if i < 147 {
                    1
                } else {
                    2
                }
            );
            let want = match i {
                0..=4 | 65..=86 | 147..=168 => Phase::Prepare,
                5..=49 | 87..=131 | 169..=230 => Phase::Still,
                50..=59 | 132..=141 | 231..=240 => Phase::Turn,
                _ => Phase::Hold,
            };
            assert_eq!(stage, want, "batch {i}");
            assert!(left > 0 && left <= IDLE_MS);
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
                if fault == 2 && (231..241).contains(&i) {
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
        assert!(
            !failed,
            "Movement mistakes can be corrected without a new radio session"
        );
        match fault {
            1 => assert_eq!(capture.progress().issue, Some(Issue::Position)),
            2 => assert_eq!(capture.progress().issue, Some(Issue::Control)),
            3 => assert_eq!(capture.cue().0, 0),
            _ => unreachable!(),
        }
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
        let mut batch = make(origin, if i >= 164 { i + 3 } else { i }, 0);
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

struct Run {
    c: Capture,
    t: Instant,
    i: u64,
}
impl Run {
    fn new() -> Self {
        Self {
            c: Capture::new((7, 8)),
            t: Instant::now(),
            i: 0,
        }
    }
    fn batch(&mut self, step: u64, k: i64, span: u64, degrees: f64) -> Option<Report> {
        let v = paced(self.t, self.i, step, k, span, degrees);
        self.i += 1;
        self.c.ingest(v[0].received, &v).unwrap()
    }
    fn leg(&mut self, step: u64, span: u64, degrees: f64) -> Option<Report> {
        for k in -12..span as i64 + 8 {
            if let Some(r) = self.batch(step, k, span, degrees) {
                return Some(r);
            }
        }
        None
    }
}
#[test]
fn natural_guide_stable_endpoint_is_enough_no_need_to_chase_a_mark() {
    let mut r = Run::new();
    for k in -12..8 {
        assert!(r.batch(0, k, 10, 90.).is_none());
    }
    for _ in 0..8 {
        let mut b = paced(r.t, r.i, 0, 20, 10, 72.);
        for row in &mut b {
            row.gyro = [4, -3, 7];
        }
        r.i += 1;
        assert!(r.c.ingest(b[0].received, &b).unwrap().is_none());
    }

    assert_eq!(r.c.cue().0, 1);
    assert!((r.c.progress().done[0].unwrap() - 72.).abs() < 0.1);
    // Continuing after a usable rest is not a new gesture.
    for k in 8..18 {
        assert!(r.batch(0, k, 10, 90.).is_none());
    }
    assert_eq!(r.c.cue().0, 1);
    assert!(!r.c.retry(0), "stale Retry must not clear the next step");
    assert!(r.leg(1, 10, 90.).is_none());
    assert!(r.leg(2, 10, 90.).unwrap().has_case_axes());
}
#[test]
fn natural_guide_too_long_does_not_consume_return_or_erase_other_steps() {
    let mut r = Run::new();
    assert!(r.leg(0, 10, 90.).is_none());
    assert_eq!(r.c.cue().0, 1);
    assert!(r.leg(1, 10, 128.).is_none());
    let saved = r.c.progress().done[0];
    assert!(saved.is_some());
    assert_eq!(r.c.cue().1, Phase::Retry);
    assert_eq!(r.c.progress().issue, Some(Issue::Long));
    assert!((r.c.progress().angle.unwrap() - 128.).abs() < 0.1);
    for _ in 0..10 {
        r.batch(1, 20, 10, 128.);
    }
    assert_eq!(r.c.cue().0, 1);
    assert!(r.c.retry(1));
    assert_eq!(r.c.progress().done[0], saved);
    assert!(r.leg(1, 12, 90.).is_none());
    assert_eq!(r.c.cue().0, 2);
    assert!(r.leg(2, 15, 130.).is_none());
    assert_eq!(r.c.progress().issue, Some(Issue::Long));
    assert!(r.c.retry(2));
    assert!(r.leg(2, 10, 90.).unwrap().max_error < 0.25);
}
#[test]
fn arm_event_guide_same_axis_reverse_or_short_gyro_never_accepted() {
    let mut r = Run::new();
    assert!(r.leg(0, 10, 90.).is_none());
    assert!(r.leg(0, 10, 90.).is_none());
    assert_eq!(r.c.progress().issue, Some(Issue::Axis));
    assert_eq!(r.c.cue().0, 1);
    assert!(r.c.retry(1));
    assert!(r.leg(0, 10, 70.).is_none());
    assert_eq!(r.c.progress().issue, Some(Issue::Axis));
    for v in [2, 3, 4] {
        assert!(r.c.retry(1));
        for k in -12..18 {
            let mut rows = paced(r.t, r.i, 1, k, 10, 90.);
            if (0..10).contains(&k) {
                for z in &mut rows {
                    match v {
                        2 if k > 5 => z.gyro[1] = -3003,
                        3 => z.gyro[1] = 1497,
                        4 => z.gyro = [4, -3, 7],
                        _ => (),
                    }
                }
            }
            r.i += 1;
            assert!(r.c.ingest(rows[0].received, &rows).unwrap().is_none());
        }
        assert_eq!(r.c.cue().0, 1);
        assert!(matches!(
            r.c.progress().issue,
            Some(Issue::Bend | Issue::Tilt | Issue::NoMotion | Issue::Control)
        ));
    }
}
#[test]
fn arm_event_guide_spike_early_end_unsteady_and_fast_motion_are_not_a_report() {
    {
        let (span, issue) = (2, Issue::TooFast);
        let mut r = Run::new();
        r.leg(0, span, 90.);
        assert_eq!(r.c.progress().issue, Some(issue), "span {span}");
        assert_eq!(r.c.cue().0, 0);
    }
    let mut r = Run::new();
    for k in 0..40 {
        let mut rows = paced(r.t, r.i, 0, -1, 10, 90.);
        rows[2].acc[1] += if k % 2 == 0 { 100 } else { -100 };
        r.i += 1;
        assert!(r.c.ingest(rows[0].received, &rows).unwrap().is_none());
    }
    assert_eq!(r.c.cue().1, Phase::Prepare);
    assert_eq!(r.c.progress().issue, Some(Issue::Still));
    for k in -12..12 {
        assert!(r.batch(0, k, 10, 90.).is_none());
    }
    assert_eq!(r.c.cue().1, Phase::Hold);
    for k in 12..88 {
        let mut rows = paced(r.t, r.i, 0, k, 10, 90.);
        rows[1].gyro[2] += 1300;
        r.i += 1;
        assert!(r.c.ingest(rows[0].received, &rows).unwrap().is_none());
    }
    assert_eq!(r.c.cue().0, 0);
    // Still moving, no clean endpoint. A fabricated "too slow" is
    // neither proof of a fault nor a reason to clear the beginning.
    assert_ne!(r.c.cue().1, Phase::Retry);
    for k in 88..98 {
        assert!(r.batch(0, k, 10, 90.).is_none());
    }
    assert_eq!(r.c.cue().0, 0, "later rest did not erase the bad turn");
    assert_eq!(r.c.cue().1, Phase::Retry);
}
#[test]
fn arm_event_guide_idle_has_a_bounded_ring_and_stops_even_with_an_unstable_forearm() {
    for unstable in [false, true] {
        let mut r = Run::new();
        for i in 0..=600 {
            let mut b = paced(r.t, i, 0, -1, 10, 90.);
            if unstable {
                b[0].acc[0] = 900;
            }
            let result = r.c.ingest(b[0].received, &b);
            if i == 600 {
                assert!(result.unwrap_err().contains("60 s"));
                assert!(r.c.0.is_none());
            } else {
                assert!(matches!(result, Ok(None)));
                assert!(r.c.0.as_ref().unwrap().raw.len() <= 70);
            }
        }
    }
}
#[test]
fn arm_event_guide_malformed_companion_of_last_batch_revokes_private_fit() {
    let mut r = Run::new();
    for i in 0..246 {
        let b = make(r.t, i, 0);
        assert!(r.c.ingest(b[0].received, &b).unwrap().is_none());
    }
    let mut last = make(r.t, 246, 0);
    last.extend(make(r.t, 247, 0));
    last[18].gyro[1] = i16::MIN;
    assert!(r.c.ingest(last[19].received, &last).is_err());
}

#[test]
fn arm_event_guide_intermediate_axes_and_outlier_do_not_disappear_in_the_fit() {
    for mode in 0..4 {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        for i in 0..=70 {
            let mut rows = make(t, i, 0);
            match mode {
                0 if (52..56).contains(&i) => {
                    for p in &mut rows {
                        p.acc = if i % 2 == 0 {
                            [1200, 0, 0]
                        } else {
                            [-1200, 0, 0]
                        };
                    }
                }
                1 if (52..56).contains(&i) => {
                    // Gradual path drift. Adjacent axes differ by less than
                    // 12 degrees; they do not agree with the endpoint plane.
                    for p in &mut rows {
                        let phi = ([10., 20., 20., 10.][(i - 52) as usize] as f64).to_radians();
                        let x = f64::from(p.acc[2]);
                        p.acc[2] = (x * phi.cos()).round() as i16;
                        p.acc[0] = (x * phi.sin()).round() as i16;
                    }
                }
                2 if (52..56).contains(&i) => {
                    for (j, p) in rows.iter_mut().enumerate() {
                        p.acc = if j % 2 == 0 {
                            [0, 1200, 0]
                        } else {
                            [0, -1200, 0]
                        };
                    }
                }
                3 if i == 56 => {
                    for p in &mut rows {
                        p.acc = [0, -100, -1196];
                    }
                }
                _ => (),
            }
            assert!(c.ingest(rows[0].received, &rows).unwrap().is_none());
        }
        assert_eq!(c.cue().0, 0, "bad path {mode} must not be recorded");
        assert_eq!(c.cue().1, Phase::Retry, "bad path {mode} must be retryable");
    }
}
#[test]
fn arm_event_guide_spike_before_fast_motion_cannot_pad_its_duration() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for i in 0..22 {
        let mut b = paced(t, i, 0, i as i64 - 12, 2, 90.);
        if i == 10 {
            b[0].gyro[2] += 40;
        }
        assert!(c.ingest(b[0].received, &b).unwrap().is_none());
    }
    assert_eq!(c.cue().0, 0);
    assert_eq!(c.progress().issue, Some(Issue::TooFast));
}
#[test]
fn arm_event_guide_brief_overshoot_must_not_ask_for_more_after_a_reversal() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for i in 0..31 {
        let mut b = paced(t, i, 0, i as i64 - 10, 10, 75.);
        if i == 19 {
            for p in &mut b {
                p.acc = [0, -125, -1193];
            }
        }
        assert!(c.ingest(b[0].received, &b).unwrap().is_none());
    }
    assert_eq!(c.cue().0, 0);
    assert_eq!(c.cue().1, Phase::Retry);
}

#[test]
fn arm_event_guide_both_clocks_must_span_500ms_for_each_rest() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for i in 0..=66 {
        let mut b = make(t, i, 0);
        for p in &mut b {
            p.gyro_utc_ms = p.utc_ms + u64::from(i == 0 || i == 60);
        }
        assert!(c.ingest(b[0].received, &b).unwrap().is_none());
        match i {
            5 => assert_eq!(c.cue().1, Phase::Prepare),
            6 => assert_eq!(c.cue().1, Phase::Still),
            65 => assert_eq!(c.cue().0, 0),
            66 => assert_eq!(c.cue().0, 1),
            _ => (),
        }
    }
}
#[test]
fn natural_guide_uses_observed_reference_without_rounding_to_90() {
    for (a, accepted) in [
        (24., false),
        (65., true),
        (86.8, true),
        (87.2, true),
        (90., true),
        (92.8, true),
        (93.04, true),
        (93.2, true),
        (103., true),
        (132., false),
    ] {
        let mut r = Run::new();
        assert!(r.leg(0, 10, a).is_none());
        assert_eq!(
            r.c.cue().0,
            usize::from(accepted),
            "{a}: {:?}",
            r.c.progress()
        );
        if accepted {
            assert!(
                (r.c.0.as_ref().unwrap().turns[0]
                    .unwrap()
                    .reference_degrees()
                    - a)
                    .abs()
                    < 0.1
            );
        }
    }
}
#[test]
fn arm_event_guide_any_missing_data_on_retry_revokes_the_whole_owner() {
    for kind in 0..3 {
        let mut r = Run::new();
        r.leg(0, 10, 90.);
        r.leg(1, 10, 128.);
        assert_eq!(r.c.cue().1, Phase::Retry);
        let mut b = paced(r.t, r.i, 1, -1, 10, 90.);
        for p in &mut b {
            match kind {
                0 => p.session += 1,
                1 => p.stream += 1,
                _ => p.sequence += 10,
            }
        }
        assert!(r.c.ingest(b[0].received, &b).is_err());
        assert!(!r.c.retry(1));
        assert!(r.c.0.is_none());
    }
}

#[test]
fn arm_event_guide_partial_control_requires_signed_gyro_and_still_end() {
    for fault in 0..4 {
        let mut passed = false;
        let mut r = Run::new();
        r.leg(0, 10, 90.);
        r.leg(1, 10, 90.);
        for k in -12..18 {
            let mut rows = paced(r.t, r.i, 2, k, 10, 72.);
            if (0..10).contains(&k) {
                for p in &mut rows {
                    match fault {
                        1 => p.gyro = [4, 2397, 7],
                        2 => p.gyro = [-2396, -3, 7],
                        _ => (),
                    }
                }
            }
            if k >= 10 && fault == 3 {
                rows[1].gyro[2] += 1300;
                rows[2].gyro[2] -= 1300;
            }
            r.i += 1;

            if let Some(report) = r.c.ingest(rows[0].received, &rows).unwrap() {
                assert!(report.has_case_axes());
                passed = true;
                break;
            }
        }
        let p = r.c.progress();
        assert_eq!(passed, fault == 0, "case {fault}: {p:?}");
        if fault != 0 {
            assert!(
                matches!(p.issue, Some(Issue::Control | Issue::Axis | Issue::Still)),
                "{p:?}"
            );
        }
    }
}

#[test]
fn patient_six_second_boundary_cannot_cancel_held_out_check() {
    let mut r = Run::new();
    r.leg(0, 10, 90.);
    r.leg(1, 10, 90.);
    assert!(r.leg(2, 64, 72.).unwrap().has_case_axes());
}

#[path = "trial_batch_tests.rs"]
mod batch;
#[path = "trial_drift_tests.rs"]
pub(crate) mod drift;
#[path = "trial_natural_tests.rs"]
mod natural;
#[path = "trial_noise_tests.rs"]
pub(crate) mod noise;
#[path = "trial_rate_tests.rs"]
pub(crate) mod rate;

// Invented batches with exact 100 ms clocks. A full, quiet first pose,
// a two-second turn and a switchable inertial tail. No sensor logs.
pub(crate) fn plateau(t: Instant, i: u64, fault: u8) -> Vec<Pair> {
    let a = if fault == 5 { 35. } else { 90. };
    let mut batch = paced(t, i, 0, i as i64 - 10, 20, a);
    for (j, p) in batch.iter_mut().enumerate() {
        p.gyro_utc_ms = p.utc_ms;
        if i < 10 {
            if fault != 2 {
                p.gyro[2] += if j % 2 == 0 { 1 } else { -1 };
            }
        } else if i < 30 {
            p.gyro[2] = 107;
        } else {
            match fault {
                1 => p.gyro[2] += 3, // nonzero residual just inside the quiet band
                2 if (i - 30) % 6 == 0 && j == 4 => p.gyro[2] += 16, // undiluted peak exceeds 0.05 rad/s; +2 is covered separately
                3 if j == 3 => p.acc[0] += 150,
                4 | 5 => p.gyro[2] += 1,
                6 => p.gyro[2] += 100,
                7 => p.gyro[2] += 10,
                8 => p.acc[0] += if i % 2 == 0 { 38 } else { -38 },
                _ => (),
            }
        }
    }
    batch
}
#[test]
fn feedback_stable_nonzero_bias_is_not_an_endless_hold_or_a_forged_fit() {
    for fault in [1, 2] {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        for i in 0..90 {
            let b = plateau(t, i, fault);
            assert!(c.ingest(b[0].received, &b).unwrap().is_none());
        }
        assert_eq!(c.cue().0, 0);
        assert_eq!(c.cue().1, Phase::Retry, "fault={fault} {:?}", c.progress());
        assert_eq!(c.progress().done, [None; 2]);
    }
}
#[test]
fn feedback_stable_partial_remains_a_partial_after_a_long_identical_rest() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    for i in 0..147 {
        let b = plateau(t, i, 5);
        assert!(c.ingest(b[0].received, &b).unwrap().is_none());
        if i == 36 || i == 146 {
            assert_eq!(
                c.progress().issue,
                Some(Issue::Short),
                "i={i} {:?}",
                c.progress()
            );
            assert_eq!(c.cue().0, 0);
        }
    }
}

#[test]
fn feedback_stable_valid_ending_decided_once_and_bad_ones_explain_their_gate() {
    for (fault, gate) in [
        (0, None),
        (4, None),
        (1, Some(RestGate::Drift)),
        (2, Some(RestGate::Noise)),
        (3, Some(RestGate::Gravity)),
        (6, Some(RestGate::Rotation)),
        (8, Some(RestGate::Tilt)),
    ] {
        let t = Instant::now();
        let mut c = Capture::new((7, 8));
        let mut decision = None;
        for i in 0..475 {
            let b = plateau(t, i, fault);
            assert!(c.ingest(b[0].received, &b).unwrap().is_none());
            if i == 36 || i == 130 || i == 474 {
                if let Some(gate) = gate {
                    if gate != RestGate::Tilt || i == 36 {
                        assert_eq!(
                            c.progress().gate,
                            gate,
                            "fault={fault}/{i} {:?}",
                            c.progress()
                        );
                    }
                    assert_eq!(c.cue().0, 0);
                    if matches!(fault, 1 | 2 | 6) && i >= 130 {
                        assert_eq!(c.cue().1, Phase::Retry);
                    }
                } else {
                    assert_eq!(c.cue().0, 1);
                    let turn = c.0.as_ref().unwrap().turns[0].unwrap();
                    let proof = (turn.raw, turn.reference_degrees());
                    assert_eq!(*decision.get_or_insert(proof), proof);
                }
            }
        }
        assert_eq!(c.cue().0, usize::from(gate.is_none()));
    }
}
#[test]
fn feedback_no_live_readout_before_rest_after_rejection_or_on_stale_input() {
    let t = Instant::now();
    let mut c = Capture::new((7, 8));
    assert!(!c.fresh(t));
    for i in 0..49 {
        let b = plateau(t, i, 1);
        let at = b[0].received;
        assert!(c.ingest(at, &b).unwrap().is_none());
        assert!(c.fresh(at));
        assert!(!c.fresh(at + Duration::from_millis(201)));
        assert!(!c.fresh(at - Duration::from_millis(1)));
        let v = c.progress().tilt;
        if i <= 4 || i >= 43 {
            assert_eq!(v, None);
        }
        if i == 14 {
            assert!((v.unwrap() - 20.5).abs() < 0.3);
        }
        if i == 25 {
            assert!((v.unwrap() - 70.).abs() < 0.3);
        }
    }
    assert!(c.retry(0));
    assert_eq!(c.progress().tilt, None);
}
