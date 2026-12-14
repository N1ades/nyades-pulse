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

// Only standalone fake replay L/R invocation. Does not link Pulse,
// bluetooth, OpenVR, files, profile code, socket, or a driver.
use elbow::Preview;
use elbow::temporal::{Tracker, Waist};
use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};
use vr_source::Pose;
use watch::arm_api::Pair;
type Counts = ([i16; 3], [i16; 3]);
fn out(v: Option<Preview>) -> [f64; 3] {
    v.map(|p| p.estimate).unwrap_or([f64::NAN; 3])
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let side = std::env::args().nth(1).ok_or("side L/R required")?;
    let left = match side.as_str() {
        "L" => true,
        "R" => false,
        _ => return Err("side L/R".into()),
    };
    if std::env::args().len() != 2 {
        return Err("only L/R".into());
    }
    let mut m = Tracker::default();
    let mut optical_only = Tracker::default();
    let base = Instant::now();
    let mut seq = 0_u64;
    let mut rows = Vec::<Counts>::with_capacity(10);
    let mut previous = None;
    let mut outbuf = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 28 {
            return Err("28 replay fields required".into());
        }
        let ms = f[0].parse::<u64>()?;
        let pflag = |i: usize| match f[i] {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err("flag must be 0 or 1"),
        };
        let (opt, waist, imu) = (pflag(1)?, pflag(2)?, pflag(3)?);
        if previous.is_some_and(|p: u64| p.checked_add(10) != Some(ms)) {
            m.mark_gap();
            rows.clear();
            seq = 0;
        }
        previous = Some(ms);
        let at = base
            .checked_add(Duration::from_millis(ms))
            .ok_or("clock range")?;
        let v = |i: usize| -> Result<[f64; 3], Box<dyn std::error::Error>> {
            Ok([f[i].parse()?, f[i + 1].parse()?, f[i + 2].parse()?])
        };
        let p = Pose {
            at,
            head: v(4)?,
            hand: v(7)?,
            right: v(10)?,
            forward: v(13)?,
            up: v(16)?,
            epoch: 1,
        };
        let belt = if waist {
            Some(Waist {
                at,
                epoch: 1,
                pos: v(19)?,
            })
        } else {
            None
        };
        if !opt {
            m.reset();
            optical_only.reset();
            rows.clear();
            seq = 0;
            writeln!(outbuf, "{ms} NaN NaN NaN NaN NaN NaN NaN NaN NaN 0 NaN NaN")?;
            continue;
        }
        if imu {
            rows.push((
                [f[22].parse()?, f[23].parse()?, f[24].parse()?],
                [f[25].parse()?, f[26].parse()?, f[27].parse()?],
            ));
            if rows.len() == 10 {
                let stamp = ms.checked_add(1000).ok_or("stamp range")?;
                let packet: Vec<_> = rows
                    .drain(..)
                    .enumerate()
                    .map(|(i, (acc, gyro))| {
                        seq += 1;
                        Pair {
                            session: 1,
                            stream: 1,
                            sequence: seq,
                            received: at,
                            tick: stamp,
                            gyro_tick: stamp,
                            utc_ms: stamp,
                            gyro_utc_ms: stamp,
                            batch_index: i as u16,
                            batch_count: 10,
                            acc,
                            gyro,
                        }
                    })
                    .collect();
                match m.ingest(at, p, left, (1, 1), &packet) {
                    elbow::Ingest::Good => {}
                    elbow::Ingest::Invalid | elbow::Ingest::Reset => {
                        m.mark_gap();
                        seq = 0;
                    }
                }
            }
        } else {
            m.mark_gap();
            rows.clear();
            seq = 0;
        }
        let scored = m.advance(at, p, left, belt);
        let unexposed = optical_only.advance(at, p, left, belt);
        if scored.optical().map(|p| p.estimate.map(f64::to_bits))
            != unexposed.optical().map(|p| p.estimate.map(f64::to_bits))
            || scored.baseline.map(|p| p.estimate.map(f64::to_bits))
                != unexposed.baseline.map(|p| p.estimate.map(f64::to_bits))
        {
            return Err("optical counterfactual was contaminated by IMU".into());
        }
        let a = out(unexposed.baseline);
        let b = out(unexposed.optical());
        let c = out(scored.hybrid);
        let age = scored
            .oldest()
            .and_then(|at0| at.checked_duration_since(at0))
            .map(|x| x.as_secs_f64() * 1000.)
            .unwrap_or(f64::NAN);
        let width = scored.advisory_width().unwrap_or(f64::NAN);
        writeln!(
            outbuf,
            "{ms} {} {} {} {} {} {} {} {} {} {} {width} {age}",
            a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2], scored.status as u8
        )?;
    }
    outbuf.flush()?;
    Ok(())
}
