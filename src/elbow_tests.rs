//! Synthetic trajectories, never a body or watch recording.
use super::*;

#[test]
fn no_single_elbow_when_the_direction_is_unobservable() {
    let now=Instant::now();
    for left in [false,true] {
        let s=if left {-1.} else {1.};
        let mut tracker=temporal::Tracker::default();
        for dz in [-0.01,-0.0001,0.,0.0001,0.01]{
            let mut p=pose(now,[s*0.388,1.10,0.07+dz]);
            p.head[1]=1.65;
            assert!(Estimator::default().render(now,p,left).is_none(),"near pole {s} {dz}");
            let f=tracker.advance(now,p,left,None);
            assert!(f.baseline.is_none() && f.hybrid.is_none());
            assert!(f.diagnostic.views.iter().all(|v| v.point.is_none()));
        }
        for deg in [85.0_f64,89.9,90.,90.1,95.]{
            let mut p=pose(now,[0.,1.4,-0.30]);
            p.head[1]=1.65;
            let (sin,cos)=deg.to_radians().sin_cos();
            p.right=[cos,sin,0.];
            assert!(Estimator::default().render(now,p,left).is_none(),"unobservable heading {s} {deg}");
            assert!(tracker.advance(now,p,left,None).optical().is_none());
        }
        let clear=pose(now,[s*0.3,1.34,-0.43]);
        assert!(tracker.advance(now,clear,left,None).baseline.is_some());
    }
}

#[test]
fn independently_anchored_shoulder_has_its_own_reach_gate() {
    let now=Instant::now();
    for left in [true,false]{
        let side=if left {-1.} else {1.};
        let mut p=pose(now,[side*0.18,1.42,0.07-0.643]);
        p.head[1]=1.65;
        let w=temporal::Waist {at:now,epoch:p.epoch,pos:[0.,1.,-0.38]};
        let mut solver=temporal::Tracker::default();
        let f=solver.advance(now,p,left,Some(w));
        assert!(f.baseline.is_none(),"do not stretch the old arm");
        let preview=f.torso.expect("independent waist should permit this drawing");
        assert!((len(sub(preview.shoulder,p.hand))-0.618).abs()<0.003);
        assert!(preview.hypotheses.is_none());
        let lost=solver.advance(now,p,left,None);
        assert!(lost.optical().is_none() && lost.hybrid.is_none());
    }
}

#[test]
fn wrist_model_is_distinct_from_the_rotating_controller_on_both_hands() {
    use endpoint::{WristEvidence, wrist_preview};
    let now=Instant::now();
    for left in [false,true] {
        let s=if left {-1.0} else {1.0};
        let shoulder=[s*0.18,1.39,0.07];
        let position=add(shoulder,[s*0.53,0.,0.]);
        let wrist=WristEvidence {
            epoch:1, origin:6, index:3, side:u32::from(!left), level:1, age_ms:1, position
        };
        let mut old_points = Vec::new();
        let mut corrected = Vec::new();
        for theta in [0_f64,180.,90.,-90.,37.] {
            let (sin,cos)=theta.to_radians().sin_cos();
            let raw=pose(now,sub(position,[s*0.05*cos,0.,-s*0.05*sin]));
            let old=Estimator::default().render(now,raw,left).unwrap();
            let (anchor,point)=wrist_preview(now,raw,left,wrist).unwrap();
            assert!(len(sub(anchor,shoulder))<1e-8);
            assert!((len(sub(point,anchor))-0.31).abs()<1e-8);
            assert!((len(sub(point,position))-0.26).abs()<1e-8);
            old_points.push(old.estimate);
            corrected.push(point);
            for bad in [
                WristEvidence{epoch:2,..wrist},WristEvidence{origin:0,..wrist},
                WristEvidence{side:2,..wrist},WristEvidence{side:u32::from(left),..wrist},
                WristEvidence{age_ms:81,..wrist},WristEvidence{level:0,..wrist},
                WristEvidence{index:0,..wrist},WristEvidence{index:64,..wrist},
                WristEvidence{level:3,..wrist},WristEvidence{position:[f64::NAN;3],..wrist},
            ] {assert!(wrist_preview(now,raw,left,bad).is_none());}
            assert!(wrist_preview(now+Duration::from_millis(81),raw,left,wrist).is_none());
        }
        let raw_shift=len(sub(old_points[0],old_points[1]))*100.;
        assert!((raw_shift-9.249).abs()<0.001);
        assert!(corrected.iter().all(|v| len(sub(*v,corrected[0]))<1e-8));
        println!("side {s}: raw elbow moved {raw_shift:.3} cm, matched wrist moved 0 cm");
        let long=add(shoulder,[s*0.62,0.,0.]);
        let over=WristEvidence{position:long,..wrist};
        for r in [0.57,0.67]{
            let raw=pose(now,add(shoulder,[s*r,0.,0.]));
            assert!(wrist_preview(now,raw,left,over).is_none(),"do not silently lengthen the anatomical drawing");
        }
    }
}

