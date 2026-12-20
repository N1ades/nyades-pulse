//! Local-only VRChat contact ingestion. The sink owns the already-connected Watch D3 session.
#[cfg(test)]
use std::net::SocketAddr;
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use std::net::{Ipv4Addr, UdpSocket};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

const PREFIX: &str = "/avatar/parameters/";
const PACKET_MAX: usize = 2048;
const MESSAGE_MAX: usize = 24;
const TTL: Duration = Duration::from_millis(350);
pub const BODY_ZONES: [(&str, &str); 8] = [
    ("Head", "Head"),
    ("Chest", "Chest"),
    ("Back", "Back"),
    ("Hips", "Hips"),
    ("Left hand", "LeftHand"),
    ("Right hand", "RightHand"),
    ("Left foot", "LeftFoot"),
    ("Right foot", "RightFoot"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trigger {
    #[default]
    Touch,
    Release,
    Both,
}

impl Trigger {
    pub fn key(self) -> &'static str {
        match self {
            Self::Touch => "touch",
            Self::Release => "release",
            Self::Both => "both",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "touch" => Some(Self::Touch),
            "release" => Some(Self::Release),
            "both" => Some(Self::Both),
            _ => None,
        }
    }
    pub fn accepts(self, high: bool) -> bool {
        self == Self::Both || high == (self == Self::Touch)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HapticPreset {
    #[default]
    Tap,
    DoubleTap,
    SoftWave,
    StrongPulse,
    Heartbeat,
}

impl HapticPreset {
    pub const ALL: [Self; 5] = [
        Self::Tap,
        Self::DoubleTap,
        Self::SoftWave,
        Self::StrongPulse,
        Self::Heartbeat,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Tap => "tap",
            Self::DoubleTap => "double",
            Self::SoftWave => "soft",
            Self::StrongPulse => "strong",
            Self::Heartbeat => "heartbeat",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "double" => Self::DoubleTap,
            "soft" => Self::SoftWave,
            "strong" => Self::StrongPulse,
            "heartbeat" => Self::Heartbeat,
            _ => Self::Tap,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tap => "Tap",
            Self::DoubleTap => "Double tap",
            Self::SoftWave => "Soft wave",
            Self::StrongPulse => "Strong pulse",
            Self::Heartbeat => "Heartbeat",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&h| h == self).unwrap_or(0);
        *Self::ALL
            .get((i + 1) % Self::ALL.len())
            .unwrap_or(&Self::Tap)
    }

    /// Returns a short bounded call-state vibration sequence (`None` = standard notification tap).
    pub fn pulse_pattern(self) -> Option<crate::call::Pattern> {
        match self {
            Self::Tap => None,
            Self::DoubleTap => Some(crate::call::Pattern {
                on_ms: 210,
                gap_ms: 190,
                repeats: 2,
            }),
            Self::SoftWave => Some(crate::call::Pattern {
                on_ms: 420,
                gap_ms: 0,
                repeats: 1,
            }),
            Self::StrongPulse => Some(crate::call::Pattern {
                on_ms: 720,
                gap_ms: 0,
                repeats: 1,
            }),
            Self::Heartbeat => Some(crate::call::Pattern {
                on_ms: 170,
                gap_ms: 130,
                repeats: 2,
            }),
        }
    }

    pub fn default_for_zone(zone: usize) -> Self {
        match zone {
            0 => Self::SoftWave,    // Headpat: gentle caress
            1 => Self::Heartbeat,   // Chest: ba-dum heartbeat
            2 => Self::StrongPulse, // Back: clear firm tap
            3 => Self::SoftWave,    // Hips: gentle wave
            4 | 5 => Self::DoubleTap, // Hands: crisp double tap
            _ => Self::Tap,         // Feet: light single tap
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneRoute {
    pub enabled: bool,
    pub address: String,
    pub haptic: HapticPreset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactSettings {
    pub active: bool,
    pub port: u16,
    pub cooldown_ms: u64,
    pub threshold_pct: u8,
    pub hold_ms: u64,
    pub trigger: Trigger,
    pub zones: [ZoneRoute; BODY_ZONES.len()],
}

impl Default for ContactSettings {
    fn default() -> Self {
        Self {
            active: false,
            port: 9001,
            cooldown_ms: 2500,
            threshold_pct: 65,
            hold_ms: 0,
            trigger: Trigger::Touch,
            zones: std::array::from_fn(|i| ZoneRoute {
                enabled: false,
                address: format!("{PREFIX}Nyades/Contact/{}", BODY_ZONES[i].1),
                haptic: HapticPreset::default_for_zone(i),
            }),
        }
    }
}

impl ContactSettings {
    pub fn ambiguous(&self, index: usize) -> bool {
        self.zones.get(index).is_none_or(|zone| {
            self.zones
                .iter()
                .enumerate()
                .any(|(i, other)| i != index && other.address == zone.address)
        })
    }

    pub fn set_address(&mut self, index: usize, address: &str) -> bool {
        if !valid_address(address)
            || self
                .zones
                .iter()
                .enumerate()
                .any(|(i, r)| i != index && r.address == address)
        {
            return false;
        }
        let Some(route) = self.zones.get_mut(index) else {
            return false;
        };
        address.clone_into(&mut route.address);
        true
    }
}

// A boolean packet needs four bytes for the type tag plus the address NUL.
// Int and Float packets require one more four-byte word.
pub(crate) const MAX_PATH_BYTES: usize = PACKET_MAX - 4 - 1;
pub fn valid_address(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES
        && path.strip_prefix(PREFIX).is_some_and(|tail| {
            !tail.is_empty()
                && tail.split('/').all(|part| {
                    !part.is_empty()
                        && !matches!(part, "." | "..")
                        && part.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'$')
                        })
                })
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContactStatus {
    #[default]
    Disabled,
    NoZones,
    Conflict,
    Echo,
    PortUnavailable,
    WatchOffline,
    Listening,
}

#[derive(Debug)]
struct Pending(Arc<AtomicBool>);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone, Debug)]
pub struct ContactDelivery {
    zone: usize,
    pub title: &'static str,
    haptic: HapticPreset,
    expires: Instant,
    epoch: Arc<AtomicU64>,
    generation: u64,
    _pending: Arc<Pending>,
}

impl ContactDelivery {
    pub fn label(&self) -> &'static str {
        BODY_ZONES
            .get(self.zone)
            .map_or("Avatar contact", |(label, _)| *label)
    }

    pub fn haptic(&self) -> HapticPreset {
        self.haptic
    }

    pub fn valid_at(&self, now: Instant) -> bool {
        now <= self.expires && self.epoch.load(Ordering::Acquire) == self.generation
    }
}

#[derive(Debug, Default)]
struct Gate {
    armed: [bool; BODY_ZONES.len()],
    started: [Option<Instant>; BODY_ZONES.len()],
    fired: [bool; BODY_ZONES.len()],
    last: Option<Instant>,
    pending: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
}

impl Gate {
    fn reset(&mut self) {
        self.armed.fill(false);
        self.started.fill(None);
        self.fired.fill(false);
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    fn track(
        &mut self,
        path: &str,
        level: f32,
        cfg: &ContactSettings,
        now: Instant,
    ) -> Option<ContactDelivery> {
        let zone = cfg
            .zones
            .iter()
            .position(|r| r.enabled && r.address == path)?;
        if cfg.ambiguous(zone) {
            return None;
        }
        let armed = self.armed.get_mut(zone)?;
        let threshold = f32::from(cfg.threshold_pct) / 100.0;
        if level <= threshold * 0.5 {
            *armed = true;
            let due_touch = self.mature(zone, cfg, now);
            let start = self.started.get_mut(zone)?.take()?;
            *self.fired.get_mut(zone)? = false;
            if due_touch.is_some() {
                return due_touch;
            }
            if now.saturating_duration_since(start) >= Duration::from_millis(cfg.hold_ms)
                && cfg.trigger.accepts(false)
            {
                return self.reserve(zone, "VRChat release", cfg, now).ok();
            }
            return None;
        }
        if level < threshold || !std::mem::replace(armed, false) {
            return None;
        }
        *self.started.get_mut(zone)? = Some(now);
        *self.fired.get_mut(zone)? = false;
        self.mature(zone, cfg, now)
    }

    fn mature(
        &mut self,
        zone: usize,
        cfg: &ContactSettings,
        now: Instant,
    ) -> Option<ContactDelivery> {
        let start = (*self.started.get(zone)?)?;
        let fired = self.fired.get_mut(zone)?;
        if *fired
            || !cfg.trigger.accepts(true)
            || now.saturating_duration_since(start) < Duration::from_millis(cfg.hold_ms)
        {
            return None;
        }
        // A suppressed event is consumed, never replayed after its cooldown.
        *fired = true;
        let expires = start.checked_add(Duration::from_millis(cfg.hold_ms))?.checked_add(TTL)?;
        if now > expires {
            return None;
        }
        let mut event = self.reserve(zone, "VRChat touch", cfg, now).ok()?;
        event.expires = expires;
        Some(event)
    }

    fn reserve(
        &mut self,
        zone: usize,
        title: &'static str,
        cfg: &ContactSettings,
        now: Instant,
    ) -> Result<ContactDelivery, &'static str> {
        if zone >= BODY_ZONES.len() {
            return Err("Choose a touch zone first.");
        }
        let cooldown = Duration::from_millis(cfg.cooldown_ms);
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < cooldown)
        {
            return Err("Wait for the watch cooldown, then try again.");
        }
        if self
            .pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("A watch notification is still pending.");
        }
        self.last = Some(now);
        let haptic = cfg
            .zones
            .get(zone)
            .map_or(HapticPreset::Tap, |z| z.haptic);
        Ok(ContactDelivery {
            zone,
            title,
            haptic,
            expires: now + TTL,
            epoch: Arc::clone(&self.epoch),
            generation: self.epoch.load(Ordering::Acquire),
            _pending: Arc::new(Pending(Arc::clone(&self.pending))),
        })
    }
}

/// Isolated model only. The caller receives a description, never an outbound command.
pub fn simulate(cfg: &ContactSettings, zone: usize) -> Option<&'static str> {
    let mut model = cfg.clone();
    model.zones.get_mut(zone)?.enabled = true;
    let path = &model.zones.get(zone)?.address;
    if model.ambiguous(zone) {
        return None;
    }
    let mut gate = Gate::default();
    let now = Instant::now();
    let end = now.checked_add(Duration::from_millis(cfg.hold_ms))?;
    let _ = gate.track(path, 0.0, &model, now);
    gate.track(path, 1.0, &model, now)
        .or_else(|| gate.mature(zone, &model, end))
        .or_else(|| gate.track(path, 0.0, &model, end))
        .map(|e| e.title)
}

