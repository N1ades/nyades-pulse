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

use elbow::{
    endpoint::{WristEvidence, wrist_preview},
    temporal::{Tracker, Waist},
};
use std::io::{self, BufRead};
use std::time::Instant;
use vr_source::Pose;
fn main() {
    let side: u32 = std::env::args().nth(1).unwrap().parse().unwrap();
    assert!(side < 2);
    let at = Instant::now();
    for line in io::stdin().lock().lines() {
        let nums: Vec<f64> = line
            .unwrap()
            .split_whitespace()
            .map(|s| s.parse::<f64>().unwrap())
            .collect();
        assert_eq!(nums.len(), 22);
        let v = |i: usize| [nums[i], nums[i + 1], nums[i + 2]];
        let raw = Pose {
            at,
            head: v(0),
            hand: v(3),
            right: v(6),
            forward: v(9),
            up: v(12),
            epoch: 1,
        };
        let belt = (nums[21] > 0.).then_some(Waist {
            at,
            pos: v(15),
            epoch: 1,
        });
        let wrist = WristEvidence {
            epoch: 1,
            origin: 1,
            index: 1,
            level: 1,
            side,
            age_ms: 0,
            position: v(18),
        };
        let f = Tracker::default().advance(at, raw, side == 0, belt);
        let alternate = wrist_preview(at, raw, side == 0, wrist).map(|p| p.1);
        // Oracle sensitivity only: keep the controller segment lengths unchanged.
        let control = elbow::Estimator::default().render(
            at,
            Pose {
                hand: wrist.position,
                ..raw
            },
            side == 0,
        );
        let outputs = [
            f.baseline.map(|v| v.estimate),
            f.torso.map(|v| v.estimate),
            alternate,
            control.map(|v| v.estimate),
        ];
        for v in outputs {
            let [x, y, z] = v.unwrap_or([f64::NAN; 3]);
            print!("{x:.9} {y:.9} {z:.9} ");
        }
        println!();
    }
}
