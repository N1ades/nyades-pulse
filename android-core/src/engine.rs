//! Native Android core engine: HR/HRV/HeartSpike tracker, BLE 0x2A37 parser,
//! Watch D3 Wrist Gesture detector, VRChat Pro OSC + Reactive Chatbox 2.0 sender,
//! LAN-capable VRChat 8-Zone Touch Alerts receiver, and Huawei HiChain / D3 protocol helpers.

use crate::crypto::{self, aes_cbc_decrypt, aes_gcm_decrypt, aes_gcm_encrypt, hkdf_sha256, hmac_sha256, sha256};
use crate::proto::{self, HICHAIN_GROUP_ID, Tlv};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

// ============================================================================
// 1. Live HR / HRV RMSSD / HeartSpike Tracker (matches desktop src/runtime.rs)
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HrSnapshotJson {
    pub live: bool,
    pub bpm: u16,
    pub smoothed_bpm: f32,
    pub avg_bpm: u16,
    pub min_bpm: u16,
    pub max_bpm: u16,
    pub baseline_bpm: u16,
    pub heart_spike: f32,
    pub heart_spike_active: bool,
    pub hrv_ms: Option<f32>,
    pub age_seconds: u32,
    pub zone: String,
    pub history: Vec<u16>,
}

pub struct HrTracker {
    live: bool,
    bpm: u16,
    smoothed: f32,
    baseline_bpm: f32,
    spike_active: bool,
    min_bpm: u16,
    max_bpm: u16,
    rr_ring: VecDeque<f32>,
    hrv_ms: Option<f32>,
    avg_win: VecDeque<u16>,
    history: VecDeque<u16>,
    last_beat: Option<Instant>,
    last_hist: Option<Instant>,
}

impl Default for HrTracker {
    fn default() -> Self {
        Self {
            live: false,
            bpm: 0,
            smoothed: 0.0,
            baseline_bpm: 0.0,
            spike_active: false,
            min_bpm: 0,
            max_bpm: 0,
            rr_ring: VecDeque::with_capacity(24),
            hrv_ms: None,
            avg_win: VecDeque::with_capacity(32),
            history: VecDeque::with_capacity(124),
            last_beat: None,
            last_hist: None,
        }
    }
}

impl HrTracker {
    pub fn avg(&self) -> u16 {
        if self.avg_win.is_empty() {
            return self.bpm;
        }
        let sum: u32 = self.avg_win.iter().map(|&v| u32::from(v)).sum();
        (sum / self.avg_win.len() as u32) as u16
    }

    pub fn ingest(&mut self, bpm: u16, rr_list: &[u16], smooth_pct: u8) {
        if bpm > 0 {
            self.live = true;
            self.bpm = bpm;
            self.last_beat = Some(Instant::now());
            let alpha = 1.0 - (f32::from(smooth_pct) / 100.0).clamp(0.0, 0.99);
            self.smoothed = if self.smoothed <= 1.0 {
                f32::from(bpm)
            } else {
                self.smoothed + (f32::from(bpm) - self.smoothed) * alpha
            };
            if self.baseline_bpm <= 1.0 {
                self.baseline_bpm = f32::from(bpm);
            } else {
                let delta = self.smoothed - self.baseline_bpm;
                let base_alpha = if delta > 8.0 { 0.004 } else { 0.015 };
                self.baseline_bpm += delta * base_alpha;
            }
            let spike_delta = (self.smoothed - self.baseline_bpm).max(0.0);
            if !self.spike_active && spike_delta >= 12.0 {
                self.spike_active = true;
            } else if self.spike_active && spike_delta < 8.0 {
                self.spike_active = false;
            }
            if self.min_bpm == 0 || bpm < self.min_bpm {
                self.min_bpm = bpm;
            }
            if bpm > self.max_bpm {
                self.max_bpm = bpm;
            }
            let now = Instant::now();
            if self.last_hist.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(850)) {
                self.last_hist = Some(now);
                self.avg_win.push_back(bpm);
                while self.avg_win.len() > 30 {
                    self.avg_win.pop_front();
                }
                self.history.push_back(bpm);
                while self.history.len() > 120 {
                    self.history.pop_front();
                }
            }
        }
        for &rr_ms in rr_list {
            let rr = f32::from(rr_ms);
            if (350.0..=1500.0).contains(&rr) {
                self.rr_ring.push_back(rr);
                while self.rr_ring.len() > 20 {
                    self.rr_ring.pop_front();
                }
            }
        }
        if self.rr_ring.len() >= 4 {
            let mut sum_sq = 0.0f32;
            let mut prev = None;
            let mut cnt = 0u32;
            for &v in &self.rr_ring {
                if let Some(p) = prev {
                    let d: f32 = v - p;
                    if d.abs() <= 250.0 {
                        sum_sq += d * d;
                        cnt += 1;
                    }
                }
                prev = Some(v);
            }
            if cnt >= 2 {
                self.hrv_ms = Some((sum_sq / cnt as f32).sqrt());
            }
        }
    }

    pub fn check_stale(&mut self) {
        if self.live && self.last_beat.is_some_and(|t| t.elapsed() >= Duration::from_secs(40)) {
            self.live = false;
            self.bpm = 0;
            self.smoothed = 0.0;
            self.spike_active = false;
        }
    }

    pub fn reset(&mut self) {
        self.min_bpm = if self.live { self.bpm } else { 0 };
        self.max_bpm = self.min_bpm;
        self.baseline_bpm = if self.live { f32::from(self.bpm) } else { 0.0 };
        self.spike_active = false;
        self.history.clear();
        self.avg_win.clear();
        self.rr_ring.clear();
        self.hrv_ms = None;
    }

    pub fn snapshot(&mut self) -> HrSnapshotJson {
        self.check_stale();
        let spike_delta = if self.live && self.baseline_bpm > 1.0 {
            (self.smoothed - self.baseline_bpm).max(0.0)
        } else {
            0.0
        };
        let heart_spike = ((spike_delta - 4.0) / 14.0).clamp(0.0, 1.0);
        let base_u16 = self.baseline_bpm.round() as u16;
        let spike_active = self.live && self.spike_active;
        HrSnapshotJson {
            live: self.live,
            bpm: self.bpm,
            smoothed_bpm: self.smoothed,
            avg_bpm: self.avg(),
            min_bpm: self.min_bpm,
            max_bpm: self.max_bpm,
            baseline_bpm: base_u16,
            heart_spike,
            heart_spike_active: spike_active,
            hrv_ms: self.hrv_ms,
            age_seconds: self.last_beat.map_or(40, |t| t.elapsed().as_secs().min(40) as u32),
            zone: hr_zone_label(self.bpm, base_u16, spike_active).to_owned(),
            history: self.history.iter().copied().collect(),
        }
    }
}

