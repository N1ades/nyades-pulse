//! Inert datagram encoder and simulated recipient. This entire module is
//! absent from application builds. It uses the real watch Pair, not a copy.
use super::calibration::{
    Q, Rest, UP, axis_angle, compose, cross, dot, norm, normalized, rotate, unit,
};
use super::{Duration, Fit, Instant, Pair, Stamp, Turn, recent};
#[path = "peer_tests.rs"]
mod tests;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}
#[derive(Clone, Copy)]
pub struct Hand {
    pub at: Instant,
    pub side: Side,
    pub full: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Hello,
    Sensor,
    Active,
    Closed,
}
pub struct Link {
    cadence: crate::watch::arm_api::Cadence,
    side: Side,
    session: u64,
    stream: u64,
    seq: u64,
    packet: i64,
    phase: Phase,
    fit: Fit,
    q: Q,
    armed: Instant,
    first: Option<Stamp>,
    last: Option<Stamp>,
    time: Instant,
}
impl Link {
    /// Caller supplies a *synthetic* locally administered unicast test identity.
    /// This is not a watch address. The initial heading requires a reference.
    pub fn begin(
        t: Instant,
        side: Side,
        id: [u8; 6],
        session: u64,
        stream: u64,
        fit: Option<Fit>,
        orientation: Q,
    ) -> Option<(Self, Vec<u8>)> {
        if id[0] & 3 != 2 || session == 0 || stream == 0 {
            return None;
        }
        let l = Self {
            cadence: Default::default(),
            side,
            session,
            stream,
            seq: 0,
            packet: 0,
            phase: Phase::Hello,
            fit: fit?,
            q: normalized(orientation)?,
            armed: t,
            first: None,
            last: None,
            time: t,
        };
        let mut hello = Vec::with_capacity(57);
        for x in [3_u32, 0, 0, 4, 0, 0, 0, 0, 0, 22] {
            hello.extend(x.to_be_bytes())
        }
        hello.extend(b"\x0aD3-lab-v1\0");
        hello.extend(id);
        Some((l, hello))
    }
    fn header(&mut self, code: u32) -> Option<Vec<u8>> {
        self.packet = self.packet.checked_add(1)?;
        let mut out = Vec::with_capacity(31);
        out.extend(code.to_be_bytes());
        out.extend(self.packet.to_be_bytes());
        Some(out)
    }
    fn status(&mut self, on: bool) -> Option<Vec<u8>> {
        let mut out = self.header(15)?;
        out.extend([
            0,
            u8::from(on),
            0,
            0,
            0,
            0,
            if self.side == Side::Left { 13 } else { 14 },
            0,
        ]);
        Some(out)
    }
    fn rotation(&mut self) -> Option<Vec<u8>> {
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let [w, x, y, z] = compose([h, h, 0., 0.], self.q)?;
        let mut out = self.header(17)?;
        out.extend([0, 1]);
        for v in [x, y, z, w] {
            out.extend((v as f32).to_be_bytes())
        }
        out.push(0);
        Some(out)
    }
    /// No ping response or other traffic can revive a closed link.
    pub fn reply(&mut self, now: Instant, b: &[u8]) -> Option<Vec<u8>> {
        if now < self.time {
            return self.stop();
        }
        self.time = now;
        let sign = b"\x03Hey OVR =D 5";
        if self.phase == Phase::Hello
            && b.len() == 64
            && b.starts_with(sign)
            && b[sign.len()..].iter().all(|n| *n == 0)
        {
            self.armed = now;
            self.phase = Phase::Sensor;
            return self.status(true);
        }
        if self.phase == Phase::Sensor {
            if !recent(now, self.armed, 200) {
                return self.stop();
            }
            if b == [0, 0, 0, 15, 0, 1] {
                self.phase = Phase::Active
            }
        }
        None
    }
    pub fn stop(&mut self) -> Option<Vec<u8>> {
        let old = std::mem::replace(&mut self.phase, Phase::Closed);
        self.first = None;
        self.last = None;
        if matches!(old, Phase::Sensor | Phase::Active) {
            self.status(false)
        } else {
            None
        }
    }
    /// Call on an independent timer and on any loss of source authorization.
    pub fn tick(&mut self, now: Instant, hand: Hand, source_alive: bool) -> Option<Vec<u8>> {
        if self.phase == Phase::Closed {
            return None;
        }
        if now < self.time
            || !source_alive
            || !hand.full
            || hand.side != self.side
            || !recent(now, hand.at, 50)
        {
            return self.stop();
        }
        self.time = now;
        if self.phase != Phase::Hello && !recent(now, self.last.map_or(self.armed, |x| x.host), 200)
        {
            return self.stop();
        }
        None
    }
    /// 'rows' is one complete batch or a drain of complete batches. Integrate
    /// the intermediate rows but send only the latest endpoint. Never replay. A single poll checks source authority before consuming a nonempty queue.
    /// Poll even while the queue is empty. False retires this link permanently.
    pub fn drain(
        &mut self,
        now: Instant,
        hand: Hand,
        authorized: bool,
        rows: &[Pair],
    ) -> Option<Vec<u8>> {
        if !authorized {
            return self.stop();
        }
        if self.phase != Phase::Active {
            return self.tick(now, hand, true);
        }
        self.batch(now, hand, rows)
    }
    fn batch(&mut self, now: Instant, hand: Hand, rows: &[Pair]) -> Option<Vec<u8>> {
        if self.phase != Phase::Active {
            return None;
        }
        if let Some(retired) = self.tick(now, hand, true) {
            return Some(retired);
        }
        if rows.is_empty() {
            return None;
        }
        match self.integrate(now, rows) {
            Some(true) => self.rotation(),
            Some(false) => None,
            None => self.stop(),
        }
    }
    fn integrate(&mut self, now: Instant, mut rows: &[Pair]) -> Option<bool> {
        let mut ready = false;
        while let Some(p) = rows.first() {
            let s = Stamp::from(p);
            if !self.cadence.accept([s.utc, s.g_utc]) {
                return None;
            }
            let n = usize::from(s.count);
            if n == 0
                || n > rows.len()
                || s.host < self.armed
                || !recent(now, s.host, 200)
                || s.utc.abs_diff(s.g_utc) > 1
                || s.utc == 0
                || s.g_utc == 0
            {
                return None;
            }
            let (batch, rest) = rows.split_at(n);
            rows = rest;
            for (index, r) in batch.iter().enumerate() {
                if Stamp::from(r) != s
                    || r.session != self.session
                    || r.stream != self.stream
                    || usize::from(r.batch_index) != index
                    || r.sequence != self.seq.checked_add(1)?
                {
                    return None;
                }
                self.seq = r.sequence;
            }
            if let Some(l) = self.last {
                let dt = s.seconds_per_sample(l, self.first?)?;
                // This mock uses an explicitly labelled millisecond-tick
                // controller. Keep its extra rejection test; no real D3
                // calibration may depend on this synthetic contract.
                if (s.tick - l.tick).abs_diff(s.utc - l.utc) > 2
                    || (s.g_tick - l.g_tick).abs_diff(s.g_utc - l.g_utc) > 2
                {
                    return None;
                }
                for r in batch {
                    self.step(r, dt)?;
                }
                ready = true
            } else {
                // Reject a moving, inconsistent or clipped initial reference.
                for r in batch {
                    let a = self.fit.accel(r.acc)?;
                    if (norm(a) - 1.).abs() > 0.08
                        || dot(rotate(self.q, unit(a)?), UP) < 5_f64.to_radians().cos()
                        || norm(self.fit.rate(r.gyro)?) > 0.08
                    {
                        return None;
                    }
                }
                self.first = Some(s)
            }
            self.last = Some(s)
        }
        Some(ready)
    }
    fn step(&mut self, p: &Pair, dt: f64) -> Option<()> {
        let rate = self.fit.rate(p.gyro)?;
        let w = norm(rate);
        let acc = self.fit.accel(p.acc)?;
        if w > 1e-8 {
            self.q = compose(self.q, axis_angle(rate, w * dt)?)?
        }
        // Correct tilt only. Gravity gives no heading. Reject suspect acceleration.
        if (norm(acc) - 1.).abs() <= 0.08 {
            let a = rotate(self.q, unit(acc)?);
            let axis = cross(a, UP);
            let u = norm(axis);
            if u > 1e-8 && dot(a, UP) >= 15_f64.to_radians().cos() {
                self.q = compose(
                    axis_angle(axis, u.atan2(dot(a, UP)) * (1. - (-2.2 * dt).exp()))?,
                    self.q,
                )?
            }
        }
        Some(())
    }
}
