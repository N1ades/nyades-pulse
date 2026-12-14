use super::super::tests::{pose, rows};
use super::*;
fn watch(at: Instant, p: Pose, offset: V) -> Waist {
    Waist {
        at,
        epoch: p.epoch,
        pos: add(p.head, offset),
    }
}
#[test]
fn an_independent_waist_is_a_soft_shift_never_a_rigid_spine() {
    let at = Instant::now();
    let p = pose(at, [0.30, 1.34, -0.43]);
    let w = watch(at, p, [-0.34, -0.63, 0.12]);
    let mut baseline = Estimator::default();
    let old = baseline.render(at, p, false).unwrap();
    let mut test = Tracker::default();
    let bare = test.advance(at, p, false, None);
    assert_eq!(bare.baseline.unwrap().estimate, old.estimate);
    assert_eq!(bare.diagnostic.views[1].state, ViewState::NeedsWaist);
    let with = test.advance(at, p, false, Some(w));
    let b = with.torso.unwrap();
    let a = with.baseline.unwrap();
    assert_eq!(a.estimate, old.estimate);
    assert_eq!(with.diagnostic.views[1].state, ViewState::Inferred);
    assert_eq!(with.optical().unwrap().estimate, b.estimate);
    let d = len(sub(a.shoulder, b.shoulder));
    assert!(d > 0.005 && d <= 0.025_001, "shift {d}");
    let later = at + Duration::from_millis(81);
    let mut q = p;
    q.at = later;
    let lost = test.advance(later, q, false, Some(w));
    assert!(lost.torso.is_none());
    assert_eq!(lost.baseline.unwrap().estimate, old.estimate);
    let wrong = Waist {
        at: later,
        epoch: 90,
        ..w
    };
    assert!(test.advance(later, q, false, Some(wrong)).torso.is_none());
}

#[test]
fn both_mirror_sides_survive_many_identical_eligible_frames() {
    let start = Instant::now();
    let p0 = pose(start, [0.18, 1.39, -0.43]);
    let m = model(p0, false).unwrap();
    // Exactly equal height, symmetric about the longitudinal vertical plane.
    let lo = m.gravity.baseline - 0.007;
    let hi = m.gravity.baseline + 0.007;
    let mut t = Tracker::default();
    for i in 0..15 {
        let now = start + Duration::from_millis(i * 19);
        let p = Pose { at: now, ..p0 };
        t.inject(Bounds { min: lo, max: hi }, now);
        let v = t.advance(now, p, false, None);
        assert_eq!(v.status, SceneStatus::Range);
        assert_eq!(v.diagnostic.views[2].state, ViewState::Ambiguous);
        assert_eq!(v.diagnostic.views[2].n, 8);
        assert!(v.diagnostic.views[2].point.is_none());
        let points = v.diagnostic.views[2].choices;
        let extent = len(sub(points[0], points[1]));
        assert!(extent > 0.20);
        assert!(v.advisory_width().is_some_and(|x| x >= extent));
        assert!(matches!(v.pose_at(now), Verdict::Unavailable(_)));
    }
}

#[test]
fn a_contradictory_watch_is_not_treated_as_a_tiny_support_set() {
    let t0 = Instant::now();
    let p = pose(t0, [0.18, 1.39, -0.55]);
    let mut t = Tracker::default();
    t.inject(
        Bounds {
            min: 1.75,
            max: 1.85,
        },
        t0,
    );
    let f = t.advance(t0, p, false, None);
    assert!(f.baseline.is_some());
    assert_eq!(f.status, SceneStatus::Prior);
    assert_eq!(f.optical().unwrap().estimate, f.hybrid.unwrap().estimate);
    assert_eq!(f.diagnostic.views[2].state, ViewState::NoD3);
    assert_eq!(f.diagnostic.views[2].n, 0);
}

#[test]
fn stale_and_gap_withdraw_all_watch_geometry_and_cannot_refresh_an_old_frame() {
    let t0 = Instant::now();
    let p = pose(t0, [0.18, 1.39, -0.55]);
    let g = model(p, false).unwrap().gravity;
    let b = Bounds {
        min: g.baseline - 0.01,
        max: g.baseline + 0.01,
    };
    let mut t = Tracker::default();
    t.inject(b, t0);
    let good = t.advance(t0, p, false, None);
    assert_eq!(good.status, SceneStatus::Range);
    let late = t0 + Duration::from_millis(201);
    let stale = t.advance(late, Pose { at: late, ..p }, false, None);
    assert_eq!(stale.status, SceneStatus::Stale);
    assert_eq!(stale.diagnostic.views[2].n, 0);
    assert_eq!(
        stale.optical().unwrap().estimate,
        stale.hybrid.unwrap().estimate
    );
    assert!(matches!(
        good.pose_at(late),
        Verdict::Unavailable(PublicationHold::Stale)
    ));
    t.mark_gap();
    assert_eq!(
        t.advance(late, Pose { at: late, ..p }, false, None)
            .diagnostic
            .views[2]
            .n,
        0
    );
    let wholly_stale = t.advance(late, p, false, None);
    assert_eq!(wholly_stale.status, SceneStatus::Unavailable);
    assert!(wholly_stale.baseline.is_none());
    assert!(wholly_stale.diagnostic.pose.is_none());
}