pub fn hr_zone_label(bpm: u16, baseline: u16, spike_active: bool) -> &'static str {
    if bpm == 0 {
        return "Idle";
    }
    if spike_active {
        return "Spike";
    }
    let base = i32::from(if baseline > 0 { baseline } else { 72 });
    let delta = i32::from(bpm) - base;
    if delta >= 30 || bpm >= 135 {
        "Adrenaline"
    } else if delta >= 15 || bpm >= 105 {
        "Active"
    } else if delta >= 6 {
        "Warm"
    } else {
        "Calm"
    }
}

// ============================================================================
// 2. Standard Bluetooth SIG BLE 0x2A37 Heart Rate Measurement Parser
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BleHrSample {
    pub bpm: u16,
    pub rr_ms: Vec<u16>,
    pub contact_supported: bool,
    pub contact_detected: bool,
}

pub fn parse_ble_hr_measurement(data: &[u8]) -> Option<BleHrSample> {
    let flags = *data.first()?;
    let bpm_16 = (flags & 0x01) != 0;
    let contact_bits = (flags >> 1) & 0x03;
    let contact_supported = contact_bits >= 2;
    let contact_detected = contact_bits == 3;
    let has_energy = (flags & 0x08) != 0;
    let has_rr = (flags & 0x10) != 0;

    let mut pos = 1usize;
    let bpm = if bpm_16 {
        let lo = *data.get(pos)?;
        let hi = *data.get(pos + 1)?;
        pos += 2;
        u16::from_le_bytes([lo, hi])
    } else {
        let v = *data.get(pos)?;
        pos += 1;
        u16::from(v)
    };

    if has_energy {
        if data.len() < pos + 2 {
            return None;
        }
        pos += 2;
    }

    let mut rr_ms = Vec::new();
    if has_rr {
        while pos + 2 <= data.len() {
            let lo = *data.get(pos)?;
            let hi = *data.get(pos + 1)?;
            pos += 2;
            let raw = u16::from_le_bytes([lo, hi]);
            if raw > 0 {
                let ms = ((u32::from(raw) * 1000 + 512) / 1024).min(u32::from(u16::MAX)) as u16;
                if (250..=2500).contains(&ms) {
                    rr_ms.push(ms);
                }
            }
        }
    }

    Some(BleHrSample {
        bpm,
        rr_ms,
        contact_supported,
        contact_detected,
    })
}

// ============================================================================
// 3. Wrist Gesture Detector (DoubleTwist & DoubleShake, matches src/gesture.rs)
// ============================================================================

#[derive(Default)]
pub struct GestureDetector {
    gyro_scale: f64,
    twist_axis: usize,
    twist_sign: i8,
    twist_first_ms: Option<u64>,
    twist_cooldown_until_ms: u64,
    shake_rearmed: bool,
    shake_peaks: u8,
    shake_last_peak_ms: Option<u64>,
    shake_cooldown_until_ms: u64,
}