#[derive(Debug, PartialEq)]
enum Packet<'a> {
    Touch(&'a str, f32),
    AvatarChange,
}

fn osc_str(packet: &[u8]) -> Option<(&str, &[u8])> {
    let end = packet.iter().position(|&b| b == 0)?;
    let padded = (end + 4) & !3;
    if packet.get(end..padded)?.iter().any(|&b| b != 0) {
        return None;
    }
    Some((
        std::str::from_utf8(packet.get(..end)?).ok()?,
        packet.get(padded..)?,
    ))
}

fn decode<'a>(
    raw: &'a [u8],
    depth: u8,
    limit: &mut usize,
    out: &mut Vec<Packet<'a>>,
) -> Option<()> {
    if *limit == 0 || depth > 4 {
        return None;
    }
    *limit -= 1;
    let (address, mut tail) = osc_str(raw)?;
    if address == "#bundle" {
        // Pulse is real-time, not a scheduler. Never play a future timetag early.
        if raw.get(8..16)? != 1u64.to_be_bytes() {
            return None;
        }
        tail = tail.get(8..)?;
        while !tail.is_empty() {
            let bytes = u32::from_be_bytes(tail.get(..4)?.try_into().ok()?) as usize;
            if bytes == 0 || !bytes.is_multiple_of(4) {
                return None;
            }
            tail = tail.get(4..)?;
            decode(tail.get(..bytes)?, depth + 1, limit, out)?;
            tail = tail.get(bytes..)?;
        }
        return Some(());
    }
    let (tag, data) = osc_str(tail)?;
    if address == "/avatar/change" && tag == ",s" {
        let (id, extra) = osc_str(data)?;
        if !id.is_empty() && extra.is_empty() {
            out.push(Packet::AvatarChange);
        }
        return Some(());
    }
    if !valid_address(address) {
        return Some(());
    }
    let value = match (tag, data) {
        (",T", []) => 1.0,
        (",F", []) => 0.0,
        (",i", _) => match i32::from_be_bytes(data.try_into().ok()?) {
            0 => 0.0,
            1 => 1.0,
            _ => return Some(()),
        },
        (",f", _) => {
            let f = f32::from_be_bytes(data.try_into().ok()?);
            if !(0.0..=1.0).contains(&f) {
                return Some(());
            }
            f
        }
        _ => return Some(()),
    };
    out.push(Packet::Touch(address, value));
    Some(())
}

