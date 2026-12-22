//! Encrypted LAN / USB Phone Bridge client (`NPB1`) for connecting Nyades Pulse PC
//! to a Huawei Watch (full raw RFCOMM tunnel) or BLE Heart Rate (`0x180D`) monitor
//! through the Nyades Pulse Android APK.
//!
//! Wire protocol (`NPB1`):
//! 1. Client -> Server: `b"NPB1"` + `client_nonce[16]`
//! 2. Server -> Client: `b"NPB1"` + `server_nonce[16]` + `server_mac[32]`
//!    where `key = HKDF-SHA256(pin, client_nonce || server_nonce, "nyades-pulse-bridge-v1", 32)`
//!    and   `server_mac = HMAC-SHA256(key, "server-auth" || client_nonce || server_nonce)`.
//! 3. Client verifies `server_mac`, sends `client_mac[32]` (`"client-auth"`) + `req_mode[1]`.
//! 4. All subsequent packets are framed as `[u32 BE ct_len][AES-256-GCM(key, nonce, plain, "NPB1")]`
//!    with 12-byte nonces `[dir_byte, 0, 0, 0, counter_u64_be]` (`dir=1` C2S, `dir=2` S2C).

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

#[cfg(not(feature = "study"))]
use crate::crypto::{aes_gcm_decrypt, aes_gcm_encrypt, hkdf_sha256, hmac_sha256, random_bytes};
#[cfg(not(feature = "study"))]
use std::collections::VecDeque;
#[cfg(not(feature = "study"))]
use std::io::{Read, Write};
#[cfg(not(feature = "study"))]
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
#[cfg(not(feature = "study"))]
use std::sync::Condvar;

pub const DEFAULT_PORT: u16 = 39471;
pub const DISCOVERY_PORT: u16 = 39472;

#[cfg(not(feature = "study"))]
const MAGIC: &[u8; 4] = b"NPB1";
#[cfg(not(feature = "study"))]
const AAD: &[u8] = b"NPB1";
#[cfg(not(feature = "study"))]
const KDF_INFO: &[u8] = b"nyades-pulse-bridge-v1";

#[cfg(not(feature = "study"))]
const MODE_RFCOMM: u8 = 1;
#[cfg(not(feature = "study"))]
const MSG_RFCOMM_DATA: u8 = 0x01;
#[cfg(not(feature = "study"))]
const MSG_PING: u8 = 0x02;
#[cfg(not(feature = "study"))]
const MSG_PONG: u8 = 0x03;
#[cfg(not(feature = "study"))]
const MSG_BLE_SAMPLE: u8 = 0x04;
#[cfg(not(feature = "study"))]
const MSG_ERROR: u8 = 0x05;
#[cfg(not(feature = "study"))]
const MSG_CLOSE: u8 = 0x06;
#[cfg(not(feature = "study"))]
const MSG_READY: u8 = 0x07;
#[cfg(not(feature = "study"))]
const MSG_SESSION_CRED: u8 = 0x08;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeSessionCred {
    pub device_id: String,
    pub token: Vec<u8>,
}

pub(crate) fn parse_session_cred(raw: &[u8]) -> Option<BridgeSessionCred> {
    let v: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let device_id = v.get("device_id")?.as_str()?.trim().to_owned();
    let tok_hex = v.get("token")?.as_str()?.trim();
    if device_id.len() != 32 || !device_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let token = crate::crypto::hex_decode(tok_hex)?;
    if token.is_empty() {
        return None;
    }
    Some(BridgeSessionCred { device_id, token })
}

#[cfg(not(feature = "study"))]
const DIR_C2S: u8 = 1;
#[cfg(not(feature = "study"))]
const DIR_S2C: u8 = 2;
#[cfg(not(feature = "study"))]
const MAX_FRAME_LEN: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredPhone {
    pub host: String,
    pub port: u16,
    pub phone_name: String,
    pub watch_name: String,
    pub mode: String,
    pub seen_at: Instant,
}