const ORIGIN: V = [0.; 3];
pub(crate) fn pose(t: Instant, hand: V) -> Pose {
    Pose {
        at: t,
        head: [0., 1.62, 0.],
        hand,
        right: [1., 0., 0.],
        forward: [0., 0., -1.],
        up: Y,
        epoch: 1,
    }
}
pub(crate) fn rows(t: Instant, packet: u64, axis: V, rate: i16) -> Vec<Pair> {
    let ms = 1000 + (packet * 203) / 2;
    (0..10u16)
        .map(|k| Pair {
            session: 7,
            stream: 8,
            sequence: packet * 10 + u64::from(k) + 1,
            received: t,
            tick: ms * 1000,
            gyro_tick: ms * 901,
            utc_ms: ms,
            gyro_utc_ms: ms,
            batch_index: k,
            batch_count: 10,
            acc: axis.map(|x| (x * 1024.).round() as i16),
            gyro: [13 + rate, -5, 9],
        })
        .collect()
}
#[test]
fn mirrored_elbows_are_real_solutions_even_with_exact_projection() {
    let w = [0., 0., -0.50];
    let c = Circle::from_points(ORIGIN, w, 0.30, 0.26).unwrap();
    let (a, b) = c.intersections(0.10 / 0.26).unwrap();
    for e in [a, b] {
        assert!((e[1] + 0.10).abs() < 1e-8);
        assert!((len(e) - 0.30).abs() < 1e-8);
        assert!((len(sub(e, w)) - 0.26).abs() < 1e-8);
    }
    assert!(len(sub(a, b)) > 0.152);
    assert!(c.intersections(0.95).is_none());
    assert!(Circle::from_points(ORIGIN, Y, 0.3, 0.26).is_none());
}
#[test]
fn hand_rotation_does_not_define_forearm_and_ik_is_not_measurement() {
    let t = Instant::now();
    let p = pose(t, [0.27, 1.14, -0.36]);
    let other = Pose {
        up: [0., 0., -1.],
        ..p
    };
    let mut m = Estimator::default();
    let a = m.render(t, p, false).unwrap();
    let b = m.render(t, other, false).unwrap();
    assert_eq!(a.estimate, b.estimate);
    assert!(a.hypotheses.is_none() && b.hypotheses.is_none());
    assert!(m.render(t, pose(t, [0., 0., 0.]), false).is_none());
    assert!(m.render(t + Duration::from_secs(1), p, false).is_none());
}
#[test]
fn no_motion_or_translation_alone_does_not_teach_a_mount_or_drift() {
    let t = Instant::now();
    let mut m = Estimator::default();
    let mut original = None;
    for i in 0..400 {
        let now = t + Duration::from_millis(i * 203 / 2);
        let p = pose(now, [0.27, 1.14, -0.36]);
        let g = if i < 160 {
            Y
        } else {
            [12f64.to_radians().sin(), 12f64.to_radians().cos(), 0.]
        };
        let rows = rows(now, i, g, 0);
        assert_eq!(m.ingest(now, p, false, (7, 8), &rows), Ingest::Good);
        let f = m.render(now, p, false).unwrap();
        assert!(f.hypotheses.is_none());
        assert_eq!(*original.get_or_insert(f.estimate), f.estimate);
    }
    assert!(m.observations.len() <= 1);
}
#[test]
fn bad_clock_gaps_and_duplicate_invalidate_without_bridge() {
    let t = Instant::now();
    for mode in 0..8 {
        let mut m = Estimator::default();
        for i in 0..5 {
            let now = t + Duration::from_millis(i * 203 / 2);
            let p = pose(now, [0.27, 1.14, -0.36]);
            let rows = rows(now, i, Y, 0);
            assert_eq!(m.ingest(now, p, false, (7, 8), &rows), Ingest::Good);
        }
        let now = t + Duration::from_millis(507);
        let p = pose(now, [0.27, 1.14, -0.36]);
        let mut b = rows(now, 5, Y, 0);
        match mode {
            0 => b[2].sequence -= 1,
            1 => {
                for row in &mut b {
                    row.gyro_utc_ms += 2;
                }
            }
            2 => {
                for row in &mut b {
                    row.tick = 2;
                }
            }
            3 => {
                for row in &mut b {
                    row.utc_ms += 102;
                    row.gyro_utc_ms += 102;
                }
            }
            4 => {
                for row in &mut b {
                    row.received = t;
                }
            }
            5 => b[7].acc[2] = i16::MIN,
            6 => b[5].stream += 1,
            _ => {
                b.pop();
            }
        }
        assert_ne!(m.ingest(now, p, false, (7, 8), &b), Ingest::Good);
        assert!(m.observations.is_empty());
        assert!(m.render(now, p, false).unwrap().hypotheses.is_none());
    }
}
#[test]
fn paired_nine_is_a_complete_gravity_window_not_a_disconnection() {
    let t = Instant::now();
    let mut m = Estimator::default();
    let mut seq = 1;
    for i in 0..10 {
        let now = t + Duration::from_millis(i * 203 / 2);
        let p = pose(now, [0.27, 1.14, -0.36]);
        let mut b = rows(now, i, Y, 0);
        let n = if [2, 3, 7].contains(&i) { 9 } else { 10 };
        b.truncate(n);
        for row in &mut b {
            row.batch_count = n as u16;
            row.sequence = seq;
            seq += 1;
        }
        assert_eq!(m.ingest(now, p, false, (7, 8), &b), Ingest::Good);
    }
    assert_eq!(m.observations.len(), 1);
}

