//! Combined `VRChat` OSC UDP sender, `OSCQuery` HTTP avatar discovery,
//! calibration math, Chatbox formatter, and live channel telemetry.

use crate::config::{MetricSource, OscFlags, OscParamType, OscSettings, RouteMode};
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
    pub battery: Option<u8>,
    pub hrv_ms: Option<f32>,
    pub steps: u32,
    pub calories: u32,
    pub beat_pulse: bool,
    pub beat_toggle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OscVal {
    Float(f32),
    Int(i32),
    Bool(bool),
}

impl OscVal {}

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
}

impl Default for OscDiscovery {
    fn default() -> Self {
        Self {
            vrchat_running: false,
            osc_port: 9000,
            avatar_id: String::new(),
            avatar_params: HashSet::new(),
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
                self.vrchat_running = true;
                self.avatar_params = parse_param_paths(&body);
                if let Some(aid) = http_get_local(port, "/avatar/change").and_then(|s| extract_str(&s, "VALUE")) {
                    self.avatar_id = aid;
                }
                return;
            }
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

type LegacySpec = (&'static str, String, OscVal, bool);
pub(crate) fn legacy_writes(cfg:&OscSettings, address:&str)->bool {
    (cfg.flags.has(OscFlags::CHATBOX) && address=="/chatbox/input")
        || legacy_specs(cfg,Telemetry::default()).0.iter().any(|(_,a,_,on)| *on && a==address)
}
fn legacy_specs(cfg:&OscSettings,t:Telemetry)->(Vec<LegacySpec>,i32) {
    let bpm_f = if t.smoothed_bpm > 1.0 { t.smoothed_bpm } else { f32::from(t.bpm) };
    let cal_bpm = (bpm_f * cfg.cal_scale + cfg.cal_offset).clamp(0.0, 255.0);
    let cal_i = cal_bpm.round() as i32;
    let norm = (cal_bpm / f32::from(cfg.norm_max.max(1))).clamp(0.0, 1.0);
    let span = f32::from(cfg.bpm_max.saturating_sub(cfg.bpm_min).max(1));
    let range = ((cal_bpm - f32::from(cfg.bpm_min)) / span).clamp(0.0, 1.0);
    let signed = range * 2.0 - 1.0;
    let bat_f = t.battery.map_or(0.0, |b| f32::from(b) / 100.0);

    let mut specs: Vec<(&'static str, String, OscVal, bool)> = Vec::with_capacity(28);
    let f = cfg.flags;
    if f.has(OscFlags::VRCOSC) {
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Normalised".into(), OscVal::Float(norm), true));
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Connected".into(), OscVal::Bool(t.connected), true));
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Value".into(), OscVal::Int(cal_i), true));
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Average".into(), OscVal::Int(i32::from(t.avg_bpm)), true));
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Beat".into(), OscVal::Bool(t.beat_pulse), true));
        specs.push(("VRC", "/avatar/parameters/VRCOSC/Heartrate/Enabled".into(), OscVal::Bool(t.connected), true));
    }
    if f.has(OscFlags::NYADES) {
        specs.push(("NYA", "/avatar/parameters/NyadesCounter/HeartRateValue".into(), OscVal::Float(norm), true));
    }
    if f.has(OscFlags::CLASSIC) {
        specs.push(("CLS", "/avatar/parameters/HR".into(), OscVal::Int(cal_i), true));
        specs.push(("CLS", "/avatar/parameters/HRPercent".into(), OscVal::Float(range), true));
        specs.push(("CLS", "/avatar/parameters/floatHR".into(), OscVal::Float(signed), true));
        specs.push(("CLS", "/avatar/parameters/isHRConnected".into(), OscVal::Bool(t.connected), true));
        specs.push(("CLS", "/avatar/parameters/HeartBeatToggle".into(), OscVal::Bool(t.beat_toggle), true));
        specs.push(("CLS", "/avatar/parameters/HRBattery".into(), OscVal::Float(bat_f), true));
    }
    if f.has(OscFlags::DIGITS) {
        specs.push(("DIG", "/avatar/parameters/onesHR".into(), OscVal::Int(cal_i % 10), true));
        specs.push(("DIG", "/avatar/parameters/tensHR".into(), OscVal::Int((cal_i / 10) % 10), true));
        specs.push(("DIG", "/avatar/parameters/hundredsHR".into(), OscVal::Int((cal_i / 100) % 10), true));
    }
    for r in &cfg.custom_routes {
        let addr = r.normalized_address();
        if addr.is_empty() {
            continue;
        }
        let val = eval_metric(r.source, r.param_type, t, norm, range, signed, cal_bpm, bat_f);
        specs.push(("USR", addr, val, r.enabled));
    }

    (specs,cal_i)
}

pub struct OscEngine {
    sock: UdpSocket,
    resolved:Option<(String,u16,Instant,Option<SocketAddr>)>,
    pub output_error:bool,
    last_sent: HashMap<String, OscVal>,
    last_chat: Instant,
    sent_count: u32,
    rate_start: Instant,
    pub pkt_per_sec: f32,
    pub chatbox_preview: String,
    pub channels: Vec<ChannelView>,
}

impl OscEngine {
    pub fn new() -> Result<Self, String> {
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        let _ = sock.set_nonblocking(true);
        Ok(Self {
            sock,
            resolved:None,
            output_error:false,
            last_sent: HashMap::new(),
            last_chat: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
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
        if self.resolved.as_ref().and_then(|v|v.3)!=endpoint{self.reset_cache();}
        self.resolved=Some((cfg.host.clone(),cfg.port,Instant::now(),endpoint));
    }

    pub fn reset_cache(&mut self) {
        self.last_sent.clear();
    }

    pub fn tick(&mut self, cfg: &OscSettings, disc: &OscDiscovery, t: Telemetry) {
        let dest=self.resolved.as_ref().filter(|(h,p,_,_)|*h==cfg.host && *p==cfg.port).and_then(|v|v.3)
            .or_else(||cfg.host.parse::<std::net::Ipv4Addr>().ok().map(|ip|SocketAddr::from((ip,cfg.port))));
        self.output_error=dest.is_none();
        let Some(dest)=dest else {self.channels.clear();self.pkt_per_sec=0.;return;};
        let (specs, cal_i)=legacy_specs(cfg,t);
        let f=cfg.flags;
        let auto_filter = cfg.mode == RouteMode::Auto && !disc.avatar_params.is_empty();
        self.channels.clear();
        for (tag, addr, val, enabled) in specs {
            let matched = !auto_filter || disc.avatar_params.contains(&addr);
            let active = enabled && matched;
            if active && self.last_sent.get(&addr) != Some(&val) {
                let pkt = encode_osc(&addr, val);
                if self.sock.send_to(&pkt, &dest).is_ok() {
                    self.sent_count += 1;
                    self.last_sent.insert(addr.clone(), val);
                } else{self.output_error=true;}
            }
            let _ = tag;
            self.channels.push(ChannelView { active });
        }

        let msg = cfg
            .chatbox_tpl
            .replace("{beat}", if t.beat_pulse { "♥" } else { "♡" })
            .replace("{bpm}", &cal_i.to_string())
            .replace("{avg}", &t.avg_bpm.to_string())
            .replace("{bat}", &t.battery.map_or_else(|| "--".into(), |b| b.to_string()))
            .replace("{hrv}", &t.hrv_ms.map_or_else(|| "--".into(), |h| format!("{h:.0}")));
        self.chatbox_preview.clone_from(&msg);
        if f.has(OscFlags::CHATBOX)
            && t.connected
            && self.last_chat.elapsed() >= Duration::from_millis(u64::from(cfg.chatbox_interval_ms))
        {
            self.last_chat = Instant::now();
            if self.sock.send_to(&encode_chatbox(&msg), &dest).is_ok() {
                self.sent_count += 1;
            } else{self.output_error=true;}
        }

        let el = self.rate_start.elapsed().as_secs_f32();
        if el >= 1.0 {
            self.pkt_per_sec = self.sent_count as f32 / el;
            self.sent_count = 0;
            self.rate_start = Instant::now();
        }
    }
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
    };
    match ty {
        OscParamType::Float => OscVal::Float(raw),
        OscParamType::Int => OscVal::Int(raw.round() as i32),
        OscParamType::Bool => OscVal::Bool(raw > 0.5),
    }
}
