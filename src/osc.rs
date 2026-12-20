//! Combined `VRChat` OSC UDP sender, `OSCQuery` HTTP avatar discovery,
//! calibration math, Chatbox formatter, and live channel telemetry.

use crate::config::{MetricSource, OscFlags, OscParamType, OscSettings, RouteMode};
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket,SocketAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelView {
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Telemetry {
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
    pub totals_valid: bool,
    pub steps: u32,
    pub calories: u32,
    pub beat_pulse: bool,
    pub beat_toggle: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ChatboxExtra<'a> {
    pub now_playing: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OscVal {
    Float(f32),
    Int(i32),
    Bool(bool),
}

impl Telemetry {
    fn has(self, source: MetricSource) -> bool {
        match source {
            MetricSource::BatteryNorm | MetricSource::BatteryPct => self.battery.is_some(),
            MetricSource::Steps | MetricSource::Calories => self.totals_valid,
            MetricSource::HrvMs => self.hrv_ms.is_some_and(f32::is_finite),
            MetricSource::OffWrist => self.connected || self.off_wrist,
            MetricSource::HeartSpike | MetricSource::HeartSpikeBool => {
                self.connected && self.bpm > 0 && self.baseline_bpm > 0
            }
            _ => self.connected && self.bpm > 0,
        }
    }
}

impl OscVal {
    fn neutral(self) -> Self {
        match self {
            Self::Float(_) => Self::Float(0.0),
            Self::Int(_) => Self::Int(0),
            Self::Bool(_) => Self::Bool(false),
        }
    }
}

fn push_osc_str(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(s.as_bytes());
    buf.push(0);
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

pub(crate) fn encode_osc(addr: &str, val: OscVal) -> Vec<u8> {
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

pub struct OscDiscovery {
    pub vrchat_running: bool,
    pub osc_port: u16,
    pub avatar_id: String,
    pub avatar_params: HashSet<String>,
    last_poll: Instant,
    journal_query: Option<bool>,
}

impl Default for OscDiscovery {
    fn default() -> Self {
        Self {
            vrchat_running: false,
            osc_port: 9000,
            avatar_id: String::new(),
            avatar_params: HashSet::new(),
            journal_query: None,
            last_poll: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
        }
    }
}

#[test]
fn spaced_oscquery_keys_do_not_defeat_auto_filter() {
    let json = r#"{"FULL_PATH": "/avatar/parameters/Test", "sub":{"FULL_PATH" : "/avatar/parameters/Other"}}"#;
    assert_eq!(parse_param_paths(json).len(), 2);
}

impl OscDiscovery {
    pub fn poll(&mut self, fallback_port: u16, use_query: bool) {
        self.osc_port = fallback_port;
        if !use_query {
            self.journal_query = None;
            self.vrchat_running = false;
            self.avatar_params.clear();
            self.avatar_id.clear();
            return;
        }
        if self.last_poll.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_poll = Instant::now();
        // Probe standard VRChat OSCQuery HTTP ports (9001 and nearby ephemeral ports)
        for port in [9001u16, 9002, 9003] {
            if let Some(body) = http_get_local(port, "/avatar/parameters") {
                if let Some(outcome) = observe(&mut self.journal_query, true, Outcome::Ok, Outcome::Unavailable) {
                    diagnose(Subsystem::Osc, Operation::Query, outcome);
                }
                self.vrchat_running = true;
                self.avatar_params = parse_param_paths(&body);
                if let Some(aid) = http_get_local(port, "/avatar/change").and_then(|s| extract_str(&s, "VALUE")) {
                    self.avatar_id = aid;
                }
                return;
            }
        }
        if let Some(outcome) = observe(&mut self.journal_query, false, Outcome::Ok, Outcome::Unavailable) {
            diagnose(Subsystem::Osc, Operation::Query, outcome);
        }
        self.vrchat_running = false;
        self.avatar_params.clear();
    }
}

fn http_get_local(port: u16, path: &str) -> Option<String> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(80)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(120)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(80)));
    let req = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let txt = String::from_utf8_lossy(&raw);
    txt.split_once("\r\n\r\n").map(|(_, b)| b.to_owned())
}

fn parse_param_paths(json: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    for suffix in json.split("\"FULL_PATH\"").skip(1) {
        if let Some(path) = suffix.trim_start().strip_prefix(':')
            .and_then(|v| v.trim_start().strip_prefix('"'))
            .and_then(|v| v.split_once('"').map(|(path, _)| path))
            && path.starts_with("/avatar/parameters/")
        {
            set.insert(path.to_owned());
        }
    }
    set
}

fn extract_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = json.get(pos + needle.len()..)?;
    let q1 = rest.find('"')? + 1;
    let tail = rest.get(q1..)?;
    let q2 = tail.find('"')?;
    tail.get(..q2).map(str::to_owned)
}

