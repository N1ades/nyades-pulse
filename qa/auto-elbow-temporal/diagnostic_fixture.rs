#![forbid(unsafe_code)]
#![allow(dead_code)]
mod vr_source {
    use std::time::Instant;
    #[derive(Clone, Copy)]
    pub(crate) struct Pose {
        pub at: Instant,
        pub head: [f64; 3],
        pub hand: [f64; 3],
        pub right: [f64; 3],
        pub up: [f64; 3],
        pub forward: [f64; 3],
        pub epoch: u64,
    }
}
mod watch {
    pub mod arm_api {
        use std::time::Instant;
        #[derive(Clone, Copy)]
        pub(crate) struct Pair {
            pub session: u64,
            pub stream: u64,
            pub sequence: u64,
            pub received: Instant,
            pub tick: u64,
            pub utc_ms: u64,
            pub gyro_tick: u64,
            pub gyro_utc_ms: u64,
            pub batch_index: u16,
            pub batch_count: u16,
            pub acc: [i16; 3],
            pub gyro: [i16; 3],
        }
    }
}
#[path = "../../src/elbow.rs"]
mod elbow;

#[cfg(test)]
mod snapshot_tests {
    use crate::elbow::temporal::{PoseProducer, Tracker, Verdict, ViewState, Waist};
    use crate::elbow::tests::{path, pose, rows};
    use crate::vr_source::Pose;
    use std::{
        io::Write,
        path::PathBuf,
        time::{Duration, Instant},
    };

    fn declared(out: &[u8; 480], at: usize) -> u32 {
        u32::from_le_bytes(out[at..at + 4].try_into().unwrap())
    }
    #[test]
    #[ignore = "explicit offline binary fixtures in this checkout only"]
    fn export_head_hand_waist_and_distinct_watch_states() -> Result<(), Box<dyn std::error::Error>>
    {
        let cwd = std::env::current_dir()?;
        if cwd.file_name().and_then(|x| x.to_str()) != Some("Nyades Pulse - Elbow Temporal QA") {
            return Err("diagnostic input outside intended isolated checkout".into());
        }
        let root = cwd.join("target").join("temporal-fixtures");
        let out: PathBuf = root.join("dashboard-v1");
        std::fs::create_dir(&out)?;
        let make = |name: &str, bytes: &[u8]| -> std::io::Result<()> {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out.join(name))?;
            f.write_all(bytes)
        };
        let t = Instant::now();
        let p = pose(t, [0.30, 1.34, -0.43]);
        let w = Waist {
            at: t,
            epoch: p.epoch,
            pos: [-0.34, 0.99, 0.12],
        };
        let mut a = Tracker::default();
        let no_watch = a.advance(t, p, false, None);
        let baseline = no_watch.diagnostic.fixture_bytes(t, 50_000);
        assert!(no_watch.baseline.is_some());
        assert_eq!(declared(&baseline, 72), 6);
        assert_eq!(declared(&baseline, 208), 1);
        assert_eq!(declared(&baseline, 344), 2);
        make("baseline-no-watch.bin", &baseline)?;
        let with = a.advance(t, p, false, Some(w));
        let torso = with.diagnostic.fixture_bytes(t, 50_000);
        assert!(with.torso.is_some());
        assert_ne!(
            with.torso.unwrap().estimate,
            with.baseline.unwrap().estimate
        );
        assert_eq!(declared(&torso, 20), 1 | 2 | 4);
        assert_eq!(declared(&torso, 208), 6);
        make("torso-soft-cue.bin", &torso)?;