#[test]
fn a_real_incomplete_pair_invalidates_the_test_witness_and_rank_lattice() {
    let t0 = Instant::now();
    let p = pose(t0, [0.18, 1.39, -0.55]);
    let g = model(p, false).unwrap().gravity;
    let b = Bounds {
        min: g.baseline - 0.01,
        max: g.baseline + 0.01,
    };
    let mut t = Tracker::default();
    t.inject(b, t0);
    assert_eq!(t.advance(t0, p, false, None).status, SceneStatus::Range);
    let mut one = rows(t0, 0, Y, 0);
    one.pop();
    assert_eq!(t.ingest(t0, p, false, (7, 8), &one), Ingest::Reset);
    let out = t.advance(t0, p, false, None);
    assert_eq!(out.diagnostic.views[2].n, 0);
    assert!(!matches!(
        out.status,
        SceneStatus::Identified | SceneStatus::Range
    ));
}

#[test]
fn serialized_status_and_source_switch_are_read_only() {
    let t0 = Instant::now();
    let p = pose(t0, [0.18, 1.39, -0.55]);
    let g = model(p, false).unwrap().gravity;
    let b = Bounds {
        min: g.baseline - 0.01,
        max: g.baseline + 0.01,
    };
    let mut t = Tracker::default();
    t.inject(b, t0);
    let f = t.advance(t0, p, false, None);
    let raw = f.diagnostic.fixture_bytes(t0, 2200);
    let d = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    assert_eq!(u64::from_le_bytes(raw[8..16].try_into().unwrap()), 2200);
    assert_eq!(d(16), 1);
    assert_eq!(d(20), 1 | 2 | 8);
    assert_eq!(d(72), 6);
    assert_eq!(d(208), 1);
    assert_eq!(d(344), 3);
    assert_eq!(d(348), 8);
    assert_eq!(d(364), 0); // Ambiguous has no point.
    let swapped = t.advance(t0, Pose { epoch: 2, ..p }, false, None);
    assert_eq!(swapped.diagnostic.views[2].n, 0);
    assert!(matches!(swapped.pose_at(t0), Verdict::Unavailable(_)));
}

#[test]
fn narrow_analytic_support_has_to_be_new_and_still_never_grants_publication() {
    let t0 = Instant::now();
    let p = pose(t0, [0.18, 1.39, -0.43]);
    let c = model(p, false).unwrap().gravity;
    let h = c.baseline - c.span;
    let b = Bounds {
        min: h,
        max: h + c.span * 0.0002,
    };
    let mut t = Tracker::default();
    for i in 0..3 {
        let at = t0 + Duration::from_millis(i * 19);
        t.inject(b, at);
        let q = Pose { at, ..p };
        for _ in 0..8 {
            let frame = t.advance(at, q, false, None);
            assert_eq!(
                frame.status,
                if i == 2 {
                    SceneStatus::Identified
                } else {
                    SceneStatus::Range
                }
            );
            assert!(frame.advisory_width().is_some_and(|x| x > 0. && x < 0.10));
            assert!(matches!(frame.pose_at(at), Verdict::Unavailable(_)));
        }
    }
}

#[test]
fn late_encoding_does_not_preserve_a_still_recent_waist_when_optical_is_gone() {
    let t0 = Instant::now();
    let now = t0 + Duration::from_millis(10);
    let p = pose(t0, [0.30, 1.34, -0.43]);
    let mut t = Tracker::default();
    let w = watch(now, p, [-0.34, -0.63, 0.12]);
    let f = t.advance(now, p, false, Some(w));
    assert!(f.torso.is_some());
    let late = f
        .diagnostic
        .fixture_bytes(t0 + Duration::from_millis(81), 9000);
    assert!(late[20..60].iter().all(|x| *x == 0));
    assert!(late[60..72].iter().all(|x| *x == 255));
}