static DISCOVERED: Mutex<Vec<DiscoveredPhone>> = Mutex::new(Vec::new());
static DISCOVERY_STARTED: AtomicBool = AtomicBool::new(false);

pub fn discovered_phones() -> Vec<DiscoveredPhone> {
    let now = Instant::now();
    let Ok(mut g) = DISCOVERED.lock() else {
        return Vec::new();
    };
    g.retain(|p| now.saturating_duration_since(p.seen_at) <= Duration::from_secs(12));
    g.clone()
}

pub fn ensure_discovery_listener() {
    #[cfg(feature = "study")]
    {
        let _ = &DISCOVERY_STARTED;
    }
    #[cfg(not(feature = "study"))]
    {
        if DISCOVERY_STARTED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("phone-bridge-disc".into())
            .spawn(discovery_loop);
    }
}

#[cfg(not(feature = "study"))]
fn discovery_loop() {
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
        DISCOVERY_STARTED.store(false, Ordering::Release);
        return;
    };
    let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 1024];
    loop {
        if let Ok((n, src)) = sock.recv_from(&mut buf)
            && let Some(slice) = buf.get(..n)
            && let Some(entry) = parse_beacon(slice, &src.ip().to_string())
            && let Ok(mut g) = DISCOVERED.lock()
        {
            if let Some(existing) = g.iter_mut().find(|p| p.host == entry.host && p.port == entry.port) {
                *existing = entry;
            } else {
                if g.len() >= 8 {
                    g.remove(0);
                }
                g.push(entry);
            }
        }
    }
}

pub(crate) fn parse_beacon(raw: &[u8], sender_ip: &str) -> Option<DiscoveredPhone> {
    let v: serde_json::Value = serde_json::from_slice(raw).ok()?;
    if v.get("proto")?.as_str()? != "NPB1" {
        return None;
    }
    let port = v
        .get("port")
        .and_then(serde_json::Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_PORT);
    let phone_name = v
        .get("phone")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Android Phone")
        .chars()
        .take(36)
        .collect();
    let watch_name = v
        .get("watch")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("Huawei Watch")
        .chars()
        .take(36)
        .collect();
    let mode = v
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("rfcomm")
        .chars()
        .take(16)
        .collect();
    Some(DiscoveredPhone {
        host: sender_ip.to_owned(),
        port,
        phone_name,
        watch_name,
        mode,
        seen_at: Instant::now(),
    })
}

#[cfg(not(feature = "study"))]
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(not(feature = "study"))]
pub(crate) fn derive_session_key(
    pin: &str,
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
) -> Result<[u8; 32], String> {
    let mut salt = [0u8; 32];
    salt[..16].copy_from_slice(client_nonce);
    salt[16..].copy_from_slice(server_nonce);
    let raw = hkdf_sha256(pin.as_bytes(), &salt, KDF_INFO, 32)?;
    raw.try_into()
        .map_err(|_| "Bridge KDF length mismatch".to_owned())
}

#[cfg(not(feature = "study"))]
pub(crate) fn compute_auth_mac(
    key: &[u8; 32],
    label: &[u8],
    client_nonce: &[u8; 16],
    server_nonce: &[u8; 16],
) -> Result<[u8; 32], String> {
    let mut msg = Vec::with_capacity(label.len() + 32);
    msg.extend_from_slice(label);
    msg.extend_from_slice(client_nonce);
    msg.extend_from_slice(server_nonce);
    hmac_sha256(key, &msg)
}

#[cfg(not(feature = "study"))]
fn build_nonce(dir: u8, counter: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0] = dir;
    n[4..12].copy_from_slice(&counter.to_be_bytes());
    n
}