type LegacySpec = (MetricSource, String, OscVal, bool);
pub(crate) const PARAM_PREFIX: &str = "/avatar/parameters/";

/// Exact output names only: no wildcard addresses, other VRChat commands or
/// characters that could create another setting when saved as route=...|... .
pub(crate) fn custom_address(raw: &str, ty: OscParamType) -> Result<String, &'static str> {
    if raw.chars().any(char::is_control) || raw.contains('|') {
        return Err("Use a single parameter name without pipes or control characters.");
    }
    let raw = raw.trim();
    let name = if raw.starts_with('/') {
        raw.strip_prefix(PARAM_PREFIX).ok_or("Enter a name or /avatar/parameters/Name.")?
    } else {
        raw
    };
    if name.split('/').any(|part| matches!(part, "" | "." | ".."))
        || name.chars().any(|c| c.is_whitespace() || "#*,?[]{}\\".contains(c))
    {
        return Err("Use an exact parameter name without spaces, empty segments or OSC patterns.");
    }
    // IPv4: 65,535 minus 20 bytes IP and 8 UDP. Include NUL, OSC alignment,
    // a four-byte typetag, and the argument (booleans are encoded in the tag).
    let extra = if ty == OscParamType::Bool { 4 } else { 8 };
    if (PARAM_PREFIX.len() + name.len() + 1).next_multiple_of(4) + extra > 65_507 {
        return Err("This parameter is too long for one OSC UDP packet.");
    }
    Ok(format!("{PARAM_PREFIX}{name}"))
}

pub(crate) fn pack_writes(flags: OscFlags, address: &str) -> bool {
    if address == "/chatbox/input" {
        return flags.has(OscFlags::CHATBOX);
    }
    let cfg = OscSettings { flags, ..OscSettings::default() };
    legacy_specs(&cfg, Telemetry::default()).0.iter().any(|(_, a, _, _)| a == address)
}

pub(crate) fn legacy_writes(cfg: &OscSettings, address: &str) -> bool {
    pack_writes(cfg.flags, address) || cfg.custom_routes.iter().any(|r| {
        r.enabled && custom_address(&r.address, r.param_type).is_ok_and(|a| a == address)
    })
}