pub(crate) fn path(i: u64) -> (Pose, V) {
    let (direction, axis, distance) = match i / 7 {
        0 => ([0.6, 0.8, 0.], [0.8, 0.6, 0.], 0.638),
        1 => ([-0.6, 0.8, 0.], [0.8, -0.6, 0.], 0.638),
        2 => ([0., -0.8, -0.6], [-0.8, 0., 0.6], 0.638),
        3 => ([0.6, -0.8, 0.], [-0.8, 0., -0.6], 0.638),
        4 => ([0.2, 0., -0.979795897], [0., 1., 0.], 0.638),
        5 => ([-0.2, 0., -0.979795897], [0., 0., 1.], 0.638),
        _ => ([0., 0., -1.], [0.63, 0.776595, 0.], 0.45),
    };
    let hand = std::array::from_fn(|j| [0.18, 1.39, 0.07][j] + direction[j] * distance);
    (pose(Instant::now(), hand), axis)
}
#[test]
fn separated_poses_narrow_an_interval_not_a_side() {
    let mut m = Estimator::default();
    let t = Instant::now();
    for i in 0..49 {
        let now = t + Duration::from_millis(i * 203 / 2);
        let (mut p, g) = path(i);
        p.at = now;
        assert_eq!(
            m.ingest(
                now,
                p,
                false,
                (7, 8),
                &rows(now, i, g, if i % 7 == 0 { 80 } else { 0 })
            ),
            Ingest::Good
        );
        if i == 48 {
            let v = m.render(now, p, false).unwrap();
            let b = v
                .hypotheses
                .unwrap_or_else(|| panic!("no narrowing after {} views", v.accepted));
            let (a, c) = b.branches(0.5);
            assert!(len(sub(a, c)) > 0.04);
            assert!((1.0..46.0).contains(&b.height_span_cm()));
            p.hand[0] += 0.12;
            assert!(m.render(now, p, false).unwrap().hypotheses.is_none());
            assert!(
                m.render(
                    now + Duration::from_millis(300),
                    Pose {
                        at: now + Duration::from_millis(300),
                        ..p
                    },
                    false
                )
                .unwrap()
                .tilt
                .is_none()
            );
        }
    }
}