#[cfg(not(feature = "study"))]
pub(crate) fn encrypt_frame(
    key: &[u8; 32],
    dir: u8,
    counter: &mut u64,
    msg_type: u8,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    let nonce = build_nonce(dir, *counter);
    *counter = counter.wrapping_add(1);
    let mut plain = Vec::with_capacity(1 + payload.len());
    plain.push(msg_type);
    plain.extend_from_slice(payload);
    let ct = aes_gcm_encrypt(key, &nonce, &plain, AAD)?;
    if ct.len() > MAX_FRAME_LEN {
        return Err("Phone Bridge frame exceeds maximum size.".into());
    }
    let mut wire = Vec::with_capacity(4 + ct.len());
    wire.extend_from_slice(&(ct.len() as u32).to_be_bytes());
    wire.extend_from_slice(&ct);
    Ok(wire)
}

#[cfg(not(feature = "study"))]
pub(crate) fn decrypt_frame(
    key: &[u8; 32],
    dir: u8,
    counter: &mut u64,
    ct: &[u8],
) -> Result<(u8, Vec<u8>), String> {
    let nonce = build_nonce(dir, *counter);
    *counter = counter.wrapping_add(1);
    let plain = aes_gcm_decrypt(key, &nonce, ct, AAD)
        .map_err(|_| "Phone Bridge frame authentication failed.".to_owned())?;
    let (&msg_type, rest) = plain
        .split_first()
        .ok_or_else(|| "Empty Phone Bridge frame.".to_owned())?;
    Ok((msg_type, rest.to_vec()))
}

#[cfg(not(feature = "study"))]
enum FrameRead {
    Frame(u8, Vec<u8>),
    TimedOut,
    Err(String),
}