impl GestureDetector {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Returns `0` = none, `1` = DoubleTwist, `2` = DoubleShake.
    pub fn ingest_sample(
        &mut self,
        acc: [i16; 3],
        gyro: [i16; 3],
        gyro_res: f64,
        utc_ms: u64,
        sensitivity_pct: u8,
    ) -> i32 {
        self.gyro_scale = if gyro_res.is_finite() && (1e-5..=5e-2).contains(&gyro_res) {
            gyro_res
        } else {
            0.001_065
        };
        let sens = f64::from(sensitivity_pct.clamp(20, 100));
        let factor = 1.52 - sens * 0.008;
        let twist_rad_s = 3.8 * factor;
        let shake_delta_g = 1.45 * factor;

        let g = [
            f64::from(gyro[0]) * self.gyro_scale,
            f64::from(gyro[1]) * self.gyro_scale,
            f64::from(gyro[2]) * self.gyro_scale,
        ];
        let (dom_axis, dom_val) = g
            .iter()
            .copied()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap_or((0, 0.0));

        if utc_ms >= self.twist_cooldown_until_ms && dom_val.abs() >= twist_rad_s {
            let sign = if dom_val > 0.0 { 1i8 } else { -1i8 };
            match self.twist_first_ms {
                Some(first_t) if utc_ms.saturating_sub(first_t) > 720 => {
                    self.twist_axis = dom_axis;
                    self.twist_sign = sign;
                    self.twist_first_ms = Some(utc_ms);
                }
                Some(first_t)
                    if utc_ms.saturating_sub(first_t) >= 110
                        && dom_axis == self.twist_axis
                        && sign == -self.twist_sign =>
                {
                    self.twist_first_ms = None;
                    self.twist_cooldown_until_ms = utc_ms.saturating_add(1300);
                    self.shake_cooldown_until_ms = utc_ms.saturating_add(900);
                    self.shake_peaks = 0;
                    return 1;
                }
                None => {
                    self.twist_axis = dom_axis;
                    self.twist_sign = sign;
                    self.twist_first_ms = Some(utc_ms);
                }
                _ => {}
            }
        }

        let acc_g = [
            f64::from(acc[0]) / 4096.0,
            f64::from(acc[1]) / 4096.0,
            f64::from(acc[2]) / 4096.0,
        ];
        let mag_g = (acc_g[0] * acc_g[0] + acc_g[1] * acc_g[1] + acc_g[2] * acc_g[2]).sqrt();
        let excess_g = (mag_g - 1.0).abs();
        if excess_g < shake_delta_g * 0.5 {
            self.shake_rearmed = true;
        } else if utc_ms >= self.shake_cooldown_until_ms
            && self.shake_rearmed
            && excess_g >= shake_delta_g
        {
            self.shake_rearmed = false;
            match self.shake_last_peak_ms {
                Some(last_t) if utc_ms.saturating_sub(last_t) > 650 => {
                    self.shake_peaks = 1;
                    self.shake_last_peak_ms = Some(utc_ms);
                }
                Some(last_t) if utc_ms.saturating_sub(last_t) >= 110 => {
                    self.shake_peaks = self.shake_peaks.saturating_add(1);
                    self.shake_last_peak_ms = Some(utc_ms);
                    if self.shake_peaks >= 2 {
                        self.shake_peaks = 0;
                        self.shake_last_peak_ms = None;
                        self.shake_cooldown_until_ms = utc_ms.saturating_add(1500);
                        self.twist_cooldown_until_ms = utc_ms.saturating_add(900);
                        self.twist_first_ms = None;
                        return 2;
                    }
                }
                None => {
                    self.shake_peaks = 1;
                    self.shake_last_peak_ms = Some(utc_ms);
                }
                _ => {}
            }
        }
        0
    }
}

// ============================================================================
// 4. VRChat Pro OSC Sender + Reactive Chatbox 2.0 + LAN 8-Zone Touch Receiver
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OscVal {
    Float(f32),
    Int(i32),
    Bool(bool),
}

