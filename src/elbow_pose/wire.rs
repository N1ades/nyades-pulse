//! Signed v2 raw-upper-arm publisher. Independent of Diagnostic/Preview/Demo.
pub(super) const CHALLENGE_BYTES: usize = 40;
pub(super) const ACK_BYTES: usize = 64;
pub(super) const BODY_BYTES: usize = 256;
pub(super) const PACKET_BYTES: usize = 320;
const MS: u64 = 1_000_000;
pub(super) const COMMAND_AGE: u64 = 100 * MS;
// The shipping enrollment is absent. These must agree with the simulated
// native Gate; they are protective upper bounds, not a sensor qualification.
const POSE_AGE: u64 = 50 * MS;
const IMU_AGE: u64 = 220 * MS;
const ARRIVAL_AGE: u64 = 180 * MS;
const MAPPING_WIDTH: u64 = 2 * MS;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hand {
    Left = 1,
    Right = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Identity {
    pub(super) generation: u64,
    pub(super) watch_session: u64,
    pub(super) watch_stream: u64,
    pub(super) optical_epoch: u64,
    pub(super) origin_epoch: u64,
    pub(super) mount_profile: u64,
    pub(super) universe: u64,
}
impl Identity {
    fn generations(self) -> [u64; 6] {
        [
            self.generation,
            self.watch_session,
            self.watch_stream,
            self.optical_epoch,
            self.origin_epoch,
            self.mount_profile,
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Lease {
    hand: Hand,
    identity: Identity,
}
impl Lease {
    pub(super) fn new(hand: Hand, identity: Identity) -> Option<Self> {
        (identity.universe != 0 && !identity.generations().contains(&0))
            .then_some(Self { hand, identity })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Times {
    pub(super) fused: u64,
    pub(super) optical: u64,
    pub(super) imu_lower: u64,
    pub(super) imu_upper: u64,
    pub(super) arrival: u64,
}
impl Times {
    fn valid(self) -> bool {
        self.imu_lower != 0
            && self.imu_lower <= self.imu_upper
            && self.imu_upper <= self.arrival
            && self.arrival <= self.fused
            && self.fused == self.optical
            && self.imu_upper - self.imu_lower <= MAPPING_WIDTH
    }
    fn continues(self, previous: Self) -> bool {
        self.optical > previous.optical
            && ((self.imu_lower == previous.imu_lower
                && self.imu_upper == previous.imu_upper
                && self.arrival == previous.arrival)
                || (self.imu_lower > previous.imu_lower
                    && self.imu_upper > previous.imu_upper
                    && self.arrival >= previous.arrival))
    }
    fn fresh(self, now: u64) -> bool {
        within(now, self.fused, POSE_AGE)
            && within(now, self.imu_lower, IMU_AGE)
            && within(now, self.arrival, ARRIVAL_AGE)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Geometry {
    pub(super) position: [f64; 3],
    pub(super) rotation_xyzw: [f64; 4],
    pub(super) head: [f64; 3],
    pub(super) wrist: [f64; 3],
}
impl Geometry {
    fn valid(self) -> bool {
        let w = distance_squared(self.position, self.wrist);
        self.position
            .into_iter()
            .chain(self.head)
            .chain(self.wrist)
            .all(|v| v.is_finite() && v.abs() <= 64.)
            && (0.08_f64.powi(2)..=0.75_f64.powi(2)).contains(&w)
            && distance_squared(self.position, self.head) <= 1.35_f64.powi(2)
            && self.rotation_xyzw.iter().all(|q| q.is_finite())
            && (dot(self.rotation_xyzw, self.rotation_xyzw) - 1.).abs() <= 0.0001
    }
    fn continues(self, previous: Self, dt_seconds: f64) -> bool {
        let max_distance = 0.04 + 10. * dt_seconds;
        let a = previous.rotation_xyzw;
        let b = self.rotation_xyzw;
        let cos = (dot(a, b).abs() / (dot(a, a) * dot(b, b)).sqrt()).clamp(0., 1.);
        distance_squared(self.position, previous.position) <= max_distance * max_distance
            && 2. * cos.acos() <= 0.0873 + 26.2 * dt_seconds
    }
}
fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}
fn dot(a: [f64; 4], b: [f64; 4]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn within(now: u64, event: u64, max_age: u64) -> bool {
    event != 0 && now.checked_sub(event).is_some_and(|age| age < max_age)
}

// A validated transport sample, not proof of hardware eligibility. In the
// application only this sealed module can construct one; no adapter from the
// preview/diagnostic data types exists. QA compiles this file in its own crate.
#[derive(Clone, Copy, Debug)]
pub(super) struct RawUpperArm {
    lease: Lease,
    times: Times,
    geometry: Geometry,
}
impl RawUpperArm {
    pub(super) fn new(lease: Lease, times: Times, geometry: Geometry) -> Option<Self> {
        (times.valid() && geometry.valid()).then_some(Self {
            lease,
            times,
            geometry,
        })
    }
    pub(super) fn fresh(self, now: u64) -> bool {
        self.times.fresh(now)
    }
    fn follows(self, previous: Self, emitted: u64) -> bool {
        if !self.times.continues(previous.times) || !previous.fresh(emitted) {
            return false;
        }
        let dt = (self.times.optical - previous.times.optical) as f64 * 1e-9;
        self.geometry.continues(previous.geometry, dt)
    }
}

#[repr(u8)]
enum Kind {
    Arm = 1,
    Pose = 2,
    Stop = 3,
}
enum Phase {
    Challenge,
    SentArm,
    Streaming {
        armed: u64,
        previous: Option<RawUpperArm>,
    },
    Closed,
}
pub(super) struct Session {
    lease: Lease,
    nonce: [u8; 32],
    sequence: u64,
    last_emitted: u64,
    phase: Phase,
}

impl Session {
    pub(super) fn new(lease: Lease, challenge: [u8; CHALLENGE_BYTES]) -> Option<Self> {
        if challenge[..5] != *b"NYP2\x02"
            || challenge[5] != lease.hand as u8
            || challenge[6..8] != [0, 0]
        {
            return None;
        }
        let nonce: [u8; 32] = challenge[8..].try_into().ok()?;
        (nonce != [0; 32]).then_some(Self {
            lease,
            nonce,
            sequence: 0,
            last_emitted: 0,
            phase: Phase::Challenge,
        })
    }

    pub(super) fn arm(
        &mut self,
        now: u64,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Option<[u8; PACKET_BYTES]> {
        if !matches!(self.close_phase(), Phase::Challenge) {
            return None;
        }
        let bytes = self.signed(Kind::Arm, None, now, sign)?;
        self.phase = Phase::SentArm;
        Some(bytes)
    }

    pub(super) fn accept_ack(&mut self, b: [u8; ACK_BYTES], now: u64) -> bool {
        if !matches!(self.close_phase(), Phase::SentArm)
            || b[..6] != *b"NYA2\x02\x01"
            || b[6] != self.lease.hand as u8
            || b[7] != 0
            || b[8..40] != self.nonce
            || b[40..48] != self.lease.identity.generation.to_le_bytes()
            || b[56..64] != self.lease.identity.universe.to_le_bytes()
            || !within(now, self.last_emitted, COMMAND_AGE)
        {
            return false;
        }
        let Some(armed) = b[48..56].try_into().ok().map(u64::from_le_bytes) else {
            return false;
        };
        if armed < self.last_emitted || !within(now, armed, COMMAND_AGE) {
            return false;
        }
        self.phase = Phase::Streaming {
            armed,
            previous: None,
        };
        true
    }

    pub(super) fn pose(
        &mut self,
        pose: RawUpperArm,
        now: u64,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Option<[u8; PACKET_BYTES]> {
        let Phase::Streaming { armed, previous } = self.close_phase() else {
            return None;
        };
        if pose.lease != self.lease
            || pose.times.imu_lower < armed
            || !pose.fresh(now)
            || previous.is_some_and(|old| !pose.follows(old, now))
        {
            return None;
        }
        let bytes = self.signed(Kind::Pose, Some(pose), now, sign)?;
        self.phase = Phase::Streaming {
            armed,
            previous: Some(pose),
        };
        Some(bytes)
    }

    pub(super) fn stop(
        &mut self,
        now: u64,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Option<[u8; PACKET_BYTES]> {
        if !matches!(self.close_phase(), Phase::Streaming { .. }) {
            return None;
        }
        self.signed(Kind::Stop, None, now, sign)
    }

    fn close_phase(&mut self) -> Phase {
        // Every unsuccessful or invalid transition revokes this connection.
        std::mem::replace(&mut self.phase, Phase::Closed)
    }

    fn signed(
        &mut self,
        kind: Kind,
        pose: Option<RawUpperArm>,
        emitted: u64,
        sign: impl FnOnce(&[u8; BODY_BYTES]) -> Option<[u8; 64]>,
    ) -> Option<[u8; PACKET_BYTES]> {
        if emitted <= self.last_emitted {
            return None;
        }
        let seq = self.sequence.checked_add(1)?;
        let mut b = [0; BODY_BYTES];
        b[..5].copy_from_slice(b"NYE2\x02");
        b[5] = kind as u8;
        b[6] = self.lease.hand as u8;
        b[8..40].copy_from_slice(&self.nonce);
        put(&mut b, 40, seq);
        put(&mut b, 48, emitted);
        let identity = self.lease.identity;
        for (off, value) in [56, 64, 72, 80, 88, 96]
            .into_iter()
            .zip(identity.generations())
        {
            put(&mut b, off, value);
        }
        if let Some(pose) = pose {
            b[7] = 1; // RawUpperArm, never Wrist, Controller, or Joint.
            let (t, g) = (pose.times, pose.geometry);
            for (off, value) in [104, 112, 120, 128, 136].into_iter().zip([
                t.fused,
                t.optical,
                t.imu_lower,
                t.imu_upper,
                t.arrival,
            ]) {
                put(&mut b, off, value);
            }
            for (i, value) in g
                .position
                .into_iter()
                .chain(g.rotation_xyzw)
                .chain(g.head)
                .chain(g.wrist)
                .enumerate()
            {
                put(&mut b, 144 + i * 8, value.to_bits());
            }
        }
        put(&mut b, 248, identity.universe);
        let signature = sign(&b).filter(|s| s != &[0; 64])?;
        let mut packet = [0; PACKET_BYTES];
        packet[..BODY_BYTES].copy_from_slice(&b);
        packet[BODY_BYTES..].copy_from_slice(&signature);
        self.sequence = seq;
        self.last_emitted = emitted;
        Some(packet)
    }
}

fn put(out: &mut [u8; BODY_BYTES], off: usize, n: u64) {
    out[off..off + 8].copy_from_slice(&n.to_le_bytes());
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "wire_tests.rs"]
mod tests;