#[cfg(not(feature = "study"))]
fn read_encrypted_frame_ex(
    stream: &mut TcpStream,
    key: &[u8; 32],
    rx_counter: &mut u64,
) -> FrameRead {
    let mut len_buf = [0u8; 4];
    let mut filled = 0usize;
    while filled < 4 {
        match stream.read(&mut len_buf[filled..]) {
            Ok(0) => return FrameRead::Err("Phone Bridge read closed (EOF).".into()),
            Ok(n) => filled += n,
            Err(e) if filled == 0 && matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {
                return FrameRead::TimedOut;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return FrameRead::Err(format!("Phone Bridge read closed ({e}).")),
        }
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len < 17 || len > MAX_FRAME_LEN {
        return FrameRead::Err(format!("Invalid Phone Bridge frame length ({len})."));
    }
    let mut ct = vec![0u8; len];
    if let Err(e) = stream.read_exact(&mut ct) {
        return FrameRead::Err(format!("Phone Bridge body read failed ({e})."));
    }
    match decrypt_frame(key, DIR_S2C, rx_counter, &ct) {
        Ok((mtype, body)) => FrameRead::Frame(mtype, body),
        Err(e) => FrameRead::Err(e),
    }
}

#[cfg(not(feature = "study"))]
fn read_encrypted_frame(
    stream: &mut TcpStream,
    key: &[u8; 32],
    rx_counter: &mut u64,
) -> Result<(u8, Vec<u8>), String> {
    match read_encrypted_frame_ex(stream, key, rx_counter) {
        FrameRead::Frame(mtype, body) => Ok((mtype, body)),
        FrameRead::TimedOut => Err("Phone Bridge read timed out.".into()),
        FrameRead::Err(e) => Err(e),
    }
}

/// Decodes a `MSG_BLE_SAMPLE` payload relayed from the Android Phone Bridge.
#[cfg(not(feature = "study"))]
pub(crate) fn decode_ble_sample(payload: &[u8]) -> Option<(crate::ble_hr::BleHrSample, Option<u8>)> {
    if payload.len() < 5 {
        return None;
    }
    let bpm = u16::from_be_bytes([payload[0], payload[1]]);
    let flags = payload[2];
    let contact_lost = (flags & 0x01) != 0;
    let has_bat = (flags & 0x02) != 0;
    let bat = if has_bat && payload[3] <= 100 {
        Some(payload[3])
    } else {
        None
    };
    let rr_count = usize::from(payload[4]);
    let mut rr_ms = Vec::with_capacity(rr_count);
    let mut pos = 5usize;
    for _ in 0..rr_count {
        let lo = *payload.get(pos)?;
        let hi = *payload.get(pos + 1)?;
        pos += 2;
        let ms = u16::from_be_bytes([lo, hi]);
        if (250..=2500).contains(&ms) {
            rr_ms.push(ms);
        }
    }
    Some((
        crate::ble_hr::BleHrSample {
            bpm,
            rr_ms,
            contact_supported: true,
            contact_detected: !contact_lost,
        },
        bat,
    ))
}

#[cfg(not(feature = "study"))]
struct SharedRx {
    buf: VecDeque<u8>,
    closed: Option<String>,
}

#[cfg(not(feature = "study"))]
struct WriterState {
    stream: TcpStream,
    tx_counter: u64,
}

/// Authenticated encrypted TCP tunnel implementing the exact same byte-stream semantics as
/// Windows `RfcommStream` so every Huawei Watch D3 feature runs transparently through Android.
#[cfg(not(feature = "study"))]
pub struct BridgeRfcomm {
    writer: Arc<Mutex<WriterState>>,
    key: [u8; 32],
    rx: Arc<(Mutex<SharedRx>, Condvar)>,
    closed: Arc<AtomicBool>,
}

#[cfg(not(feature = "study"))]
impl BridgeRfcomm {
    pub fn write_all(&self, mut data: &[u8]) -> Result<(), String> {
        if self.closed.load(Ordering::Acquire) {
            return Err("Phone Bridge link closed.".into());
        }
        let mut w = self
            .writer
            .lock()
            .map_err(|_| "Phone Bridge writer locked.".to_owned())?;
        while !data.is_empty() {
            let take = data.len().min(16_384);
            let chunk = data.get(..take).unwrap_or(&[]);
            let wire = encrypt_frame(&self.key, DIR_C2S, &mut w.tx_counter, MSG_RFCOMM_DATA, chunk)?;
            w.stream
                .write_all(&wire)
                .map_err(|e| format!("Phone Bridge send failed ({e})."))?;
            data = data.get(take..).unwrap_or(&[]);
        }
        let _ = w.stream.flush();
        Ok(())
    }

    pub fn try_call_write(&self, data: &[u8]) -> Result<usize, ()> {
        self.write_all(data).map(|()| data.len()).map_err(|_| ())
    }

    pub fn call_writable(&self, _budget: Duration) -> Result<(), ()> {
        if self.closed.load(Ordering::Acquire) {
            Err(())
        } else {
            Ok(())
        }
    }

    pub fn read_call(&self, out: &mut [u8], budget: Duration) -> Result<usize, ()> {
        self.read_with_timeout(out, budget).map_err(|_| ())
    }

    pub fn read_chunk(&self, out: &mut [u8]) -> Result<usize, String> {
        self.read_with_timeout(out, Duration::from_millis(120))
    }

    fn read_with_timeout(&self, out: &mut [u8], timeout: Duration) -> Result<usize, String> {
        let (lock, cv) = &*self.rx;
        let mut g = lock.lock().map_err(|_| "Phone Bridge rx locked.".to_owned())?;
        if g.buf.is_empty() && g.closed.is_none() && !timeout.is_zero() {
            let (ng, _) = cv
                .wait_timeout(g, timeout)
                .map_err(|_| "Phone Bridge rx wait failed.".to_owned())?;
            g = ng;
        }
        if !g.buf.is_empty() {
            let mut n = 0usize;
            while n < out.len() {
                let Some(b) = g.buf.pop_front() else { break };
                if let Some(dst) = out.get_mut(n) {
                    *dst = b;
                }
                n += 1;
            }
            return Ok(n);
        }
        if let Some(err) = &g.closed {
            return Err(err.clone());
        }
        Ok(0)
    }

    pub fn close_now(self) {
        drop(self);
    }
}

#[cfg(not(feature = "study"))]
impl Drop for BridgeRfcomm {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        if let Ok(mut w) = self.writer.lock() {
            if let Ok(wire) = encrypt_frame(&self.key, DIR_C2S, &mut w.tx_counter, MSG_CLOSE, &[]) {
                let _ = w.stream.write_all(&wire);
            }
            let _ = w.stream.shutdown(std::net::Shutdown::Both);
        }
        let (lock, cv) = &*self.rx;
        if let Ok(mut g) = lock.lock() {
            if g.closed.is_none() {
                g.closed = Some("Phone Bridge closed.".into());
            }
            cv.notify_all();
        }
    }
}

#[cfg(not(feature = "study"))]
fn resolve_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err("Enter your phone's IP address on Connection → Phone Bridge.".into());
    }
    let pair = format!("{trimmed}:{port}");
    let mut iter = pair
        .to_socket_addrs()
        .map_err(|e| format!("Could not resolve phone address '{trimmed}': {e}"))?;
    // Prefer IPv4 on local LAN so Android's IPv4 ServerSocket accepts cleanly.
    let mut fallback = None;
    for addr in iter.by_ref() {
        if addr.is_ipv4() {
            return Ok(addr);
        }
        if fallback.is_none() {
            fallback = Some(addr);
        }
    }
    fallback.ok_or_else(|| format!("No address found for '{trimmed}'."))
}