fn legacy_specs(cfg: &OscSettings, t: Telemetry) -> (Vec<LegacySpec>, i32) {
    let bpm_f = if t.smoothed_bpm > 1.0 { t.smoothed_bpm } else { f32::from(t.bpm) };
    let cal_bpm = (bpm_f * cfg.cal_scale + cfg.cal_offset).clamp(0.0, 255.0);
    let cal_i = cal_bpm.round() as i32;
    let norm = (cal_bpm / f32::from(cfg.norm_max.max(1))).clamp(0.0, 1.0);
    let span = f32::from(cfg.bpm_max.saturating_sub(cfg.bpm_min).max(1));
    let range = ((cal_bpm - f32::from(cfg.bpm_min)) / span).clamp(0.0, 1.0);
    let signed = range * 2.0 - 1.0;
    let bat_f = t.battery.map_or(0.0, |b| f32::from(b) / 100.0);

    let mut specs: Vec<LegacySpec> = Vec::with_capacity(28);
    let f = cfg.flags;
    if f.has(OscFlags::VRCOSC) {
        specs.push((MetricSource::BpmNormalised, "/avatar/parameters/VRCOSC/Heartrate/Normalised".into(), OscVal::Float(norm), true));
        specs.push((MetricSource::Connected, "/avatar/parameters/VRCOSC/Heartrate/Connected".into(), OscVal::Bool(t.connected), true));
        specs.push((MetricSource::BpmRaw, "/avatar/parameters/VRCOSC/Heartrate/Value".into(), OscVal::Int(cal_i), true));
        specs.push((MetricSource::AvgRaw, "/avatar/parameters/VRCOSC/Heartrate/Average".into(), OscVal::Int(i32::from(t.avg_bpm)), true));
        specs.push((MetricSource::BeatPulse, "/avatar/parameters/VRCOSC/Heartrate/Beat".into(), OscVal::Bool(t.beat_pulse), true));
        specs.push((MetricSource::Connected, "/avatar/parameters/VRCOSC/Heartrate/Enabled".into(), OscVal::Bool(t.connected), true));
    }
    if f.has(OscFlags::NYADES) {
        specs.push((MetricSource::BpmNormalised, "/avatar/parameters/NyadesCounter/HeartRateValue".into(), OscVal::Float(norm), true));
        specs.push((MetricSource::HeartSpike, "/avatar/parameters/Nyades/HeartSpike".into(), OscVal::Float(t.heart_spike.clamp(0.0, 1.0)), true));
        specs.push((MetricSource::HeartSpikeBool, "/avatar/parameters/Nyades/HeartSpikeActive".into(), OscVal::Bool(t.heart_spike_active), true));
        specs.push((MetricSource::OffWrist, "/avatar/parameters/Nyades/OffWrist".into(), OscVal::Bool(t.off_wrist), true));
    }
    if f.has(OscFlags::CLASSIC) {
        specs.push((MetricSource::BpmRaw, "/avatar/parameters/HR".into(), OscVal::Int(cal_i), true));
        specs.push((MetricSource::BpmRange, "/avatar/parameters/HRPercent".into(), OscVal::Float(range), true));
        specs.push((MetricSource::BpmSigned, "/avatar/parameters/floatHR".into(), OscVal::Float(signed), true));
        specs.push((MetricSource::Connected, "/avatar/parameters/isHRConnected".into(), OscVal::Bool(t.connected), true));
        specs.push((MetricSource::BeatToggle, "/avatar/parameters/HeartBeatToggle".into(), OscVal::Bool(t.beat_toggle), true));
        specs.push((MetricSource::BatteryNorm, "/avatar/parameters/HRBattery".into(), OscVal::Float(bat_f), true));
    }
    if f.has(OscFlags::DIGITS) {
        specs.push((MetricSource::BpmRaw, "/avatar/parameters/onesHR".into(), OscVal::Int(cal_i % 10), true));
        specs.push((MetricSource::BpmRaw, "/avatar/parameters/tensHR".into(), OscVal::Int((cal_i / 10) % 10), true));
        specs.push((MetricSource::BpmRaw, "/avatar/parameters/hundredsHR".into(), OscVal::Int((cal_i / 100) % 10), true));
    }
    if !cfg.custom_routes.is_empty() {
        // Built-ins, then the first enabled route own a path. A stale/edited
        // file must never alternate two values or types on the same address.
        let mut owners: HashSet<_> = specs.iter().map(|(_, a, _, _)| a.clone()).collect();
        for r in &cfg.custom_routes {
            let Ok(addr) = custom_address(&r.address, r.param_type) else { continue };
            let enabled = r.enabled && owners.insert(addr.clone());
            let val = eval_metric(r.source, r.param_type, t, norm, range, signed, cal_bpm, bat_f);
            specs.push((r.source, addr, val, enabled));
        }
    }
    (specs, cal_i)
}

pub struct OscEngine {
    sock: UdpSocket,
    resolved:Option<(String,u16,Instant,Option<SocketAddr>)>,
    pub output_error:bool,
    journal_send: Option<bool>,
    journal_resolve: Option<bool>,
    journal_valid_port: Option<bool>,
    last_sent: HashMap<String, OscVal>,
    last_chat: Instant,
    last_afk_chat: Option<String>,
    pending_pulses: Vec<(String, OscVal, Instant)>,
    sent_count: u32,
    rate_start: Instant,
    pub pkt_per_sec: f32,
    pub chatbox_preview: String,
    pub channels: Vec<ChannelView>,
}

impl OscEngine {
    pub fn new() -> Result<Self, String> {
        let bound = UdpSocket::bind("0.0.0.0:0")
            .map_err(|e| e.to_string())
            .and_then(Self::with_socket);
        diagnose(Subsystem::Osc, Operation::Bind,
            if bound.is_ok() { Outcome::Ok } else { Outcome::Unavailable });
        bound
    }