#[derive(Default)]
pub struct ContactInput {
    sock: Option<UdpSocket>,
    cfg: Option<ContactSettings>,
    last_bind_attempt: Option<Instant>,
    journal_bind: Option<bool>,
    journal_receive_failed: bool,
    ready: bool,
    discard_pending: bool,
    gate: Gate,
    last_poll: Option<Instant>,
    discard_watch: bool,
    blocked: bool,
    echo_mask:u8,
    pub observed: Option<(usize, f32, Instant)>,
}

impl ContactInput {
    pub fn with_epoch(epoch: Arc<AtomicU64>) -> Self {
        Self {
            gate: Gate {
                epoch,
                ..Gate::default()
            },
            ..Self::default()
        }
    }

    pub fn manual_test(
        &mut self,
        cfg: &ContactSettings,
        zone: usize,
        now: Instant,
        ready: bool,
    ) -> Result<ContactDelivery, &'static str> {
        if !ready {
            return Err("Connect an idle Watch D3 first.");
        }
        self.prepare(cfg, ready, now);
        self.gate.reserve(zone, "VRChat touch test", cfg, now)
    }

    #[cfg(test)]
    fn bound_addr(&self) -> Option<SocketAddr> {
        self.sock.as_ref()?.local_addr().ok()
    }

    // The test sink and the runtime share this transition. In particular a test
    // fired before the very first receive poll must not get invalidated by it.
    fn prepare(&mut self, cfg: &ContactSettings, ready: bool, now: Instant) -> bool {
        let changed = self.cfg.as_ref() != Some(cfg);
        let stalled = self
            .last_poll
            .is_some_and(|then| now.saturating_duration_since(then) > TTL);
        self.last_poll = Some(now);
        if self.sock.is_some() && stalled {self.discard_pending=true;}
        if self.sock.is_some() && changed {self.discard_watch=true;}
        if changed || stalled || self.ready != ready {
            self.gate.reset();
            if !self.ready && ready && self.sock.is_some() {
                self.discard_watch = true;
            }
            self.ready = ready;
        }
        if changed {
            if self.cfg.as_ref().is_none_or(|old| old.port != cfg.port) {
                self.sock = None;
                self.last_bind_attempt = None;
                self.discard_pending = false;
                self.discard_watch = false;
            }
            self.cfg = Some(cfg.clone());
        }
        if changed || stalled {
            self.observed = None;
        }
        stalled
    }

    pub fn invalidate_watch(&mut self) {
        self.gate.reset();
        self.ready=false;
        self.discard_watch=self.sock.is_some();
    }

    pub fn cooldown_left(&self, cfg: &ContactSettings, now: Instant) -> u64 {
        let elapsed = self.gate.last.map_or(u128::MAX, |last| {
            now.saturating_duration_since(last).as_millis()
        });
        cfg.cooldown_ms.saturating_sub(u64::try_from(elapsed).unwrap_or(u64::MAX))
    }

    pub fn route(
        &mut self,
        cfg: &crate::config::Settings,
        ready: bool,
        now: Instant,
        deliver: impl FnMut(ContactDelivery),
    ) -> ContactStatus {
        // A looped-back packet from a built-in or custom output isn't a touch.
        let mut mask=0u8;
        if cfg.contact.active {
            for (i,z) in cfg.contact.zones.iter().enumerate() {
                if z.enabled && crate::osc::legacy_writes(&cfg.osc,&z.address){ mask |= 1<<i; }
            }
        }
        if self.echo_mask!=mask {
            self.gate.reset();
            self.echo_mask=mask;
            self.discard_watch=self.sock.is_some();
        }
        let conflict=cfg.contact.port==cfg.osc.port && cfg.contact.active;
        if self.blocked!=conflict {
            if conflict {
                diagnose(Subsystem::Touch, Operation::Bind, Outcome::Rejected);
            }
            self.gate.reset();
            self.observed=None;
            self.blocked=conflict;
        }
        if conflict {
            self.sock=None;
            self.last_bind_attempt=None;
            return ContactStatus::Conflict;
        }
        let status=self.receive(&cfg.contact,ready,now,deliver);
        if self.echo_mask!=0 && matches!(status,ContactStatus::Listening|ContactStatus::WatchOffline){ ContactStatus::Echo }
        else {status}
    }

    #[cfg(test)]
    pub fn poll(
        &mut self,
        cfg: &ContactSettings,
        ready: bool,
        now: Instant,
        deliver: impl FnMut(ContactDelivery),
    ) -> ContactStatus {
        self.receive(
            cfg,
            ready,
            now,
            deliver,
        )
    }

    fn receive(
        &mut self,
        cfg: &ContactSettings,
        ready: bool,
        now: Instant,
        mut deliver: impl FnMut(ContactDelivery),
    ) -> ContactStatus {
        self.prepare(cfg, ready, now);
        let enabled = cfg.zones.iter().any(|z| z.enabled);
        if !cfg.active || !enabled {
            self.sock = None;
            self.last_bind_attempt = None;
            self.discard_pending = false;
            self.discard_watch = false;
            return if cfg.active {
                ContactStatus::NoZones
            } else {
                ContactStatus::Disabled
            };
        }
        if self.sock.is_none()
            && self
                .last_bind_attempt
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(2))
        {
            self.last_bind_attempt = Some(now);
            self.sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, cfg.port))
                .ok()
                .filter(|s| s.set_nonblocking(true).is_ok());
            let bound = self.sock.is_some();
            let previous = self.journal_bind.replace(bound);
            if previous != Some(bound) {
                diagnose(Subsystem::Touch, Operation::Bind, match (bound, previous) {
                    (true, Some(false)) => Outcome::Recovered,
                    (true, _) => Outcome::Ok,
                    (false, _) => Outcome::Unavailable,
                });
            }
        }
        let Some(sock) = &self.sock else {
            return ContactStatus::PortUnavailable;
        };
        let mut buf = [0u8; PACKET_MAX + 1];

        for _ in 0..64 {
            let (n, peer) = match sock.recv_from(&mut buf) {
                Ok(value) => {
                    if std::mem::take(&mut self.journal_receive_failed) {
                        diagnose(Subsystem::Touch, Operation::Receive, Outcome::Recovered);
                    }
                    value
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    self.discard_pending = false;
                    self.discard_watch = false;
                    break;
                }
                Err(_) => {
                    if !self.journal_receive_failed {
                        diagnose(Subsystem::Touch, Operation::Receive, Outcome::Failed);
                        self.journal_receive_failed = true;
                    }
                    break;
                }
            };
            if self.discard_pending || !peer.ip().is_loopback() || n > PACKET_MAX {
                continue;
            }
            let mut decoded = Vec::new();
            let mut left = MESSAGE_MAX;
            if buf
                .get(..n)
                .and_then(|data| decode(data, 0, &mut left, &mut decoded))
                .is_none()
            {
                continue;
            }
            for message in &decoded {
                match *message {
                    Packet::AvatarChange => {
                        self.gate.reset();
                        self.observed = None;
                    }
                    Packet::Touch(path, value) => {
                        let Some(i) = cfg
                            .zones
                            .iter()
                            .position(|z| z.enabled && z.address == path)
                        else {
                            continue;
                        };
                        if cfg.ambiguous(i) || self.echo_mask & (1<<i)!=0 {
                            continue;
                        }
                        self.observed = Some((i, value, now));
                        if ready
                            && cfg.active
                            && !self.discard_watch
                            && let Some(event) = self.gate.track(path, value, cfg, now)
                        {
                            deliver(event);
                        }
                    }
                }
            }
        }
        if ready || !cfg.active {
            if ready && cfg.active && !self.discard_pending && !self.discard_watch {
                for zone in 0..BODY_ZONES.len() {
                    if let Some(event) = self.gate.mature(zone, cfg, now) {
                        deliver(event);
                    }
                }
            }
            ContactStatus::Listening
        } else {
            ContactStatus::WatchOffline
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;

    fn osc(path: &str, kind: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for s in [path, kind] {
            out.extend(s.bytes());
            out.push(0);
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
        out.extend(payload);
        out
    }
    #[test]
    fn numeric_limits_full_receiver_paths_fit_actual_osc_messages() {
        for (tag, payload) in [(",T", &[][..]), (",i", &[0,0,0,1][..]), (",f", &[63,128,0,0][..])] {
            let path = format!("{PREFIX}{}", "x".repeat(MAX_PATH_BYTES - PREFIX.len() - payload.len()));
            let bytes = osc(&path, tag, payload);
            assert_eq!(bytes.len(), PACKET_MAX);
            let mut out = Vec::new();
            let mut limit = MESSAGE_MAX;
            assert_eq!(decode(&bytes, 0, &mut limit, &mut out), Some(()));
            assert_eq!(out, vec![Packet::Touch(&path, 1.)]);
            assert!(osc(&(path + "X"), tag, payload).len() > PACKET_MAX);
        }
    }

    fn sample_packets() -> (Vec<u8>, Vec<u8>) {
        let cfg = ContactSettings::default();
        let route = &cfg.zones[0].address;
        (osc(route, ",F", &[]), osc(route, ",T", &[]))
    }
    fn configured(port: u16) -> ContactSettings {
        let mut cfg = ContactSettings {
            active: true,
            port,
            ..ContactSettings::default()
        };
        cfg.zones[0].enabled = true;
        cfg.zones[1].enabled = true;
        cfg
    }
    #[test]
    fn test_works_before_the_first_poll_and_does_not_open_a_receiver() {
        let cfg = ContactSettings::default();
        let mut input = ContactInput::default();
        let t = Instant::now();
        let test = input.manual_test(&cfg, 0, t, true);
        assert!(test.as_ref().is_ok_and(|d| d.valid_at(t)));
        input.poll(&cfg, true, t, |_| {});
        assert!(test.is_ok_and(|d| d.valid_at(t)));
        assert!(input.bound_addr().is_none());
    }

    #[test]
    fn a_stalled_ingress_drains_the_old_socket_before_rearming() -> std::io::Result<()> {
        let cfg = configured(0);
        let mut input = ContactInput::default();
        let t = Instant::now();
        let mut sent = 0;
        input.poll(&cfg, true, t, |_| sent += 1);
        let dest = input
            .bound_addr()
            .ok_or(std::io::Error::other("no receiver"))?;
        let (off, on) = sample_packets();
        let tx = UdpSocket::bind("127.0.0.1:0")?;
        tx.send_to(&off, dest)?;
        tx.send_to(&on, dest)?;
        input.poll(&cfg, true, t + Duration::from_secs(2), |_| sent += 1);
        assert_eq!(sent, 0);
        tx.send_to(&off, dest)?;
        tx.send_to(&on, dest)?;
        input.poll(&cfg, true, t + Duration::from_millis(2010), |_| sent += 1);
        assert_eq!(sent, 1);
        Ok(())
    }

    #[test]
    fn dormant_rules_never_bind_or_steal_a_touch() -> std::io::Result<()> {
        let mut cfg=crate::config::Settings::parse("rules_live=1\nrule_port=9001\nrule=1|z0|both|0.65|b|state|1|250|/lamp\n");
        cfg.contact=configured(0);
        cfg.contact.active=false;
        let mut input=ContactInput::default();
        let now=Instant::now();
        assert_eq!(input.route(&cfg,true,now,|_|panic!("disabled")),ContactStatus::Disabled);
        assert!(input.bound_addr().is_none());
        cfg.contact.active=true;
        let mut count=0;
        assert_eq!(input.route(&cfg,true,now,|_|count+=1),ContactStatus::Listening);
        let dest=input.bound_addr().ok_or(std::io::Error::other("missing fixture receiver"))?;
        let tx=UdpSocket::bind("127.0.0.1:0")?;
        let (off,on)=sample_packets();
        for p in [&off,&on,&on]{tx.send_to(p,dest)?;}
        input.route(&cfg,true,now,|_|count+=1);
        assert_eq!(count,1);
        cfg.contact.active=false;
        input.route(&cfg,true,now,|_|panic!("disabled"));
        assert!(input.bound_addr().is_none());
        Ok(())
    }

    #[test]
    fn legacy_echo_is_not_a_touch_even_with_a_ready_watch()->std::io::Result<()> {
        let mut cfg=crate::config::Settings::default();
        cfg.contact=configured(0);
        cfg.osc.port=9000;
        cfg.contact.zones[0].address="/avatar/parameters/VRCOSC/Heartrate/Beat".into();
        let mut input=ContactInput::default();
        let now=Instant::now();
        let mut alerts=0;
        input.route(&cfg,true,now,|_|alerts+=1);
        if let Some(dest)=input.bound_addr() {
            let tx=UdpSocket::bind("127.0.0.1:0")?;
            for ty in [",F",",T"] {tx.send_to(&osc(&cfg.contact.zones[0].address,ty,&[]),dest)?;}
            input.route(&cfg,true,now,|_|alerts+=1);
        }
        assert_eq!(alerts,0);
        Ok(())
    }

    #[test]
    fn late_tick_expires_from_due_time_not_poll_time() {
        let cfg = crate::config::Settings::parse(
            "contact_hold_ms=100\ncontact_zone=0|1|/avatar/parameters/Test\n",
        )
        .contact;
        let mut gate = Gate::default();
        let now = Instant::now();
        let path = &cfg.zones[0].address;
        assert!(gate.track(path, 0., &cfg, now).is_none());
        assert!(gate.track(path, 1., &cfg, now).is_none());
        assert!(
            gate.mature(0, &cfg, now + Duration::from_secs(999))
                .is_none()
        );
    }

    #[test]
    fn release_on_next_poll_after_hold_does_not_eat_touch() {
        let cfg = crate::config::Settings::parse(
            "contact_hold_ms=100\ncontact_zone=0|1|/avatar/parameters/Test\n",
        )
        .contact;
        let mut gate = Gate::default();
        let now = Instant::now();
        let path = &cfg.zones[0].address;
        assert!(gate.track(path, 0., &cfg, now).is_none());
        assert!(gate.track(path, 1., &cfg, now).is_none());
        assert!(
            gate.mature(0, &cfg, now + Duration::from_millis(99))
                .is_none()
        );
        let d = gate.track(path, 0., &cfg, now + Duration::from_millis(104));
        assert_eq!(d.as_ref().map(|d| d.title), Some("VRChat touch"));
        assert!(!d.is_some_and(|d| d.valid_at(now + Duration::from_millis(451))));
    }

    #[test]
    fn release_only_uses_two_real_edges_and_survives_migration() {
        let saved = crate::config::Settings::parse("contact_trigger=release\ncontact_hold_ms=80\n");
        assert!(saved.serialize().contains("contact_trigger=release\n"));
        assert!(saved.serialize().contains("contact_hold_ms=80\n"));
        let mut cfg = saved.contact;
        cfg.zones[0].enabled = true;
        let a = &cfg.zones[0].address;
        let mut gate = Gate::default();
        let now = Instant::now();
        assert!(gate.track(a, 1., &cfg, now).is_none());
        assert!(gate.track(a, 0., &cfg, now).is_none());
        assert!(gate.track(a, 1., &cfg, now).is_none());
        assert!(
            gate.track(a, 0., &cfg, now + Duration::from_millis(50))
                .is_none()
        );
        assert!(
            gate.track(a, 1., &cfg, now + Duration::from_millis(100))
                .is_none()
        );
        assert!(
            gate.track(a, 0., &cfg, now + Duration::from_millis(190))
                .is_some()
        );
        assert!(
            gate.track(a, 0., &cfg, now + Duration::from_secs(8))
                .is_none()
        );
    }

    #[test]
    fn a_single_boolean_change_matures_without_repeated_input() -> std::io::Result<()> {
        let mut cfg = crate::config::Settings::parse("contact_hold_ms=100\n").contact;
        cfg.active = true;
        cfg.zones[0].enabled = true;
        cfg.port = 0;
        let mut rx = ContactInput::default();
        let now = Instant::now();
        let mut sent = vec![];
        rx.poll(&cfg, true, now, |d| sent.push(d));
        let peer = rx.bound_addr().ok_or(std::io::Error::other("not bound"))?;
        let tx = UdpSocket::bind("127.0.0.1:0")?;
        let (off, on) = sample_packets();
        tx.send_to(&off, peer)?;
        tx.send_to(&on, peer)?;
        rx.poll(&cfg, true, now, |d| sent.push(d));
        assert!(sent.is_empty());
        rx.poll(&cfg, true, now + Duration::from_millis(100), |d| {
            sent.push(d)
        });
        assert_eq!(sent.len(), 1);
        rx.poll(&cfg, true, now + Duration::from_secs(6), |d| sent.push(d));
        assert_eq!(sent.len(), 1);
        Ok(())
    }

    #[test]
    fn loopback_touch_notifies_once_and_drops_unsupported_datagrams() -> std::io::Result<()> {
        let mut rx = ContactInput::default();
        let now = std::time::Instant::now();
        let cfg = configured(0);
        let mut sent = vec![];
        assert_eq!(
            rx.poll(&cfg, false, now, |d| sent.push(d)),
            ContactStatus::WatchOffline
        );
        let addr = rx.bound_addr().ok_or(std::io::Error::other("not bound"))?;
        assert!(addr.ip().is_loopback());
        let tx = UdpSocket::bind("127.0.0.1:0")?;
        let (off, on) = sample_packets();
        rx.poll(&cfg, true, now, |_| {});
        for packet in [
            on.clone(),
            off.clone(),
            osc("/avatar/parameters/NotAllowed", ",T", &[]),
            osc(&cfg.zones[0].address, ",f", &f32::NAN.to_be_bytes()),
            osc(&cfg.zones[0].address, ",i", &2i32.to_be_bytes()),
            on.clone(),
            on.clone(),
        ] {
            tx.send_to(&packet, addr)?;
        }
        assert_eq!(
            rx.poll(&cfg, true, now, |d| sent.push(d)),
            ContactStatus::Listening
        );
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].label(), "Head");
        assert!(sent[0].valid_at(now));
        assert!(!sent[0].valid_at(now + Duration::from_secs(1)));
        tx.send_to(&off, addr)?;
        tx.send_to(&on, addr)?;
        rx.poll(&cfg, true, now + Duration::from_millis(100), |d| {
            sent.push(d)
        });
        assert_eq!(sent.len(), 1);
        let disabled = ContactSettings::default();
        assert_eq!(
            rx.poll(&disabled, true, now, |_| {}),
            ContactStatus::Disabled
        );
        assert!(!sent[0].valid_at(now));
        assert!(rx.bound_addr().is_none());
        Ok(())
    }

    #[test]
    fn zero_cooldown_does_not_repeat_or_overlap() {
        let mut cfg=crate::config::Settings::parse("contact_cooldown_ms=0\ncontact_hold_ms=0\ncontact_threshold_pct=0\n").contact;
        cfg.zones[0].enabled=true;
        let t=Instant::now();
        let mut gate=Gate::default();
        let p=&cfg.zones[0].address;
        assert!(gate.track(p,0.,&cfg,t).is_none());
        let first=gate.track(p,0.01,&cfg,t).expect("positive edge at threshold 0");
        assert!(gate.reserve(0,"test",&cfg,t).is_err());
        drop(first);
        assert!(gate.track(p,1.,&cfg,t).is_none());
        assert!(gate.track(p,0.,&cfg,t).is_none());
        assert!(gate.track(p,1.,&cfg,t).is_some());
        assert!(gate.mature(0,&cfg,t+Duration::from_secs(99999)).is_none());
        cfg=crate::config::Settings::parse("contact_cooldown_ms=18446744073709551615\ncontact_hold_ms=18446744073709551615\n").contact;
        assert_eq!(cfg.cooldown_ms,u64::MAX);
        let mut input=ContactInput::default();
        input.gate.last=Some(t);
        assert_eq!(input.cooldown_left(&cfg,t+Duration::from_millis(100)),u64::MAX-100);
        assert!(input.gate.reserve(0,"test",&cfg,t+Duration::from_secs(86400)).is_err());
        let _=simulate(&cfg,0); // A long hold cannot overflow Instant.
    }

    #[test]
    fn threshold_hysteresis_and_cooldown_are_cross_zone() {
        let mut state = Gate::default();
        let cfg = configured(9001);
        let a = &cfg.zones[0].address;
        let b = &cfg.zones[1].address;
        let t = Instant::now();
        assert!(state.track(a, 0.95, &cfg, t).is_none()); // Never arm from an initial on.
        assert!(state.track(a, 0.0, &cfg, t).is_none());
        assert!(state.track(a, 0.61, &cfg, t).is_none());
        let one = state.track(a, 0.67, &cfg, t);
        assert!(one.is_some());
        drop(one);
        assert!(state.track(a, 0.50, &cfg, t).is_none());
        assert!(state.track(b, 0.0, &cfg, t).is_none());
        assert!(
            state
                .track(b, 1.0, &cfg, t + Duration::from_millis(100))
                .is_none()
        );
        assert!(
            state
                .track(b, 1.0, &cfg, t + Duration::from_secs(3))
                .is_none()
        ); // Not deferred.
        state.track(b, 0.0, &cfg, t + Duration::from_secs(3));
        assert!(
            state
                .track(b, 1.0, &cfg, t + Duration::from_secs(3))
                .is_some()
        );
        assert!(
            state
                .track(a, 1.0, &cfg, t + Duration::from_secs(7))
                .is_none()
        ); // Held.
    }

    #[test]
    fn no_vibration_offline_or_after_avatar_change_and_no_port_stealing() -> std::io::Result<()> {
        let mut rx = ContactInput::default();
        let now = Instant::now();
        let cfg = configured(0);
        let mut sent = vec![];
        rx.poll(&cfg, false, now, |d| sent.push(d));
        let addr = rx.bound_addr().ok_or(std::io::Error::other("not bound"))?;
        let tx = UdpSocket::bind("127.0.0.1:0")?;
        let (off, on) = sample_packets();
        tx.send_to(&off, addr)?;
        tx.send_to(&on, addr)?;
        rx.poll(&cfg, false, now, |d| sent.push(d));
        assert!(sent.is_empty());
        tx.send_to(&on, addr)?;
        rx.poll(&cfg, true, now, |d| sent.push(d));
        assert!(sent.is_empty()); // No replay on connect.
        tx.send_to(&off, addr)?;
        tx.send_to(&on, addr)?;
        rx.poll(&cfg, true, now, |d| sent.push(d));
        assert_eq!(sent.len(), 1);
        let change = osc("/avatar/change", ",s", b"avtr_fixture\0\0\0\0");
        tx.send_to(&change, addr)?;
        rx.poll(&cfg, true, now, |d| sent.push(d));
        assert!(!sent[0].valid_at(now));
        let other = ContactSettings {
            port: addr.port(),
            ..cfg
        };
        let mut second = ContactInput::default();
        assert_eq!(
            second.poll(&other, true, now, |_| {}),
            ContactStatus::PortUnavailable
        );
        Ok(())
    }
}