/// Connects to the Nyades Pulse Android APK PC Bridge (`NPB1`), performs mutual PIN
/// authentication, and returns `(watch_mac_u64, watch_name, BridgeRfcomm, Option<BridgeSessionCred>)`.
#[cfg(not(feature = "study"))]
pub fn connect_rfcomm(
    host: &str,
    port: u16,
    pin: &str,
    gate: crate::win::ConnectGate<'_>,
) -> Result<(u64, String, BridgeRfcomm, Option<BridgeSessionCred>), String> {
    gate.check()?;
    let pin_clean = pin.trim();
    if pin_clean.len() < 4 {
        return Err("Enter the 6-digit PIN shown in Nyades Pulse on your phone.".into());
    }
    let addr = resolve_addr(host, port)?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(7))
        .map_err(|e| format!("Could not reach Phone Bridge at {addr} ({e}). Check Wi-Fi or `adb forward`."))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(12)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(8)));
    gate.check()?;

    // 1. Send ClientHello
    let mut client_nonce = [0u8; 16];
    random_bytes(&mut client_nonce)?;
    let mut hello = [0u8; 20];
    hello[..4].copy_from_slice(MAGIC);
    hello[4..20].copy_from_slice(&client_nonce);
    stream
        .write_all(&hello)
        .map_err(|e| format!("Phone Bridge handshake send failed ({e})."))?;

    // 2. Receive ServerHello
    let mut srv = [0u8; 52];
    stream
        .read_exact(&mut srv)
        .map_err(|e| format!("Phone Bridge did not reply ({e})."))?;
    if &srv[..4] != MAGIC {
        return Err("Remote host is not running Nyades Pulse Phone Bridge.".into());
    }
    let mut server_nonce = [0u8; 16];
    server_nonce.copy_from_slice(&srv[4..20]);
    let server_mac = &srv[20..52];

    let key = derive_session_key(pin_clean, &client_nonce, &server_nonce)?;
    let expected_srv = compute_auth_mac(&key, b"server-auth", &client_nonce, &server_nonce)?;
    if !ct_eq(&expected_srv, server_mac) {
        return Err("Phone Bridge PIN mismatch. Check the 6-digit PIN in the Android app.".into());
    }

    // 3. Send ClientAuth + request RFCOMM tunnel
    let client_mac = compute_auth_mac(&key, b"client-auth", &client_nonce, &server_nonce)?;
    let mut cauth = [0u8; 33];
    cauth[..32].copy_from_slice(&client_mac);
    cauth[32] = MODE_RFCOMM;
    stream
        .write_all(&cauth)
        .map_err(|e| format!("Phone Bridge auth write failed ({e})."))?;

    // 4. Wait for optional MSG_SESSION_CRED followed by encrypted MSG_READY
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let mut rx_counter = 0u64;
    let mut shared_cred: Option<BridgeSessionCred> = None;
    let payload = loop {
        let (mtype, body) = read_encrypted_frame(&mut stream, &key, &mut rx_counter)?;
        match mtype {
            MSG_SESSION_CRED => {
                shared_cred = parse_session_cred(&body);
            }
            MSG_ERROR => {
                let msg = String::from_utf8_lossy(&body).into_owned();
                return Err(if msg.is_empty() {
                    "Phone Bridge could not connect to the watch.".into()
                } else {
                    msg
                });
            }
            MSG_READY => {
                if body.len() < 7 {
                    return Err("Unexpected Phone Bridge ready response.".into());
                }
                break body;
            }
            _ => return Err("Unexpected Phone Bridge ready response.".into()),
        }
    };
    let mac_u64 = u64::from_be_bytes([
        0, 0, payload[0], payload[1], payload[2], payload[3], payload[4], payload[5],
    ]);
    let watch_name_raw = String::from_utf8_lossy(payload.get(7..).unwrap_or(&[])).into_owned();
    let watch_name = if watch_name_raw.trim().is_empty() {
        "Huawei Watch (Phone Bridge)".to_owned()
    } else {
        watch_name_raw
    };

    // Switch TCP stream to long read timeout for background pump
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let reader_stream = stream
        .try_clone()
        .map_err(|e| format!("Phone Bridge socket clone failed ({e})."))?;

    let writer = Arc::new(Mutex::new(WriterState {
        stream,
        tx_counter: 0,
    }));
    let rx = Arc::new((
        Mutex::new(SharedRx {
            buf: VecDeque::with_capacity(8192),
            closed: None,
        }),
        Condvar::new(),
    ));
    let closed = Arc::new(AtomicBool::new(false));

    let rx_bg = Arc::clone(&rx);
    let writer_bg = Arc::clone(&writer);
    let closed_bg = Arc::clone(&closed);
    let _ = std::thread::Builder::new()
        .name("phone-bridge-rx".into())
        .spawn(move || {
            let mut rstream = reader_stream;
            let mut rctr = rx_counter;
            let mut last_io = Instant::now();
            loop {
                if closed_bg.load(Ordering::Acquire) {
                    break;
                }
                match read_encrypted_frame_ex(&mut rstream, &key, &mut rctr) {
                    FrameRead::Frame(MSG_RFCOMM_DATA, data) => {
                        last_io = Instant::now();
                        let (lock, cv) = &*rx_bg;
                        if let Ok(mut g) = lock.lock() {
                            g.buf.extend(data);
                            cv.notify_all();
                        }
                    }
                    FrameRead::Frame(MSG_PING, _) => {
                        last_io = Instant::now();
                        if let Ok(mut w) = writer_bg.lock()
                            && let Ok(wire) = encrypt_frame(&key, DIR_C2S, &mut w.tx_counter, MSG_PONG, &[])
                        {
                            let _ = w.stream.write_all(&wire);
                        }
                    }
                    FrameRead::Frame(MSG_PONG | MSG_BLE_SAMPLE, _) => {
                        last_io = Instant::now();
                    }
                    FrameRead::Frame(MSG_ERROR, msg) => {
                        let reason = String::from_utf8_lossy(&msg).into_owned();
                        finish_rx(&rx_bg, &closed_bg, if reason.is_empty() { "Phone Bridge error.".into() } else { reason });
                        break;
                    }
                    FrameRead::Frame(MSG_CLOSE, _) => {
                        finish_rx(&rx_bg, &closed_bg, "Phone Bridge closed by phone.".into());
                        break;
                    }
                    FrameRead::Frame(_, _) => {
                        last_io = Instant::now();
                    }
                    FrameRead::TimedOut => {
                        if last_io.elapsed() >= Duration::from_secs(36) {
                            finish_rx(&rx_bg, &closed_bg, "Phone Bridge keepalive timed out.".into());
                            break;
                        }
                        if let Ok(mut w) = writer_bg.lock()
                            && let Ok(wire) = encrypt_frame(&key, DIR_C2S, &mut w.tx_counter, MSG_PING, &[])
                            && w.stream.write_all(&wire).is_err()
                        {
                            finish_rx(&rx_bg, &closed_bg, "Phone Bridge disconnected.".into());
                            break;
                        }
                    }
                    FrameRead::Err(e) => {
                        finish_rx(&rx_bg, &closed_bg, e);
                        break;
                    }
                }
            }
        });

    Ok((
        mac_u64,
        watch_name,
        BridgeRfcomm {
            writer,
            key,
            rx,
            closed,
        },
        shared_cred,
    ))
}

