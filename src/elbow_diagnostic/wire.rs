use std::time::Instant;
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hand {
    Left = 1,
    Right = 2,
}
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Waiting = 1,
    Ambiguous = 2,
    DiagnosticOnly = 3,
    Stale = 4,
    Stop = 5,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quality {
    Missing,
    Ambiguous,
    Candidate,
    Stale,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Observation {
    pub hand: Hand,
    pub epoch: u64,
    pub optical: Option<(Instant, u64)>,
    pub watch: Option<Instant>,
    pub oldest: Option<Instant>,
    pub quality: Quality,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Report {
    status: Status,
    hand: Option<Hand>,
    epoch: u64,
}
pub(crate) const CHALLENGE_BYTES: usize = 40;
pub(crate) const SIGNED_BYTES: usize = 80;
pub(crate) const PACKET_BYTES: usize = 144;

fn fresh(now: Instant, at: Instant, less_than_ms: u64) -> bool {
    now.checked_duration_since(at)
        .is_some_and(|age| age < std::time::Duration::from_millis(less_than_ms))
}
pub(crate) fn observe(input: Option<Observation>, now: Instant) -> Report {
    let Some(o) = input else {
        return Report {
            status: Status::Stop,
            hand: None,
            epoch: 0,
        };
    };
    let status = match o.optical {
        None => Status::Waiting,
        Some(_) if o.epoch == 0 => Status::Waiting,
        Some((at, epoch))
            if !fresh(now, at, 80)
                || epoch != o.epoch
                || o.quality == Quality::Stale
                || o.watch.is_some_and(|t| !fresh(now, t, 200))
                || o.oldest.is_some_and(|t| !fresh(now, t, 200)) =>
        {
            Status::Stale
        }
        Some(_) if o.watch.is_none() || o.quality == Quality::Missing => Status::Waiting,
        Some(_) if o.quality == Quality::Ambiguous => Status::Ambiguous,
        Some(_) => Status::DiagnosticOnly,
    };
    Report {
        status,
        hand: Some(o.hand),
        epoch: if o.optical.is_none() { 0 } else { o.epoch },
    }
}
impl Report {
    pub(crate) fn is_stop(self) -> bool {
        self.status == Status::Stop
    }
    pub(crate) fn binding(self) -> Option<(Hand, u64)> {
        self.hand.map(|h| (h, self.epoch))
    }
}

pub(crate) struct Session {
    nonce: [u8; 32],
    seq: u64,
    last_tick: u64,
}
impl Session {
    pub(crate) fn new(bytes: [u8; CHALLENGE_BYTES]) -> Option<Self> {
        if bytes[..8] != *b"NYC1\x01\x00\x00\x00" {
            return None;
        }
        let nonce: [u8; 32] = bytes[8..].try_into().ok()?;
        if nonce.iter().all(|&b| b == 0) {
            return None;
        }
        Some(Self {
            nonce,
            seq: 0,
            last_tick: 0,
        })
    }
    pub(crate) fn packet(
        &mut self,
        report: Report,
        capture_ns: u64,
        sign: impl FnOnce(&[u8; SIGNED_BYTES]) -> Option<[u8; 64]>,
    ) -> Option<[u8; PACKET_BYTES]> {
        if capture_ns == 0 || capture_ns < self.last_tick {
            return None;
        }
        let seq = self.seq.checked_add(1)?;
        let mut b = [0; SIGNED_BYTES];
        b[..4].copy_from_slice(b"NYE1");
        b[4] = 1;
        b[5] = report.status as u8;
        b[6] = report.hand.map_or(0, |h| h as u8);
        b[8..40].copy_from_slice(&self.nonce);
        b[40..48].copy_from_slice(&seq.to_le_bytes());
        b[48..56].copy_from_slice(&capture_ns.to_le_bytes());
        b[56..64].copy_from_slice(&report.epoch.to_le_bytes());
        let sig = sign(&b)?;
        let mut packet = [0; PACKET_BYTES];
        packet[..SIGNED_BYTES].copy_from_slice(&b);
        packet[SIGNED_BYTES..].copy_from_slice(&sig);
        self.seq = seq;
        self.last_tick = capture_ns;
        Some(packet)
    }
}
#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