#[cfg(test)]
mod config_and_sink_tests {
    use super::*;

    #[test]
    fn legacy_settings_are_off_and_new_settings_roundtrip_with_unique_addresses() {
        use crate::config::Settings;
        let mut cfg = Settings::parse("osc_port=9020\nwatch_flags=0\n");
        assert!(!cfg.contact.active);
        assert!(cfg.contact.zones.iter().all(|z| !z.enabled));
        assert_eq!(cfg.osc.port, 9020);
        cfg.contact.active = true;
        cfg.contact.port = 9101;
        cfg.contact.cooldown_ms = 4000;
        cfg.contact.threshold_pct = 83;
        cfg.contact.zones[0].enabled = true;
        assert!(cfg.contact.set_address(0, "/avatar/parameters/My.Head$5"));
        assert!(!cfg.contact.set_address(1, "/avatar/parameters/My.Head$5"));
        assert!(!cfg.contact.set_address(0, "/avatar/parameters/Head*"));
        assert!(!cfg.contact.set_address(0, "/input/MoveForward"));
        assert!(
            !cfg.contact
                .set_address(0, "/avatar/parameters/Head\ncontact_active=1")
        );
        let saved = Settings::parse(&cfg.serialize());
        assert_eq!(saved.contact, cfg.contact);
        assert_eq!(saved.osc.port, 9020);
    }

