//! Local-only VRChat contact ingestion. The sink owns the already-connected Watch D3 session.
#[cfg(test)]
use std::net::SocketAddr;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneRoute {
    pub enabled: bool,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactSettings {
    pub active: bool,
    pub port: u16,
    pub cooldown_ms: u16,
    pub threshold_pct: u8,
    pub zones: [ZoneRoute; BODY_ZONES.len()],
}

impl Default for ContactSettings {
    fn default() -> Self {
        Self {
            active: false,
            port: 9001,
            cooldown_ms: 2500,
            threshold_pct: 65,
            zones: BODY_ZONES.map(|(_, slug)| ZoneRoute {
                enabled: false,
                address: format!("{PREFIX}Nyades/Contact/{slug}"),
            }),
        }
    }
}

impl ContactSettings {
    pub fn ambiguous(&self, index: usize) -> bool {
        self.zones.get(index).is_none_or(|zone| {
            self.zones.iter().enumerate().any(|(i, other)| i != index && other.address == zone.address)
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

pub fn valid_address(path: &str) -> bool {
    path.len() <= 140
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

    pub fn valid_at(&self, now: Instant) -> bool {
        now <= self.expires && self.epoch.load(Ordering::Acquire) == self.generation
    }
}

#[derive(Debug, Default)]
struct Gate {
    armed: [bool; BODY_ZONES.len()],
    last: Option<Instant>,
    pending: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
}

impl Gate {
    fn reset(&mut self) {
        self.armed.fill(false);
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
        let armed = self.armed.get_mut(zone)?;
        let threshold = f32::from(cfg.threshold_pct.clamp(25, 90)) / 100.0;
        if level <= threshold * 0.5 {
            *armed = true;
            return None;
        }
        if level < threshold || !std::mem::replace(armed, false) {
            return None;
        }
        let cooldown = Duration::from_millis(u64::from(cfg.cooldown_ms.clamp(1000, 15_000)));
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < cooldown)
            || self
                .pending
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return None;
        }
        self.last = Some(now);
        Some(ContactDelivery {
            zone,
            expires: now + TTL,
            epoch: Arc::clone(&self.epoch),
            generation: self.epoch.load(Ordering::Acquire),
            _pending: Arc::new(Pending(Arc::clone(&self.pending))),
        })
    }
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
        if raw.get(8..16)? != 1u64.to_be_bytes() { return None; }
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
    ready: bool,
    discard_pending: bool,
    gate: Gate,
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

    #[cfg(test)]
    fn bound_addr(&self) -> Option<SocketAddr> {
        self.sock.as_ref()?.local_addr().ok()
    }

    pub fn poll(
        &mut self,
        cfg: &ContactSettings,
        ready: bool,
        now: Instant,
        mut deliver: impl FnMut(ContactDelivery),
    ) -> ContactStatus {
        let changed = self.cfg.as_ref() != Some(cfg);
        if self.sock.is_some() && ((!self.ready && ready) || changed) {
            self.discard_pending = true;
        }
        if changed || self.ready != ready {
            self.gate.reset();
            self.ready = ready;
        }
        if changed {
            if self.cfg.as_ref().is_none_or(|old| old.port != cfg.port) {
                self.sock = None;
                self.last_bind_attempt = None;
                self.discard_pending = false;
            }
            self.cfg = Some(cfg.clone());
        }
        let enabled = cfg.zones.iter().any(|z| z.enabled);
        if !cfg.active || !enabled {
            self.sock = None;
            self.last_bind_attempt = None;
            self.discard_pending = false;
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
        }
        let Some(sock) = &self.sock else {
            return ContactStatus::PortUnavailable;
        };
        let mut buf = [0u8; PACKET_MAX + 1];

        for _ in 0..64 {
            let (n, peer) = match sock.recv_from(&mut buf) {
                Ok(value) => value,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    self.discard_pending = false;
                    break;
                }
                Err(_) => break,
            };
            if !ready || self.discard_pending || !peer.ip().is_loopback() || n > PACKET_MAX {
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
                    Packet::AvatarChange => self.gate.reset(),
                    Packet::Touch(path, value) => {
                        if let Some(event) = self.gate.track(path, value, cfg, now) {
                            deliver(event);
                        }
                    }
                }
            }
        }
        if ready {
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