    fn with_socket(sock: UdpSocket) -> Result<Self, String> {
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self {
            sock,
            resolved:None,
            output_error:false,
            journal_send: None,
            journal_resolve: None,
            journal_valid_port: None,
            last_sent: HashMap::new(),
            last_chat: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
            last_afk_chat: None,
            pending_pulses: Vec::new(),
            sent_count: 0,
            rate_start: Instant::now(),
            pkt_per_sec: 0.0,
            chatbox_preview: String::new(),
            channels: Vec::new(),
        })
    }

    pub fn prepare(&mut self,cfg:&OscSettings){
        if let Some((host,port,time,dest))=&self.resolved && *host==cfg.host && *port==cfg.port
            && time.elapsed()<Duration::from_secs(if dest.is_some(){60}else{5}){return;}
        let endpoint=(cfg.host.as_str(),cfg.port).to_socket_addrs().ok().and_then(|mut addrs|addrs.find(SocketAddr::is_ipv4));
        if let Some(outcome) = observe(&mut self.journal_resolve, endpoint.is_some(), Outcome::Ok, Outcome::Unavailable) {
            diagnose(Subsystem::Osc, Operation::Resolve, outcome);
        }
        if self.resolved.as_ref().and_then(|v|v.3)!=endpoint{self.reset_cache();}
        self.resolved=Some((cfg.host.clone(),cfg.port,Instant::now(),endpoint));
    }

    pub fn reset_cache(&mut self) {
        self.last_sent.clear();
        self.last_afk_chat = None;
    }

    /// Queues a temporary OSC trigger pulse (for example a wrist-gesture avatar toggle or `/input/Voice`).
    pub(crate) fn queue_pulse(&mut self, addr: String, on: OscVal, off: OscVal, hold: Duration) {
        self.pending_pulses.push((addr.clone(), on, Instant::now()));
        self.pending_pulses.push((addr, off, Instant::now() + hold));
    }

    pub fn tick_settings(&mut self, settings: &crate::config::Settings, disc: &OscDiscovery, t: Telemetry) {
        self.tick_settings_with_extra(settings, disc, t, ChatboxExtra::default());
    }

    pub fn tick_settings_with_extra(
        &mut self,
        settings: &crate::config::Settings,
        disc: &OscDiscovery,
        t: Telemetry,
        extra: ChatboxExtra<'_>,
    ) {
        let cfg = &settings.osc;
        let valid_port = cfg.port != 0 && cfg.port != settings.contact.port;
        // Don't emit a success at idle startup: only a conflict or recovery.
        if let Some(outcome) = observe(&mut self.journal_valid_port, valid_port, Outcome::Ok, Outcome::Rejected)
            && !matches!(outcome, Outcome::Ok)
        {
            diagnose(Subsystem::Osc, Operation::Configure, outcome);
        }
        if !valid_port {
            self.channels.clear();
            self.reset_cache();
            self.pkt_per_sec = 0.;
            self.output_error = true;
            return;
        }
        let dest=self.resolved.as_ref().filter(|(h,p,_,_)|*h==cfg.host && *p==cfg.port).and_then(|v|v.3)
            .or_else(||cfg.host.parse::<std::net::Ipv4Addr>().ok().map(|ip|SocketAddr::from((ip,cfg.port))));
        self.output_error=dest.is_none();
        let Some(dest)=dest else {self.channels.clear();self.reset_cache();self.pkt_per_sec=0.;return;};
        let (specs, cal_i)=legacy_specs(cfg,t);
        let f=cfg.flags;
        let auto_filter = cfg.mode == RouteMode::Auto && !disc.avatar_params.is_empty();
        self.channels.clear();
        let mut active_paths = HashSet::with_capacity(specs.len());
        let mut transmitted = false;
        for (source, addr, val, enabled) in specs {
            let matched = !auto_filter || disc.avatar_params.contains(&addr);
            let routed = enabled && matched && !settings.contact.zones.iter().any(|z| z.address == addr);
            let active = routed && t.has(source);
            self.channels.push(ChannelView { active });
            if !routed {
                continue;
            }

            // Cold startup/unknown readings never produce synthetic zeroes.
            // If a *previously sent* source drops out, clear its last nonzero
            // value once in the old wire type. No retries after success, and
            // no reset at all for disabled, unselected or reassigned outputs.
            let previous = self.last_sent.get(&addr).copied();
            let next = if active {
                val
            } else if let Some(old) = previous {
                old.neutral()
            } else {
                continue;
            };

            let mut retain = active;
            if previous != Some(next) {
                let pkt = encode_osc(&addr, next);
                if self.sock.send_to(&pkt, dest).is_ok() {
                    transmitted = true;
                    self.sent_count += 1;
                    if active {
                        self.last_sent.insert(addr.clone(), next);
                    }
                } else {
                    self.output_error = true;
                    retain = true;
                }
            }
            if retain {
                active_paths.insert(addr);
            }
        }
        // A disabled, removed or Auto-filtered route must resend on return.
        self.last_sent.retain(|address, _| active_paths.contains(address));

        // Drain any due one-shot gesture / VRChat input pulses
        let now_pulse = Instant::now();
        let mut idx = 0usize;
        while idx < self.pending_pulses.len() {
            if self.pending_pulses[idx].2 <= now_pulse {
                let (addr, val, _) = self.pending_pulses.remove(idx);
                let pkt = encode_osc(&addr, val);
                if self.sock.send_to(&pkt, dest).is_ok() {
                    transmitted = true;
                    self.sent_count += 1;
                } else {
                    self.output_error = true;
                }
            } else {
                idx += 1;
            }
        }

        let msg = format_chatbox(cfg, t, cal_i, extra.now_playing);
        self.chatbox_preview.clone_from(&msg);
        if f.has(OscFlags::CHATBOX) {
            if t.off_wrist && f.has(OscFlags::CHATBOX_SMART) {
                if self.last_afk_chat.as_deref() != Some(msg.as_str())
                    && self.last_chat.elapsed() >= Duration::from_millis(u64::from(cfg.chatbox_interval_ms))
                {
                    self.last_chat = Instant::now();
                    if self.sock.send_to(&encode_chatbox(&msg), dest).is_ok() {
                        transmitted = true;
                        self.sent_count += 1;
                        self.last_afk_chat = Some(msg);
                    } else {
                        self.output_error = true;
                    }
                }
            } else if t.has(MetricSource::BpmRaw)
                && self.last_chat.elapsed() >= Duration::from_millis(u64::from(cfg.chatbox_interval_ms))
            {
                self.last_afk_chat = None;
                self.last_chat = Instant::now();
                if self.sock.send_to(&encode_chatbox(&msg), dest).is_ok() {
                    transmitted = true;
                    self.sent_count += 1;
                } else {
                    self.output_error = true;
                }
            }
        }

        // The socket accepted at least one datagram. This is not a remote ACK.
        if (self.output_error || transmitted)
            && let Some(outcome) = observe(&mut self.journal_send, !self.output_error, Outcome::Sent, Outcome::Failed)
        {
            diagnose(Subsystem::Osc, Operation::Send, outcome);
        }

        let el = self.rate_start.elapsed().as_secs_f32();
        if el >= 1.0 {
            self.pkt_per_sec = self.sent_count as f32 / el;
            self.sent_count = 0;
            self.rate_start = Instant::now();
        }
    }
}