    #[test]
    fn reject_future_timetags_in_live_input() {
        let mut raw = b"#bundle\0".to_vec();
        raw.extend(0xF5FF_FFFF_0000_0000u64.to_be_bytes());
        let mut limit = MESSAGE_MAX;
        assert!(decode(&raw, 0, &mut limit, &mut Vec::new()).is_none());
    }

    #[test]
    fn manual_tests_share_cooldown_and_epoch_with_real_contacts() {
        let mut input = ContactInput::default();
        let mut c = ContactSettings::default();
        c.active = true;
        c.zones[1].enabled = true;
        let t = Instant::now();
        assert!(input.manual_test(&c, 0, t, false).is_err());
        let d = input.manual_test(&c, 0, t, true);
        assert!(d.is_ok());
        assert!(
            input
                .manual_test(&c, 2, t + Duration::from_secs(8), true)
                .is_err()
        ); // pending
        input.gate.reset();
        assert!(!d.as_ref().is_ok_and(|d| d.valid_at(t)));
        drop(d);
        let path = &c.zones[1].address;
        assert!(input.gate.track(path, 0., &c, t).is_none());
        assert!(input.gate.track(path, 1., &c, t).is_none());
        assert!(input.manual_test(&c, 0, t, true).is_err());
        assert!(
            input
                .manual_test(&c, 0, t + Duration::from_millis(2500), true)
                .is_ok()
        );
        assert_eq!(simulate(&c, 0), Some("VRChat touch"));
        assert!(!c.zones[0].enabled);
    }