        let mut hit = None;
        for i in 0..53 {
            let at = t + Duration::from_millis(i * 203 / 2);
            let (q, g) = path(i);
            let q = Pose { at, ..q };
            assert_eq!(
                a.ingest(
                    at,
                    q,
                    false,
                    (7, 8),
                    &rows(at, i, g, if i % 7 == 0 { 80 } else { 0 })
                ),
                crate::elbow::Ingest::Good
            );
            let f = a.advance(at, q, false, None);
            if f.diagnostic.views[2].state == ViewState::Ambiguous {
                // Capture the last fresh physically paired ambiguous frame.
                hit = Some((at, 50_000 + i * 203 / 2, f));
            }
        }
        let (at, clock, f) =
            hit.ok_or("bounded paired human-motion fixture never yields a mirrored range")?;
        assert!(matches!(f.pose_at(at), Verdict::Unavailable(_)));
        let good = f.diagnostic.fixture_bytes(at, clock);
        assert_eq!(declared(&good, 344), 3);
        assert_eq!(declared(&good, 348), 8);
        assert!(
            good[364..376].iter().all(|b| *b == 0),
            "ambiguous has no point"
        );
        make("hybrid-both-arcs.bin", &good)?;
        let late = f
            .diagnostic
            .fixture_bytes(at + Duration::from_millis(650), clock + 650);
        assert_eq!(declared(&late, 20), 0);
        assert_eq!(declared(&late, 344), 5);
        assert_eq!(declared(&late, 348), 0);
        assert!(late[24..60].iter().all(|b| *b == 0));
        make("stale-cleared.bin", &late)?;
        eprintln!("4 exact diagnostic fixtures, 480 bytes each, no app/VR/device");
        Ok(())
    }
}

#[cfg(test)]
mod clips {
    use crate::{
        elbow::{
            Ingest,
            temporal::{Tracker, ViewState, Waist},
            tests::{path, rows},
        },
        vr_source::Pose,
    };
    use std::{
        io::Write,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "explicit left/right synthetic clip export, 480-byte records"]
    fn export_two_sides_with_exact_estimator_without_ipc() -> Result<(), Box<dyn std::error::Error>>
    {
        let cwd = std::env::current_dir()?;
        if cwd.file_name().and_then(|x| x.to_str()) != Some("Nyades Pulse - Elbow Temporal QA") {
            return Err("wrong isolated checkout".into());
        }
        let dest = cwd
            .join("target")
            .join("temporal-fixtures")
            .join("dashboard-v1-clips");
        std::fs::create_dir_all(&dest)?;
        for (left, name) in [(true, "left"), (false, "right")] {
            let start = Instant::now();
            let mut arm = Tracker::default();
            let mut seen = [0u32; 7];
            let mut torso = 0u32;
            let mut stream = Vec::with_capacity(65 * 480);
            let mut final_pose = path(0).0;
            for k in 0..65u64 {
                let ms = k * 203 / 2;
                let now = start + Duration::from_millis(ms);
                let mut watch = None;
                if k < 60 {
                    let (p, a) = path(k);
                    let mut q = Pose {
                        at: now,
                        epoch: if left { 1 } else { 2 },
                        ..p
                    };
                    if left {
                        q.hand[0] = -q.hand[0];
                    }
                    final_pose = q;
                    if (2..57).contains(&k) {
                        let s = if left { -1. } else { 1. };
                        // Independent synthetic pelvis projection. Low-amplitude
                        // early lean keeps a deliberately near-full reach feasible.
                        let shift = if k >= 54 { 0.12 } else { 0.00001 };
                        watch = Some(Waist {
                            at: now,
                            epoch: q.epoch,
                            pos: [-s * shift, q.head[1] - 0.64, 0.],
                        });
                    }
                    assert_eq!(
                        arm.ingest(
                            now,
                            q,
                            left,
                            (7, 8),
                            &rows(now, k, a, if k % 7 == 0 { 80 } else { 0 })
                        ),
                        Ingest::Good
                    );
                }
                let f = arm.advance(now, final_pose, left, watch);
                let wire = f.diagnostic.fixture_bytes(now, 50_000 + ms);
                if k >= 60 {
                    assert!(f.diagnostic.pose.is_none());
                    assert!(wire[20..60].iter().all(|x| *x == 0));
                }
                torso += u32::from(f.diagnostic.views[1].state == ViewState::Inferred);
                if let Some(n) = seen.get_mut(f.diagnostic.views[2].state as usize) {
                    *n += 1;
                }
                stream.extend_from_slice(&wire);
            }
            assert_eq!(stream.len(), 65 * 480);
            assert!(
                seen[ViewState::Ambiguous as usize] >= 4 && torso >= 30,
                "{name}: {seen:?}, torso={torso}"
            );
            assert_eq!(seen[ViewState::Stale as usize], 5);
            let target = dest.join(format!("{name}-101-102ms.bin"));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)?;
            file.write_all(&stream)?;
            eprintln!("{name}: 65 packets, {torso} torso frames, hybrid states {seen:?}");
        }
        Ok(())
    }
}