fn observe(state: &mut Option<bool>, succeeded: bool, success: Outcome, failure: Outcome) -> Option<Outcome> {
    let previous = state.replace(succeeded);
    if previous == Some(succeeded) {
        None
    } else if succeeded {
        Some(if previous == Some(false) { Outcome::Recovered } else { success })
    } else {
        Some(failure)
    }
}

#[test]
fn diagnostic_send_changes_state_without_relogging_each_datagram() {
    let mut state = None;
    let mut next = |sent| observe(&mut state, sent, Outcome::Sent, Outcome::Failed);
    assert_eq!(next(true), Some(Outcome::Sent));
    assert_eq!(next(true), None);
    assert_eq!(next(false), Some(Outcome::Failed));
    assert_eq!(next(false), None);
    assert_eq!(next(true), Some(Outcome::Recovered));
    assert_eq!(next(true), None);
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

pub fn format_chatbox(cfg: &OscSettings, t: Telemetry, cal_i: i32, now_playing: &str) -> String {
    let track_clean = now_playing.trim();
    let track_line = if track_clean.is_empty() || track_clean.eq_ignore_ascii_case("idle") {
        String::new()
    } else {
        format!("♪ {track_clean}")
    };
    if t.off_wrist && cfg.flags.has(OscFlags::CHATBOX_SMART) {
        let mut afk = String::from("♡ Watch off wrist · AFK");
        if cfg.flags.has(OscFlags::CHATBOX_MUSIC) && !track_line.is_empty() {
            afk.push('\n');
            afk.push_str(&track_line);
        }
        return clamp_chatbox(&afk);
    }
    let delta_i = if t.baseline_bpm > 0 && t.bpm > 0 {
        i32::from(t.bpm) - i32::from(t.baseline_bpm)
    } else {
        0
    };
    let delta_str = if delta_i > 0 {
        format!("+{delta_i}")
    } else {
        delta_i.to_string()
    };
    let zone = hr_zone_label(t.bpm, t.baseline_bpm, t.heart_spike_active);
    let mut msg = cfg
        .chatbox_tpl
        .replace("{beat}", if t.beat_pulse { "♥" } else { "♡" })
        .replace("{bpm}", &cal_i.to_string())
        .replace("{avg}", &t.avg_bpm.to_string())
        .replace("{bat}", &t.battery.map_or_else(|| "--".into(), |b| b.to_string()))
        .replace("{hrv}", &t.hrv_ms.map_or_else(|| "--".into(), |h| format!("{h:.0}")))
        .replace("{steps}", &if t.totals_valid { t.steps.to_string() } else { "--".into() })
        .replace("{spo2}", &t.spo2.map_or_else(|| "--".into(), |v| format!("{v}%")))
        .replace("{zone}", zone)
        .replace("{delta}", &delta_str)
        .replace("{track}", &track_line)
        .replace("{status}", if t.off_wrist { "AFK" } else { "" });

    if cfg.flags.has(OscFlags::CHATBOX_SMART) && !cfg.chatbox_tpl.contains("{zone}") && t.bpm > 0 {
        msg.push_str(" · ");
        msg.push_str(zone);
    }
    if cfg.flags.has(OscFlags::CHATBOX_MUSIC)
        && !cfg.chatbox_tpl.contains("{track}")
        && !track_line.is_empty()
    {
        msg.push('\n');
        msg.push_str(&track_line);
    }
    clamp_chatbox(&msg)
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

#[allow(clippy::too_many_arguments)]
fn eval_metric(
    src: MetricSource,
    ty: OscParamType,
    t: Telemetry,
    norm: f32,
    range: f32,
    signed: f32,
    cal_bpm: f32,
    bat_f: f32,
) -> OscVal {
    let raw = match src {
        MetricSource::BpmRaw => cal_bpm,
        MetricSource::BpmNormalised => norm,
        MetricSource::BpmRange => range,
        MetricSource::BpmSigned => signed,
        MetricSource::AvgRaw => f32::from(t.avg_bpm),
        MetricSource::BeatPulse => f32::from(u8::from(t.beat_pulse)),
        MetricSource::BeatToggle => f32::from(u8::from(t.beat_toggle)),
        MetricSource::Connected => f32::from(u8::from(t.connected)),
        MetricSource::BatteryNorm => bat_f,
        MetricSource::BatteryPct => t.battery.map_or(0.0, f32::from),
        MetricSource::HrvMs => t.hrv_ms.unwrap_or(0.0),
        MetricSource::Steps => t.steps as f32,
        MetricSource::Calories => t.calories as f32,
        MetricSource::HeartSpike => t.heart_spike.clamp(0.0, 1.0),
        MetricSource::HeartSpikeBool => f32::from(u8::from(t.heart_spike_active)),
        MetricSource::OffWrist => f32::from(u8::from(t.off_wrist)),
    };
    match ty {
        OscParamType::Float => OscVal::Float(raw),
        OscParamType::Int => OscVal::Int(raw.round() as i32),
        OscParamType::Bool => OscVal::Bool(raw > 0.5),
    }
}

#[cfg(test)]
mod custom_output_tests {
    use super::*;
    use crate::config::{CustomRoute, Settings};

    fn route(address: &str, source: MetricSource, param_type: OscParamType) -> CustomRoute {
        CustomRoute { address:address.into(),source,param_type,enabled:true }
    }
    #[test]
    fn exact_names_are_unique_without_breaking_other_writers() {
        let cfg=OscSettings {
            flags:OscFlags(OscFlags::CLASSIC),
            custom_routes:vec![
                route("HR",MetricSource::Connected,OscParamType::Bool),
                route("One/Heart",MetricSource::BpmRaw,OscParamType::Int),
                route("/avatar/parameters/One/Heart",MetricSource::Connected,OscParamType::Bool),
                route("Two/Heart",MetricSource::BpmRaw,OscParamType::Int),
                route("/input/Jump",MetricSource::Connected,OscParamType::Bool),
                route("/chatbox/input",MetricSource::Steps,OscParamType::Int),
            ],..OscSettings::default()
        };
        let (specs,_)=legacy_specs(&cfg,Telemetry{bpm:81,..Telemetry::default()});
        let custom:Vec<_>=specs.iter().filter(|(_,addr,_,on)|*on && !pack_writes(cfg.flags,addr))
            .map(|(_,name,val,_)|(name.as_str(),*val)).collect();
        assert_eq!(custom,vec![("/avatar/parameters/One/Heart", OscVal::Int(81)),("/avatar/parameters/Two/Heart",OscVal::Int(81))]);
        assert!(legacy_writes(&cfg,"/avatar/parameters/HR"));
        assert!(!legacy_writes(&cfg,"/input/Jump"));
    }

    #[test]
    fn exact_parameter_or_name_fits_one_packet() -> Result<(), &'static str> {
        let ty = OscParamType::Float;
        for bad in ["", "/", "/avatar/parameters/", "/avatar/change", "/chatbox/input",
            "A|b", "A\t", "A\0", "\nA", "A A", "a//b", "a/../b", "A*", "B?", "{C}", "A[1]", "/input/Jump"] {
            assert!(custom_address(bad, ty).is_err(), "{bad:?}");
        }
        let name = "Rig/My_Param-1.$";
        assert_eq!(custom_address(name, ty)?, custom_address(&format!("{PARAM_PREFIX}{name}"), ty)?);
        for (kind, max, val) in [
            (ty, 65495, OscVal::Float(1.0)),
            (OscParamType::Int, 65495, OscVal::Int(1)),
            (OscParamType::Bool, 65499, OscVal::Bool(false)),
        ] {
            let at_limit = "x".repeat(max - PARAM_PREFIX.len());
            assert_eq!(encode_osc(&custom_address(&at_limit, kind)?, val).len(), 65504);
            assert!(custom_address(&format!("{at_limit}x"), kind).is_err());
        }
        Ok(())
    }

    #[test]
    fn loopback_only_changed_values_and_resume_after_disabling() -> Result<(), String> {
        let bind = || UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string());
        let rx = bind()?;
        rx.set_nonblocking(true).map_err(|e| e.to_string())?;
        let mut tx = OscEngine::with_socket(bind()?)?;
        let mut cfg = Settings::default();
        cfg.osc.host = "127.0.0.1".into();
        cfg.osc.port = rx.local_addr().map_err(|e| e.to_string())?.port();
        cfg.osc.flags = OscFlags(0);
        cfg.osc.mode = RouteMode::Auto;
        let mut disc = OscDiscovery::default();
        let data = Telemetry { bpm:84, connected:true, ..Telemetry::default() };
        let row = route("My/Heart", MetricSource::BpmRaw, OscParamType::Int);
        let path = row.normalized_address();
        let packet = encode_osc(&path, OscVal::Int(84));
        let blocked = cfg.contact.zones.first().ok_or("missing zone")?.address.clone();
        let mut check = |cfg:&Settings, disc:&OscDiscovery, expected:bool| -> Result<(),String> {
            tx.tick_settings(cfg,disc,data);
            let mut buf = [0; 128];
            if expected {
                let (n,from) = rx.recv_from(&mut buf).map_err(|e|e.to_string())?;
                assert!(from.ip().is_loopback());
                assert_eq!(buf.get(..n),Some(packet.as_slice()));
            }
            assert!(rx.recv_from(&mut buf).is_err_and(|e|e.kind()==std::io::ErrorKind::WouldBlock));
            Ok(())
        };
        let mut disabled = row.clone();
        disabled.enabled = false;
        cfg.osc.custom_routes = vec![disabled.clone(),route(&blocked,MetricSource::Connected,OscParamType::Bool)];
        check(&cfg,&disc,false)?;
        cfg.osc.custom_routes = vec![row.clone(),route(&path,MetricSource::Connected,OscParamType::Bool)];
        check(&cfg,&disc,true)?;
        check(&cfg,&disc,false)?;
        cfg.osc.custom_routes = vec![disabled];
        check(&cfg,&disc,false)?;
        cfg.osc.custom_routes = vec![row];
        check(&cfg,&disc,true)?;
        disc.avatar_params.insert("/avatar/parameters/Other".into());
        check(&cfg,&disc,false)?;
        disc.avatar_params.insert(path);
        check(&cfg,&disc,true)?;
        cfg.contact.port = cfg.osc.port;
        check(&cfg,&disc,false)?;
        Ok(())
    }

#[test]
fn no_default_packets_before_first_signal() -> Result<(), String> {
    let bind = || UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string());
    let rx = bind()?;
    rx.set_nonblocking(true).map_err(|e| e.to_string())?;
    let mut tx = OscEngine::with_socket(bind()?)?;
    let mut cfg = Settings::default();
    cfg.osc.host = "127.0.0.1".into();
    cfg.osc.port = rx.local_addr().map_err(|e| e.to_string())?.port();
    cfg.osc.flags = OscFlags(OscFlags::VRCOSC|OscFlags::NYADES|OscFlags::CLASSIC|OscFlags::DIGITS|OscFlags::CHATBOX);
    tx.tick_settings(&cfg,&OscDiscovery::default(),Telemetry::default());
    assert!(tx.channels.iter().all(|c| !c.active));
    assert!(rx.recv_from(&mut [0; 128]).is_err_and(|e| e.kind()==std::io::ErrorKind::WouldBlock));
    Ok(())
}

    #[test]
    fn loopback_no_hr_does_not_hide_battery_or_totals_and_loss_resets_once() -> Result<(), String> {
        let bind = || UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string());
        let rx=bind()?;
        rx.set_nonblocking(true).map_err(|e| e.to_string())?;
        let mut tx=OscEngine::with_socket(bind()?)?;
        let mut cfg=Settings::default();
        cfg.osc.host="127.0.0.1".into();
        cfg.osc.port=rx.local_addr().map_err(|e|e.to_string())?.port();
        cfg.osc.flags=OscFlags(OscFlags::CLASSIC);
        cfg.osc.custom_routes=vec![route("Energy",MetricSource::Calories,OscParamType::Int)];
        let disc=OscDiscovery::default();
        let mut receive=|data:Telemetry|->Result<HashSet<Vec<u8>>,String>{
            tx.tick_settings(&cfg,&disc,data);
            let mut packets=HashSet::new();
            let mut buf=[0;200];
            loop {
                match rx.recv_from(&mut buf){
                    Ok((n,peer))=>{
                        assert!(peer.ip().is_loopback());
                        assert!(packets.insert(buf.get(..n).ok_or("short packet")?.to_vec()));
                    }
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>break,
                    Err(e)=>return Err(e.to_string()),
                }
            }
            Ok(packets)
        };
        let packet=|name:&str,val|encode_osc(&format!("{PARAM_PREFIX}{name}"),val);
        let mut data=Telemetry{bpm:85,beat_toggle:true,calories:16,..Telemetry::default()};
        assert!(receive(data)?.is_empty());
        data.battery=Some(76);
        data.totals_valid=true;
        assert_eq!(receive(data)?,HashSet::from([
            packet("HRBattery",OscVal::Float(0.76)),packet("Energy",OscVal::Int(16))
        ]));
        data.connected=true;
        let first=receive(data)?;
        assert_eq!(first.len(),5);
        assert!(first.contains(&packet("HR",OscVal::Int(85))));
        data.connected=false;
        assert_eq!(receive(data)?,HashSet::from([
            packet("HR",OscVal::Int(0)),packet("HRPercent",OscVal::Float(0.0)),
            packet("floatHR",OscVal::Float(0.0)),packet("isHRConnected",OscVal::Bool(false)),
            packet("HeartBeatToggle",OscVal::Bool(false))
        ]));
        assert!(receive(data)?.is_empty());
        data.connected=true;
        assert_eq!(receive(data)?,first);
        Ok(())
    }

    #[test]
    fn chatbox_2_formats_steps_spo2_zone_track_and_afk_cleanly() {
        let mut cfg = OscSettings::default();
        cfg.flags.0 |= OscFlags::CHATBOX_MUSIC | OscFlags::CHATBOX_SMART;
        cfg.chatbox_tpl = "{beat} {bpm} ({delta}) · {steps}st · {spo2}".into();
        let t = Telemetry {
            connected: true,
            bpm: 94,
            baseline_bpm: 72,
            heart_spike: 0.9,
            heart_spike_active: true,
            totals_valid: true,
            steps: 4321,
            spo2: Some(98),
            beat_pulse: true,
            ..Telemetry::default()
        };
        let rendered = format_chatbox(&cfg, t, 94, "Mili - Gone Angels");
        assert!(rendered.contains("♥ 94 (+22) · 4321st · 98% · Spike"));
        assert!(rendered.contains("\n♪ Mili - Gone Angels"));

        let afk = Telemetry { off_wrist: true, ..t };
        let afk_msg = format_chatbox(&cfg, afk, 0, "Mili - Gone Angels");
        assert!(afk_msg.starts_with("♡ Watch off wrist · AFK"));
        assert!(afk_msg.contains("♪ Mili - Gone Angels"));
    }
}