    #[test]
    fn decoded_bundle_is_all_or_nothing_for_bad_framing() {
        let mut raw = vec![b'#', b'b', b'u', b'n', b'd', b'l', b'e', 0];
        raw.extend(1u64.to_be_bytes());
        let mut message = b"/avatar/parameters/Head".to_vec();
        message.extend([0, b',', b'T', 0, 0]);
        raw.extend((message.len() as u32).to_be_bytes());
        raw.extend(message);
        let mut limit = MESSAGE_MAX;
        let mut out = Vec::new();
        assert_eq!(decode(&raw, 0, &mut limit, &mut out), Some(()));
        assert_eq!(out, [Packet::Touch("/avatar/parameters/Head", 1.0)]);
        raw.extend([0, 0, 0, 8, 1, 2, 3, 4]);
        let mut malformed = Vec::new();
        let mut second_limit = MESSAGE_MAX;
        assert_eq!(decode(&raw, 0, &mut second_limit, &mut malformed), None);
    }

    #[test]
    fn notification_is_existing_app_alert_not_a_simulated_call() {
        let mut gate = Gate::default();
        let mut cfg = ContactSettings::default();
        cfg.zones[0].enabled = true;
        let t = Instant::now();
        let a = &cfg.zones[0].address;
        let _ = gate.track(a, 0.0, &cfg, t);
        let event = gate.track(a, 1.0, &cfg, t);
        assert!(event.is_some());
        let text = event.as_ref().map_or("", ContactDelivery::label);
        let tlv = crate::proto::build_notification(
            101,
            crate::proto::NotifStyle::App,
            None,
            "VRChat touch",
            text,
            1,
            1000,
        );
        assert_eq!(tlv.get_u64(0x02), Some(0x7F));
        assert_eq!(tlv.get_str(0x11), "com.nyades.pulse");
        assert_eq!(tlv.get_str(0x12), "msg");
    }
}