#[test]
fn separated_motion_evidence_cannot_be_built_from_clock_skew_or_an_old_unrelated_rotation() {
    // Translation at t1, stationary controller, and an unrelated gyro event
    // at t2 must not form a new observation, even with plausible gravity.
    for rate_first in [true, false] {
        let t = Instant::now();
        let mut m = Estimator::default();
        for i in 0..28 {
            let now = t + Duration::from_millis(i * 203 / 2);
            let mut p = path(if i >= 14 { 7 } else { 0 }).0;
            let g = path(if i >= 20 { 7 } else { 0 }).1;
            p.at = now;
            let rate = if (rate_first && i == 7) || (!rate_first && i == 20) {
                140
            } else {
                0
            };
            assert_eq!(
                m.ingest(now, p, false, (7, 8), &rows(now, i, g, rate)),
                Ingest::Good
            );
        }
        assert_eq!(m.observations.len(), 1, "gyro first = {rate_first}");
    }
}
#[test]
fn smooth_replay_with_jitter_and_swivel_supports_both_sides_instead_of_one_answer() {
    let t = Instant::now();
    for left in [false, true] {
        let mut m = Estimator::default();
        let mut index = 0;
        for phase in 0u64..7 {
            let (f, from) = path(phase.saturating_sub(1) * 7);
            let (b, to) = path(phase * 7);
            for j in 0..19 {
                let u = (f64::from(j) / 12.).min(1.);
                let s = u * u * (3. - 2. * u);
                let mut p = b;
                p.hand = add(mul(f.hand, 1. - s), mul(b.hand, s));
                if left {
                    p.hand[0] = -p.hand[0];
                }
                p.at = t + Duration::from_millis((index * 203) / 2 + (index * 7) % 13);
                p.up = [(s * 2.).sin(), (s * 2.).cos(), 0.]; // independently swivelling grip
                let axis = unit(add(mul(from, 1. - s), mul(to, s))).unwrap();
                let mut row = rows(
                    p.at,
                    index,
                    axis,
                    if j < 12 {
                        (u * (1. - u) * 900.) as i16
                    } else {
                        0
                    },
                );
                for (k, r) in row.iter_mut().enumerate() {
                    r.acc[1] += ((k + index as usize) % 5) as i16 - 2;
                    r.gyro[2] += ((k + index as usize) % 3) as i16 - 1;
                }
                assert_eq!(m.ingest(p.at, p, left, (7, 8), &row), Ingest::Good);
                index += 1;
            }
        }
        assert!(
            m.evidence.is_some(),
            "adaptive replay: observations={}",
            m.observations.len()
        );
        assert!(m.observations.len() <= LIMIT && m.recent.len() <= 4);
    }
}