fn push_osc_str(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

pub fn encode_osc(addr: &str, val: OscVal) -> Vec<u8> {
    let mut b = Vec::with_capacity(addr.len() + 16);
    push_osc_str(&mut b, addr);
    match val {
        OscVal::Float(v) => {
            push_osc_str(&mut b, ",f");
            b.extend_from_slice(&v.to_be_bytes());
        }
        OscVal::Int(v) => {
            push_osc_str(&mut b, ",i");
            b.extend_from_slice(&v.to_be_bytes());
        }
        OscVal::Bool(v) => push_osc_str(&mut b, if v { ",T" } else { ",F" }),
    }
    b
}

pub fn encode_chatbox(msg: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(msg.len() + 36);
    push_osc_str(&mut b, "/chatbox/input");
    push_osc_str(&mut b, ",sTT");
    push_osc_str(&mut b, msg);
    b
}

fn clamp_chatbox(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= 144 {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(143).collect();
    out.push('…');
    out
}

#[derive(Clone, Debug, Deserialize)]
pub struct OscTickInput {
    pub host: String,
    pub port: u16,
    pub pack_vrcosc: bool,
    pub pack_nyades: bool,
    pub pack_classic: bool,
    pub pack_digits: bool,
    pub chatbox: bool,
    pub chatbox_smart: bool,
    pub chatbox_music: bool,
    pub chatbox_tpl: String,
    pub chatbox_interval_ms: u32,
    pub connected: bool,
    pub bpm: u16,
    pub smoothed_bpm: f32,
    pub avg_bpm: u16,
    pub baseline_bpm: u16,
    pub heart_spike: f32,
    pub heart_spike_active: bool,
    pub off_wrist: bool,
    pub spo2: Option<u8>,
    pub battery: Option<u8>,
    pub hrv_ms: Option<f32>,
    pub steps: u32,
    pub beat_pulse: bool,
    pub beat_toggle: bool,
    pub now_playing: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct OscTickOutput {
    pub ok: bool,
    pub sent_packets: u32,
    pub chatbox_preview: String,
    pub error: Option<String>,
}

pub struct VrchatOscEngine {
    sock: UdpSocket,
    last_target: String,
    last_sent: HashMap<String, OscVal>,
    last_chat: Instant,
    last_afk_chat: Option<String>,
}

impl VrchatOscEngine {
    pub fn new() -> Result<Self, String> {
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self {
            sock,
            last_target: String::new(),
            last_sent: HashMap::new(),
            last_chat: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
            last_afk_chat: None,
        })
    }

    pub fn format_chatbox(inp: &OscTickInput, cal_i: i32) -> String {
        let track_clean = inp.now_playing.trim();
        let track_line = if track_clean.is_empty() || track_clean.eq_ignore_ascii_case("idle") {
            String::new()
        } else {
            format!("♪ {track_clean}")
        };
        if inp.off_wrist && inp.chatbox_smart {
            let mut afk = String::from("♡ Watch off wrist · AFK");
            if inp.chatbox_music && !track_line.is_empty() {
                afk.push('\n');
                afk.push_str(&track_line);
            }
            return clamp_chatbox(&afk);
        }
        let delta_i = if inp.baseline_bpm > 0 && inp.bpm > 0 {
            i32::from(inp.bpm) - i32::from(inp.baseline_bpm)
        } else {
            0
        };
        let delta_str = if delta_i > 0 {
            format!("+{delta_i}")
        } else {
            delta_i.to_string()
        };
        let zone = hr_zone_label(inp.bpm, inp.baseline_bpm, inp.heart_spike_active);
        let tpl = if inp.chatbox_tpl.trim().is_empty() {
            "{beat} {bpm} BPM · {zone}"
        } else {
            inp.chatbox_tpl.as_str()
        };
        let mut msg = tpl
            .replace("{beat}", if inp.beat_pulse { "♥" } else { "♡" })
            .replace("{bpm}", &cal_i.to_string())
            .replace("{avg}", &inp.avg_bpm.to_string())
            .replace("{bat}", &inp.battery.map_or_else(|| "--".into(), |b| b.to_string()))
            .replace("{hrv}", &inp.hrv_ms.map_or_else(|| "--".into(), |h| format!("{h:.0}")))
            .replace("{steps}", &inp.steps.to_string())
            .replace("{spo2}", &inp.spo2.map_or_else(|| "--".into(), |v| format!("{v}%")))
            .replace("{zone}", zone)
            .replace("{delta}", &delta_str)
            .replace("{track}", &track_line)
            .replace("{status}", if inp.off_wrist { "AFK" } else { "" });

        if inp.chatbox_smart && !tpl.contains("{zone}") && inp.bpm > 0 {
            msg.push_str(" · ");
            msg.push_str(zone);
        }
        if inp.chatbox_music && !tpl.contains("{track}") && !track_line.is_empty() {
            msg.push('\n');
            msg.push_str(&track_line);
        }
        clamp_chatbox(&msg)
    }

    pub fn tick(&mut self, inp: &OscTickInput) -> OscTickOutput {
        let bpm_f = if inp.smoothed_bpm > 1.0 {
            inp.smoothed_bpm
        } else {
            f32::from(inp.bpm)
        };
        let cal_i = bpm_f.round().clamp(0.0, 255.0) as i32;
        let chat_preview = Self::format_chatbox(inp, cal_i);

        let target_key = format!("{}:{}", inp.host.trim(), inp.port);
        if target_key != self.last_target {
            self.last_target = target_key.clone();
            self.last_sent.clear();
            self.last_afk_chat = None;
        }
        let dest = inp
            .host
            .trim()
            .parse::<Ipv4Addr>()
            .ok()
            .map(|ip| SocketAddr::from((ip, inp.port)))
            .or_else(|| {
                (inp.host.trim(), inp.port)
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut it| it.find(SocketAddr::is_ipv4))
            });
        let Some(dest) = dest else {
            return OscTickOutput {
                ok: false,
                sent_packets: 0,
                chatbox_preview: chat_preview,
                error: Some("Invalid VRChat host IP".into()),
            };
        };

        let norm = (bpm_f / 255.0).clamp(0.0, 1.0);
        let range = ((bpm_f - 40.0) / 140.0).clamp(0.0, 1.0);
        let signed = range * 2.0 - 1.0;
        let bat_f = inp.battery.map_or(0.0, |b| f32::from(b) / 100.0);
        let has_hr = inp.connected && inp.bpm > 0;

        let mut specs: Vec<(&'static str, OscVal, bool)> = Vec::with_capacity(24);
        if inp.pack_vrcosc {
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Normalised", OscVal::Float(norm), has_hr));
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Connected", OscVal::Bool(inp.connected), has_hr));
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Value", OscVal::Int(cal_i), has_hr));
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Average", OscVal::Int(i32::from(inp.avg_bpm)), has_hr));
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Beat", OscVal::Bool(inp.beat_pulse), has_hr));
            specs.push(("/avatar/parameters/VRCOSC/Heartrate/Enabled", OscVal::Bool(inp.connected), has_hr));
        }
        if inp.pack_nyades {
            specs.push(("/avatar/parameters/NyadesCounter/HeartRateValue", OscVal::Float(norm), has_hr));
            specs.push((
                "/avatar/parameters/Nyades/HeartSpike",
                OscVal::Float(inp.heart_spike.clamp(0.0, 1.0)),
                has_hr && inp.baseline_bpm > 0,
            ));
            specs.push((
                "/avatar/parameters/Nyades/HeartSpikeActive",
                OscVal::Bool(inp.heart_spike_active),
                has_hr && inp.baseline_bpm > 0,
            ));
            specs.push((
                "/avatar/parameters/Nyades/OffWrist",
                OscVal::Bool(inp.off_wrist),
                inp.connected || inp.off_wrist,
            ));
        }
        if inp.pack_classic {
            specs.push(("/avatar/parameters/HR", OscVal::Int(cal_i), has_hr));
            specs.push(("/avatar/parameters/HRPercent", OscVal::Float(range), has_hr));
            specs.push(("/avatar/parameters/floatHR", OscVal::Float(signed), has_hr));
            specs.push(("/avatar/parameters/isHRConnected", OscVal::Bool(inp.connected), has_hr));
            specs.push(("/avatar/parameters/HeartBeatToggle", OscVal::Bool(inp.beat_toggle), has_hr));
            specs.push(("/avatar/parameters/HRBattery", OscVal::Float(bat_f), inp.battery.is_some()));
        }
        if inp.pack_digits {
            specs.push(("/avatar/parameters/onesHR", OscVal::Int(cal_i % 10), has_hr));
            specs.push(("/avatar/parameters/tensHR", OscVal::Int((cal_i / 10) % 10), has_hr));
            specs.push(("/avatar/parameters/hundredsHR", OscVal::Int((cal_i / 100) % 10), has_hr));
        }

        let mut sent = 0u32;
        let mut active_paths = HashSet::with_capacity(specs.len());
        let mut err: Option<String> = None;

        for (addr, val, active) in specs {
            if !active {
                continue;
            }
            active_paths.insert(addr);
            if self.last_sent.get(addr).copied() != Some(val) {
                let pkt = encode_osc(addr, val);
                match self.sock.send_to(&pkt, dest) {
                    Ok(_) => {
                        sent += 1;
                        self.last_sent.insert(addr.to_owned(), val);
                    }
                    Err(e) => err = Some(e.to_string()),
                }
            }
        }
        self.last_sent.retain(|k, _| active_paths.contains(k.as_str()));

        let interval = Duration::from_millis(u64::from(inp.chatbox_interval_ms.clamp(1500, 15000)));
        if inp.chatbox && self.last_chat.elapsed() >= interval {
            if inp.off_wrist && inp.chatbox_smart {
                if self.last_afk_chat.as_deref() != Some(chat_preview.as_str()) {
                    self.last_chat = Instant::now();
                    if self.sock.send_to(&encode_chatbox(&chat_preview), dest).is_ok() {
                        sent += 1;
                        self.last_afk_chat = Some(chat_preview.clone());
                    }
                }
            } else if has_hr {
                self.last_afk_chat = None;
                self.last_chat = Instant::now();
                if self.sock.send_to(&encode_chatbox(&chat_preview), dest).is_ok() {
                    sent += 1;
                }
            }
        }

        OscTickOutput {
            ok: err.is_none(),
            sent_packets: sent,
            chatbox_preview: chat_preview,
            error: err,
        }
    }

    pub fn send_bool(&self, host: &str, port: u16, addr: &str, value: bool) -> Result<(), String> {
        let dest = (host.trim(), port)
            .to_socket_addrs()
            .map_err(|e| e.to_string())?
            .find(SocketAddr::is_ipv4)
            .ok_or("No IPv4 address for VRChat host")?;
        let pkt = encode_osc(addr, OscVal::Bool(value));
        self.sock.send_to(&pkt, dest).map_err(|e| e.to_string())?;
        Ok(())
    }
}

// ============================================================================
// 5. VRChat 8-Zone Touch Alerts UDP Listener (LAN-capable for Phone <-> PC/Quest)
// ============================================================================

pub const BODY_ZONES: [(&str, &str, &str); 8] = [
    ("Head", "/avatar/parameters/Nyades/Contact/Head", "soft"),
    ("Chest", "/avatar/parameters/Nyades/Contact/Chest", "heartbeat"),
    ("Back", "/avatar/parameters/Nyades/Contact/Back", "strong"),
    ("Hips", "/avatar/parameters/Nyades/Contact/Hips", "soft"),
    ("Left hand", "/avatar/parameters/Nyades/Contact/LeftHand", "double"),
    ("Right hand", "/avatar/parameters/Nyades/Contact/RightHand", "double"),
    ("Left foot", "/avatar/parameters/Nyades/Contact/LeftFoot", "tap"),
    ("Right foot", "/avatar/parameters/Nyades/Contact/RightFoot", "tap"),
];

#[derive(Clone, Debug, Deserialize)]
pub struct TouchZoneCfg {
    pub enabled: bool,
    pub address: String,
    pub haptic: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TouchPollConfig {
    pub port: u16,
    pub threshold_pct: u8,
    pub cooldown_ms: u64,
    pub zones: Vec<TouchZoneCfg>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TouchTriggeredEvent {
    pub zone_index: usize,
    pub label: String,
    pub haptic: String,
    pub value: f32,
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

fn decode_touch_osc<'a>(raw: &'a [u8], depth: u8, out: &mut Vec<(&'a str, f32)>) -> Option<()> {
    if depth > 4 || out.len() >= 24 {
        return None;
    }
    let (address, mut tail) = osc_str(raw)?;
    if address == "#bundle" {
        tail = tail.get(8..)?;
        while !tail.is_empty() {
            let bytes = u32::from_be_bytes(tail.get(..4)?.try_into().ok()?) as usize;
            if bytes == 0 || !bytes.is_multiple_of(4) {
                return None;
            }
            tail = tail.get(4..)?;
            decode_touch_osc(tail.get(..bytes)?, depth + 1, out)?;
            tail = tail.get(bytes..)?;
        }
        return Some(());
    }
    let (tag, data) = osc_str(tail)?;
    if !address.starts_with("/avatar/parameters/") {
        return Some(());
    }
    let val = match (tag, data) {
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
    out.push((address, val));
    Some(())
}

pub struct TouchReceiver {
    sock: Option<UdpSocket>,
    bound_port: u16,
    armed: [bool; 8],
    last_fire: Option<Instant>,
}

impl Default for TouchReceiver {
    fn default() -> Self {
        Self {
            sock: None,
            bound_port: 0,
            armed: [true; 8],
            last_fire: None,
        }
    }
}

impl TouchReceiver {
    pub fn stop(&mut self) {
        self.sock = None;
        self.bound_port = 0;
        self.armed = [true; 8];
    }

    pub fn poll(&mut self, cfg: &TouchPollConfig) -> Result<Option<TouchTriggeredEvent>, String> {
        if self.sock.is_none() || self.bound_port != cfg.port {
            self.sock = None;
            // Bind 0.0.0.0 so VRChat running on PC or Quest over Wi-Fi can send contact OSC to Android!
            let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, cfg.port))
                .map_err(|e| format!("UDP {} bind failed: {e}", cfg.port))?;
            s.set_nonblocking(true).map_err(|e| e.to_string())?;
            self.sock = Some(s);
            self.bound_port = cfg.port;
            self.armed = [true; 8];
        }
        let Some(sock) = &self.sock else {
            return Ok(None);
        };
        let threshold = f32::from(cfg.threshold_pct.clamp(10, 100)) / 100.0;
        let cooldown = Duration::from_millis(cfg.cooldown_ms.clamp(250, 30_000));
        let now = Instant::now();
        let mut buf = [0u8; 2048];
        let mut triggered = None;

        for _ in 0..32 {
            let n = match sock.recv(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            };
            let mut decoded = Vec::new();
            let _ = decode_touch_osc(&buf[..n], 0, &mut decoded);
            for (addr, level) in decoded {
                let Some((idx, zone)) = cfg
                    .zones
                    .iter()
                    .enumerate()
                    .find(|(_, z)| z.enabled && z.address == addr)
                else {
                    continue;
                };
                if idx >= 8 {
                    continue;
                }
                if level <= threshold * 0.5 {
                    self.armed[idx] = true;
                } else if level >= threshold && self.armed[idx] {
                    self.armed[idx] = false;
                    let cooling = self
                        .last_fire
                        .is_some_and(|t| now.saturating_duration_since(t) < cooldown);
                    if !cooling && triggered.is_none() {
                        self.last_fire = Some(now);
                        let label = BODY_ZONES
                            .get(idx)
                            .map_or("Avatar touch", |(l, _, _)| *l)
                            .to_owned();
                        triggered = Some(TouchTriggeredEvent {
                            zone_index: idx,
                            label,
                            haptic: zone.haptic.clone(),
                            value: level,
                        });
                    }
                }
            }
        }
        Ok(triggered)
    }
}

// ============================================================================
// 6. Huawei Watch D3 HiChain + Post-Auth + Weather Forecast + Gallery Helpers
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProductInfo {
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub name: String,
}

impl ProductInfo {
    pub fn parse(tlv: &Tlv) -> Self {
        Self {
            firmware: tlv.get_str(0x07),
            serial: tlv.get_str(0x09),
            model: tlv.get_str(0x0A),
            name: tlv.get_str(0x0F),
        }
    }
}

/// Stateful HiChain ISO authentication helper matching desktop `Session::run_hichain`.
pub struct HiChainState {
    pub op: u8,
    pub req_id: u64,
    pub dev_id: Vec<u8>,
    pub key: Vec<u8>,
    pub seed: [u8; 32],
    pub r_self: [u8; 16],
    pub psk: [u8; 32],
    pub salt: Vec<u8>,
    pub iso_key: Vec<u8>,
    pub chal: [u8; 16],
    pub auth_token: Option<Vec<u8>>,
}

impl HiChainState {
    pub fn start(op: u8, key: &[u8], dev_id: &str, req_id: u64) -> Result<(Self, Vec<u8>), String> {
        let mut seed = [0u8; 32];
        let mut r_self = [0u8; 16];
        crypto::random_bytes(&mut seed)?;
        crypto::random_bytes(&mut r_self)?;
        let dev_bytes = dev_id.as_bytes().to_vec();
        let self_hex = crypto::hex_encode(&dev_bytes);
        let mut p1 = format!(
            "\"isoSalt\":\"{}\",\"peerAuthId\":\"{self_hex}\",\"operationCode\":{op},\"seed\":\"{}\",\"peerUserType\":0",
            crypto::hex_encode(&r_self),
            crypto::hex_encode(&seed)
        );
        if op == 2 {
            let _ = write!(
                p1,
                ",\"pkgName\":\"com.huawei.devicegroupmanage\",\"serviceType\":\"{HICHAIN_GROUP_ID}\",\"keyLength\":32"
            );
        }
        let st = Self {
            op,
            req_id,
            dev_id: dev_bytes,
            key: key.to_vec(),
            seed,
            r_self,
            psk: [0u8; 32],
            salt: Vec::new(),
            iso_key: Vec::new(),
            chal: [0u8; 16],
            auth_token: None,
        };
        let tlv = st.build_tlv(1, &p1, op == 2);
        Ok((st, tlv.serialize()))
    }

    fn build_tlv(&self, msg_no: u8, payload: &str, dev_lvl: bool) -> Tlv {
        let msg = if self.op == 2 { msg_no | 0x10 } else { msg_no };
        let dev = String::from_utf8_lossy(&self.dev_id);
        let mut s = format!(
            "{{\"authForm\":0,\"payload\":{{\"version\":{{\"minVersion\":\"1.0.0\",\"currentVersion\":\"2.0.16\"}},{payload}}},\"groupAndModuleVersion\":\"2.0.1\",\"message\":{msg}"
        );
        if self.op == 1 {
            let _ = write!(
                s,
                ",\"requestId\":\"{}\",\"groupId\":\"{HICHAIN_GROUP_ID}\",\"groupName\":\"health_group_name\",\"groupOp\":2,\"groupType\":256,\"peerDeviceId\":\"{dev}\",\"connDeviceId\":\"{dev}\",\"appId\":\"com.huawei.health\",\"ownerName\":\"\"",
                self.req_id
            );
        }
        if dev_lvl {
            s.push_str(",\"isDeviceLevel\":false");
        }
        s.push('}');
        Tlv::new()
            .add(0x01, s.into_bytes())
            .u8(0x02, self.op)
            .add(0x03, self.req_id.to_be_bytes().to_vec())
    }

    /// Processes a `01/28` reply TLV body and returns `(status, next_tlv_or_result_key)`:
    /// - `status == 0`: send `bytes` as next `01/28` TLV
    /// - `status == 1`: finished! `bytes` is the output (`auth_token` for `op=1`, `session_key` for `op=2`)
    pub fn process_reply(&mut self, reply_body: &[u8]) -> Result<(u8, Vec<u8>), String> {
        let pt = Tlv::parse(reply_body).ok_or("HiChain malformed TLV")?;
        if let Some(rc) = pt.get_u64(0x7F)
            && rc != u64::from(proto::RESULT_OK)
            && rc != 0
        {
            return Err(format!("HiChain error 0x{rc:X}"));
        }
        if pt.get(0x04).and_then(|v| v.first().copied()).unwrap_or(1) != 0 {
            if let Some(tok) = self.auth_token.clone() {
                return Ok((1, tok));
            }
            let key = hkdf_sha256(&self.iso_key, &self.salt, b"hichain_return_key", 32)?;
            return Ok((1, key));
        }
        let raw = pt.get(0x01).ok_or("HiChain missing JSON")?;
        if proto::json_str(raw, "groupErrorMsg").is_some()
            || proto::json_i64(raw, "groupErrorMsg").is_some()
        {
            return Err("Saved Pulse session rejected — tap Pair Watch".into());
        }
        if let Some(ec) = proto::json_i64(raw, "errorCode")
            && ec != 0
        {
            return Err(format!("HiChain rejected ({ec})"));
        }

        if proto::json_str(raw, "isoSalt").is_some() {
            let r_peer = proto::json_str(raw, "isoSalt")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No isoSalt")?;
            let id_peer = proto::json_str(raw, "peerAuthId")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No peerAuthId")?;
            let tok_peer = proto::json_str(raw, "token")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No peer token")?;

            self.psk = hmac_sha256(&self.key, &self.seed)?;
            let exp = hmac_sha256(
                &self.psk,
                &[&r_peer[..], &self.r_self[..], &self.dev_id[..], &id_peer[..]].concat(),
            )?;
            if !crypto::ct_eq(&exp, &tok_peer) {
                return Err("HiChain watch token mismatch".into());
            }
            let self_tok = hmac_sha256(
                &self.psk,
                &[&self.r_self[..], &r_peer[..], &id_peer[..], &self.dev_id[..]].concat(),
            )?;
            self.salt = [&self.r_self[..], &r_peer[..]].concat();
            let self_hex = crypto::hex_encode(&self.dev_id);
            let p2 = format!(
                "\"peerAuthId\":\"{self_hex}\",\"token\":\"{}\"",
                crypto::hex_encode(&self_tok)
            );
            return Ok((0, self.build_tlv(2, &p2, self.op == 2).serialize()));
        }

        if proto::json_str(raw, "returnCodeMac").is_some() {
            let rmac = proto::json_str(raw, "returnCodeMac")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No returnCodeMac")?;
            let exp_rmac = hmac_sha256(&self.psk, &[0, 0, 0, 0])?;
            if !crypto::ct_eq(&exp_rmac, &rmac) {
                return Err("HiChain returnCodeMac mismatch".into());
            }
            self.iso_key = hkdf_sha256(&self.psk, &self.salt, b"hichain_iso_session_key", 32)?;
            if self.op == 1 {
                let mut n3 = [0u8; 12];
                crypto::random_bytes(&mut n3)?;
                crypto::random_bytes(&mut self.chal)?;
                let enc = aes_gcm_encrypt(&self.iso_key, &n3, &self.chal, b"hichain_iso_exchange")?;
                let p3 = format!(
                    "\"nonce\":\"{}\",\"encData\":\"{}\"",
                    crypto::hex_encode(&n3),
                    crypto::hex_encode(&enc)
                );
                return Ok((0, self.build_tlv(3, &p3, false).serialize()));
            }
            let mut n4 = [0u8; 12];
            crypto::random_bytes(&mut n4)?;
            let er = aes_gcm_encrypt(&self.iso_key, &n4, &[0, 0, 0, 0], b"hichain_iso_result")?;
            let p4 = format!(
                "\"nonce\":\"{}\",\"encResult\":\"{}\",\"operationCode\":{}",
                crypto::hex_encode(&n4),
                crypto::hex_encode(&er),
                self.op
            );
            return Ok((0, self.build_tlv(3, &p4, false).serialize()));
        }

        if proto::json_str(raw, "encAuthToken").is_some() {
            let et = proto::json_str(raw, "encAuthToken")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No encAuthToken")?;
            let tn = proto::json_str(raw, "nonce")
                .and_then(|s| crypto::hex_decode(&s))
                .ok_or("No tok nonce")?;
            self.auth_token = Some(aes_gcm_decrypt(&self.iso_key, &tn, &et, &self.chal)?);
            let mut n4 = [0u8; 12];
            crypto::random_bytes(&mut n4)?;
            let er = aes_gcm_encrypt(&self.iso_key, &n4, &[0, 0, 0, 0], b"hichain_iso_result")?;
            let p4 = format!(
                "\"nonce\":\"{}\",\"encResult\":\"{}\",\"operationCode\":{}",
                crypto::hex_encode(&n4),
                crypto::hex_encode(&er),
                self.op
            );
            return Ok((0, self.build_tlv(4, &p4, false).serialize()));
        }

        Err("Unexpected HiChain reply payload".into())
    }
}

/// Decrypts Watch D3 `01/2C` pairing PIN reply into the 32-byte `op=1` key.
pub fn derive_pin_op1_key(auth_version: u8, encrypt_method: u8, pin_tlv_body: &[u8]) -> Result<Vec<u8>, String> {
    let pt = Tlv::parse(pin_tlv_body).ok_or("PIN reply malformed")?;
    let ep = pt.get(1).ok_or("No PIN ciphertext")?;
    let iv = pt.get(2).ok_or("No PIN IV")?;
    let pk = proto::digest_secret(auth_version);
    let pin = if encrypt_method == 1 {
        aes_gcm_decrypt(pk, iv, ep, &[])?
    } else {
        aes_cbc_decrypt(pk, iv, ep)?
    };
    Ok(sha256(crypto::hex_encode(&pin).as_bytes()).to_vec())
}

pub fn build_weather_forecast(temp_c: i8, low_c: i8, high_c: i8, icon: u8, now: u32) -> Tlv {
    let base_hr = (now / 3600) * 3600;
    let mut hrs = Tlv::new();
    for h in 0..24usize {
        let delta = if (10..=16).contains(&h) { 2 } else { -1 };
        hrs = hrs.sub(
            0x82,
            &Tlv::new()
                .u32(0x03, base_hr + (h as u32) * 3600)
                .u8(0x04, icon)
                .u8(0x05, temp_c.saturating_add(delta) as u8)
                .u8(0x06, 0)
                .u8(0x07, 2),
        );
    }
    let mut days = Tlv::new();
    for d in 0..8usize {
        days = days.sub(
            0x91,
            &Tlv::new()
                .u32(0x12, now + (d as u32) * 86_400)
                .u8(0x13, icon)
                .u8(0x14, high_c as u8)
                .u8(0x15, low_c as u8)
                .u8(0x1E, 5),
        );
    }
    Tlv::new().sub(0x81, &hrs).sub(0x90, &days)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GalleryReadInfo {
    pub max_photos: u8,
    pub option: i32,
    pub names: Vec<String>,
}

pub fn parse_gallery_read(tlv: &Tlv) -> GalleryReadInfo {
    let max_photos = tlv.get_u64(0x04).unwrap_or(20).clamp(1, 30) as u8;
    let option = tlv.get_u64(0x0B).map_or(1, |v| v as i32);
    let mut names = Vec::new();
    if let Some(outer) = tlv.get(0x82).and_then(Tlv::parse) {
        for (t, v) in outer.items {
            if t == 0x83
                && let Some(item) = Tlv::parse(&v)
            {
                let n = item.get_str(0x05);
                if !n.is_empty() {
                    names.push(n);
                }
            }
        }
    }
    GalleryReadInfo {
        max_photos,
        option,
        names,
    }
}

/// D3 post-auth `01/02` service request + `01/03` command capability builder matching `src/watch/d3.rs`.
const D3_SERVICES: [u8; 47] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 34, 35, 36, 37, 38, 39, 42, 43, 45, 46, 48, 50, 51, 52, 53,
];

const D3_COMMANDS: &[(u8, &[u8])] = &[
    (1, &[4, 7, 8, 9, 10, 13, 14, 16, 17, 18, 19, 20, 27, 26, 29, 33, 34, 35, 36, 41, 42, 43, 50, 46, 49, 48, 53, 54, 55, 47]),
    (2, &[1, 4, 5, 6, 7, 8]),
    (3, &[1, 3, 4]),
    (4, &[1]),
    (7, &[1, 3, 5, 7, 8, 9, 10, 14, 16, 19, 22, 21, 23, 24, 27, 28, 29, 30, 33, 34, 35, 36, 37, 40, 41, 6, 31]),
    (8, &[1, 2, 3]),
    (9, &[1, 11, 12, 13, 14, 15]),
    (10, &[1, 9, 10]),
    (11, &[1, 3]),
    (12, &[1]),
    (15, &[1, 3, 5, 6, 7, 8, 10, 11, 12]),
    (22, &[1, 3, 7]),
    (23, &[1, 4, 6, 7, 11, 12, 16, 18, 21, 23]),
    (24, &[1, 2, 4, 5, 6, 9]),
    (25, &[1, 4]),
    (26, &[1, 3, 7, 5, 6]),
    (27, &[1, 15, 25, 26]),
    (29, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
    (32, &[1, 2, 3, 4, 9, 10]),
    (34, &[1]),
    (35, &[2, 11]),
    (36, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    (37, &[2, 4, 14]),
    (38, &[2, 3]),
    (39, &[1, 14]),
    (42, &[1, 6]),
    (43, &[18]),
    (45, &[1]),
    (46, &[1, 2, 3]),
    (48, &[1]),
    (50, &[1]),
    (51, &[1, 2]),
    (52, &[1]),
    (53, &[3, 4]),
];

pub fn build_d3_version_request() -> Vec<u8> {
    const TAGS: [u8; 16] = [1, 2, 7, 9, 0x0A, 0x11, 0x12, 0x16, 0x1A, 0x1D, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23];
    TAGS.iter().fold(Tlv::new(), |t, &tag| t.empty(tag)).serialize()
}

pub fn build_d3_service_request() -> Vec<u8> {
    Tlv::new().add(1, D3_SERVICES[1..].to_vec()).serialize()
}

pub fn build_d3_command_request_from_reply(service_reply_body: &[u8]) -> Vec<u8> {
    let mut supported = vec![1u8];
    if let Some(tlv) = Tlv::parse(service_reply_body)
        && let Some((_, bits)) = tlv.items.iter().find(|(k, _)| *k != 0x7F && *k != 0x7C)
    {
        for (i, &b) in bits.iter().enumerate() {
            if b == 1
                && let Some(&svc) = D3_SERVICES.get(i + 1)
            {
                supported.push(svc);
            }
        }
    }
    let mut inner = Tlv::new();
    for s in supported {
        if let Some((_, cmds)) = D3_COMMANDS.iter().find(|(sv, _)| *sv == s) {
            inner = inner.u8(2, s).add(3, cmds.to_vec());
        }
    }
    Tlv::new().sub(0x81, &inner).serialize()
}

pub fn build_d3_setting_request() -> Vec<u8> {
    (1u8..=6).fold(Tlv::new(), |t, tag| t.empty(tag)).serialize()
}