#[cfg(not(feature = "study"))]
fn finish_rx(rx: &Arc<(Mutex<SharedRx>, Condvar)>, closed: &Arc<AtomicBool>, msg: String) {
    closed.store(true, Ordering::Release);
    let (lock, cv) = &**rx;
    if let Ok(mut g) = lock.lock() {
        if g.closed.is_none() {
            g.closed = Some(msg);
        }
        cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_beacon_parses_valid_json_and_rejects_foreign() {
        let valid = br#"{"proto":"NPB1","phone":"Pixel 9","port":39471,"watch":"HUAWEI WATCH D3","mode":"rfcomm"}"#;
        let parsed = parse_beacon(valid, "192.168.1.42");
        assert!(parsed.is_some());
        if let Some(p) = parsed {
            assert_eq!(p.host, "192.168.1.42");
            assert_eq!(p.port, 39471);
            assert_eq!(p.phone_name, "Pixel 9");
            assert_eq!(p.watch_name, "HUAWEI WATCH D3");
        }
        assert!(parse_beacon(br#"{"proto":"OTHER"}"#, "192.168.1.42").is_none());
        let cred = parse_session_cred(br#"{"device_id":"0123456789abcdef0123456789abcdef","token":"aabbccdd"}"#);
        assert!(cred.is_some());
        if let Some(c) = cred {
            assert_eq!(c.device_id, "0123456789abcdef0123456789abcdef");
            assert_eq!(c.token, vec![0xAA, 0xBB, 0xCC, 0xDD]);
        }
        assert!(parse_session_cred(br#"{"device_id":"short","token":"aa"}"#).is_none());
    }

    #[cfg(not(feature = "study"))]
    #[test]
    fn npb1_crypto_handshake_and_frame_roundtrip() -> Result<(), String> {
        let cn = [0x11u8; 16];
        let sn = [0x22u8; 16];
        let key = derive_session_key("482913", &cn, &sn)?;
        let mac_a = compute_auth_mac(&key, b"server-auth", &cn, &sn)?;
        let mac_b = compute_auth_mac(&key, b"server-auth", &cn, &sn)?;
        assert!(ct_eq(&mac_a, &mac_b));

        let wrong_key = derive_session_key("000000", &cn, &sn)?;
        let mac_wrong = compute_auth_mac(&wrong_key, b"server-auth", &cn, &sn)?;
        assert!(!ct_eq(&mac_a, &mac_wrong));

        let mut tx = 0u64;
        let mut rx = 0u64;
        let wire = encrypt_frame(&key, DIR_C2S, &mut tx, MSG_RFCOMM_DATA, b"\x5A\x00\x05hello")?;
        let ct = wire.get(4..).ok_or("missing ciphertext")?;
        let (mtype, plain) = decrypt_frame(&key, DIR_C2S, &mut rx, ct)?;
        assert_eq!(mtype, MSG_RFCOMM_DATA);
        assert_eq!(plain, b"\x5A\x00\x05hello");

        // BLE sample decoder check: BPM=78, flags=0x02 (has battery, contact ok), bat=84%, 2 RR intervals
        let ble_raw = [0x00, 78, 0x02, 84, 2, 0x03, 0x20, 0x03, 0x2A];
        let (sample, bat) = decode_ble_sample(&ble_raw).ok_or("decode ble")?;
        assert_eq!(sample.bpm, 78);
        assert_eq!(bat, Some(84));
        assert!(sample.contact_detected);
        assert_eq!(sample.rr_ms, vec![800, 810]);
        Ok(())
    }
}
