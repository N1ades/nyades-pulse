//! Diagnostic visualization bytes. No network, tracker ABI, or registration.
//! The opt-in dashboard uses exactly the same V1 encoding as the fixtures.
use super::*;

const BYTES: usize = 480;
const VIEW_START: usize = 72;
const VIEW_SIZE: usize = 136;
fn age(now: Instant, t: Option<Instant>) -> u32 {
    t.and_then(|at| now.checked_duration_since(at))
        .and_then(|x| u32::try_from(x.as_millis()).ok())
        .unwrap_or(u32::MAX)
}
struct Bytes([u8; BYTES]);
impl Bytes {
    fn copy(&mut self, i: usize, b: &[u8]) {
        if let Some(out) = self.0.get_mut(i..i + b.len()) {
            out.copy_from_slice(b);
        }
    }
    fn u64(&mut self, i: usize, x: u64) {
        self.copy(i, &x.to_le_bytes());
    }
    fn u32(&mut self, i: usize, x: u32) {
        self.copy(i, &x.to_le_bytes());
    }
    fn number(&mut self, i: usize, x: f64) {
        let n = x as f32;
        self.copy(i, &(if n.is_finite() { n } else { 0. }).to_le_bytes());
    }
    fn vec(&mut self, i: usize, v: V) {
        for (j, x) in v.into_iter().enumerate() {
            self.number(i + 4 * j, x);
        }
    }
}
impl Diagnostic {
    /// Fixed-size local diagnostic view. The caller supplies the shared
    /// capture clock, never manufactured from the layout of a Rust Instant.
    pub(crate) fn fixture_bytes(self, now: Instant, capture_tick: u64) -> [u8; BYTES] {
        let mut b = Bytes([0; BYTES]);
        b.u64(0, self.epoch);
        b.u64(8, capture_tick);
        b.u32(16, u32::from(!self.side));
        let mut mask = 0;
        let optical = self
            .pose
            .filter(|p| usable(now, *p) && p.epoch == self.epoch);
        let waist = self
            .waist
            .filter(|w| w.epoch == self.epoch && fresh(now, w.at, POSE_AGE));
        let d3 = self.d3_at.filter(|t| fresh(now, *t, MAX_AGE));
        if let Some(p) = optical {
            mask |= 3;
            b.vec(24, p.head);
            b.vec(36, p.hand);
        }
        if let Some(w) = waist.filter(|_| optical.is_some()) {
            mask |= 4;
            b.vec(48, w.pos);
        }
        if d3.is_some() && optical.is_some() {
            mask |= 8;
        }
        if optical.is_none() {
            mask = 0;
        }
        b.u32(20, mask);
        b.u32(60, age(now, optical.map(|p| p.at)));
        b.u32(64, age(now, d3.filter(|_| mask != 0)));
        b.u32(68, age(now, waist.filter(|_| mask != 0).map(|w| w.at)));
        for (i, v) in self.views.into_iter().enumerate() {
            let out = VIEW_START + i * VIEW_SIZE;
            let ttl = if i == 2 { MAX_AGE } else { POSE_AGE };
            let safe = optical.is_some()
                && v.oldest.is_none_or(|at| fresh(now, at, ttl))
                && (i != 1 || v.point.is_none() || waist.is_some())
                && (i != 2 || v.n == 0 || d3.is_some());
            if !safe {
                b.u32(out, ViewState::Stale as u32);
                b.u32(out + 132, u32::MAX);
                continue;
            }
            b.u32(out, v.state as u32);
            b.u32(out + 4, u32::from(v.n));
            if let Some(x) = v.shoulder {
                b.vec(out + 8, x);
            }
            if let Some(x) = v.point {
                b.vec(out + 20, x);
            }
            for (j, m) in v.choices.into_iter().take(usize::from(v.n)).enumerate() {
                b.vec(out + 32 + 12 * j, m);
            }
            if let Some(x) = v.spread_m {
                b.number(out + 128, x);
            }
            b.u32(out + 132, age(now, v.oldest));
        }
        b.0
    }
}
