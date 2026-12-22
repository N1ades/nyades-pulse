use crate::theme::Theme;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
#[cfg(not(feature="study"))]
mod appearance;
#[cfg(not(feature="study"))]
pub(crate) use appearance::{AppearanceSave, save_audio_prefs, save_language, save_live_hr, save_pattern};
#[cfg(not(feature="study"))]
static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn appearance_key(key: &str) -> bool {
    matches!(key, "theme" | "custom" | "background_opacity" | "background_blur"
        | "hue_shift" | "reduce_motion" | "reduce_transparency")
}


#[cfg(test)]
mod migration_tests {
    use super::*;
    #[test]
    fn swapping_two_receivers_preserves_all_28_pairs() {
        for a in 0..8 {
            for b in a+1..8 {
                let mut s=Settings::default();
                s.contact.zones.swap(a,b);
                s.contact.zones[a].enabled=true;
                s.contact.zones[b].enabled=true;
                assert_eq!(Settings::parse(&s.serialize()).contact, s.contact);
            }
        }
    }

    #[test]
    fn duplicated_receivers_are_not_armed() {
        let s=Settings::parse("contact_active=1\ncontact_zone=0|1|/avatar/parameters/Test\ncontact_zone=1|1|/avatar/parameters/Test\n");
        assert!(!s.contact.zones[0].enabled && !s.contact.zones[1].enabled);
    }

    #[test]
    fn port_change_never_waits_for_discovery() {
        let mut d=crate::osc::OscDiscovery::default();
        d.poll(9000,false);
        d.poll(9234,false);
        assert_eq!(d.osc_port,9234);
    }
}

#[cfg(test)]
mod dormant_rules {
    use crate::config::{Settings,OscFlags};
    const OLD:&str="rules_live=1\nrule_port=9001\nrule=broken\nrule=1|z0|both|0.65|b|state|1|250|/avatar/parameters/Test\n";
    #[test]
    fn archived_lines_survive_touch_osc_and_damaged_ini_is_not_replaced() -> Result<(),String>{
        let dir=std::env::temp_dir().join(format!("pulse-archive-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
        std::fs::create_dir(&dir).map_err(|e|e.to_string())?;
        let file=dir.join("settings.ini");
        std::fs::write(&file,OLD).map_err(|e|e.to_string())?;
        let mut cfg=Settings::parse(OLD);
        cfg.contact.cooldown_ms=0;
        cfg.osc.port=9123;
        cfg.save_into(&dir)?;
        let saved=std::fs::read_to_string(&file).map_err(|e|e.to_string())?;
        assert!(saved.contains(OLD));
        let check=Settings::parse(&saved);
        assert_eq!((check.contact.cooldown_ms,check.osc.port),(0,9123));
        assert_eq!(cfg.archived_rules,check.archived_rules);
        for damaged in [vec![0xff,0xfe,65,0],vec![65,0,66]] {
            std::fs::write(&file,&damaged).map_err(|e|e.to_string())?;
            assert!(cfg.save_into(&dir).is_err());
            assert_eq!(std::fs::read(&file).map_err(|e|e.to_string())?,damaged);
        }
        std::fs::remove_file(file).map_err(|e|e.to_string())?;
        std::fs::remove_dir(dir).map_err(|e|e.to_string())
    }
    #[test]
    fn new_packs_do_not_flip_prior_choices() {
        for mask in 0..64 {
            let input=format!("osc_flags={mask}\n{OLD}");
            let cfg=Settings::parse(&input);
            assert_eq!(cfg.osc.flags.0,mask);
            let restored=Settings::parse(&cfg.serialize());
            assert_eq!(restored.osc.flags.0,mask);
            assert_eq!(restored.archived_rules,cfg.archived_rules);
        }
        let flags=Settings::default().osc.flags;
        for flag in [OscFlags::VRCOSC,OscFlags::NYADES,OscFlags::CLASSIC,OscFlags::DIGITS,OscFlags::CHATBOX] {
            assert!(flags.has(flag));
        }
    }
}

pub const BPM_SCALE_MIN: u16 = 30;
pub const BPM_SCALE_MAX: u16 = 220;
pub const WATCH_LOCALES: [&str; 6] = ["en-US", "ru-RU", "ja-JP", "zh-CN", "de-DE", "es-ES"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteMode {
    Auto,
    All,
}

impl RouteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::All => "all",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.trim() == "all" { Self::All } else { Self::Auto }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherCond {
    Sunny,
    Cloudy,
    Overcast,
    Rain,
    Snow,
    Storm,
}

impl WeatherCond {
    pub const ALL: [Self; 6] = [
        Self::Sunny,
        Self::Cloudy,
        Self::Overcast,
        Self::Rain,
        Self::Snow,
        Self::Storm,
    ];

    pub fn icon_code(self) -> u8 {
        match self {
            Self::Sunny => 0x00,
            Self::Cloudy => 0x01,
            Self::Overcast => 0x02,
            Self::Storm => 0x04,
            Self::Rain => 0x08,
            Self::Snow => 0x0F,
        }
    }

    pub fn from_code(code: u8) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.icon_code() == code)
            .unwrap_or(Self::Sunny)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sunny => "Sunny",
            Self::Cloudy => "Cloudy",
            Self::Overcast => "Overcast",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
            Self::Storm => "Storm",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&c| c == self).unwrap_or(0);
        *Self::ALL.get((i + 1) % Self::ALL.len()).unwrap_or(&Self::Sunny)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricSource {
    BpmRaw,
    BpmNormalised,
    BpmRange,
    BpmSigned,
    AvgRaw,
    BeatPulse,
    BeatToggle,
    Connected,
    BatteryNorm,
    BatteryPct,
    HrvMs,
    Steps,
    Calories,
    HeartSpike,
    HeartSpikeBool,
    OffWrist,
}

impl MetricSource {
    pub const ALL: [Self; 16] = [
        Self::BpmNormalised,
        Self::BpmRange,
        Self::BpmRaw,
        Self::BpmSigned,
        Self::AvgRaw,
        Self::BeatPulse,
        Self::BeatToggle,
        Self::Connected,
        Self::BatteryNorm,
        Self::BatteryPct,
        Self::HrvMs,
        Self::Steps,
        Self::Calories,
        Self::HeartSpike,
        Self::HeartSpikeBool,
        Self::OffWrist,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::BpmRaw => "bpm",
            Self::BpmNormalised => "norm",
            Self::BpmRange => "range",
            Self::BpmSigned => "signed",
            Self::AvgRaw => "avg",
            Self::BeatPulse => "beat",
            Self::BeatToggle => "toggle",
            Self::Connected => "conn",
            Self::BatteryNorm => "bat_norm",
            Self::BatteryPct => "bat_pct",
            Self::HrvMs => "hrv",
            Self::Steps => "steps",
            Self::Calories => "kcal",
            Self::HeartSpike => "spike",
            Self::HeartSpikeBool => "spike_bool",
            Self::OffWrist => "off_wrist",
        }
    }

    pub fn from_key(k: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|m| m.key() == k.trim())
            .unwrap_or(Self::BpmNormalised)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscParamType {
    Float,
    Int,
    Bool,
}

impl OscParamType {
    pub fn key(self) -> &'static str {
        match self {
            Self::Float => "f",
            Self::Int => "i",
            Self::Bool => "b",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k.trim() {
            "i" | "Int" => Self::Int,
            "b" | "Bool" => Self::Bool,
            _ => Self::Float,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomRoute {
    pub address: String,
    pub source: MetricSource,
    pub param_type: OscParamType,
    pub enabled: bool,
}

impl CustomRoute {
    pub fn normalized_address(&self) -> String {
        let t = self.address.trim();
        if t.is_empty() {
            String::new()
        } else if t.starts_with('/') {
            t.to_owned()
        } else {
            format!("/avatar/parameters/{t}")
        }
    }
}

/// Compact bitmask for OSC output packs & UI visibility (replaces 7 loose booleans).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OscFlags(pub u16);

impl OscFlags {
    pub const OSCQUERY: u16 = 1 << 0;
    pub const VRCOSC: u16 = 1 << 1;
    pub const NYADES: u16 = 1 << 2;
    pub const CLASSIC: u16 = 1 << 3;
    pub const DIGITS: u16 = 1 << 4;
    pub const CHATBOX: u16 = 1 << 5;
    /// Append live Windows SMTC track (`♪ Artist - Title`) to VRChat Chatbox.
    pub const CHATBOX_MUSIC: u16 = 1 << 6;
    /// Show dynamic heart-rate zone badge & send clean AFK message when watch is off-wrist.
    pub const CHATBOX_SMART: u16 = 1 << 7;

    pub const DEFAULT: Self = Self(Self::OSCQUERY | Self::VRCOSC | Self::NYADES | Self::CLASSIC | Self::DIGITS | Self::CHATBOX);

    pub fn has(self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    pub fn toggle(&mut self, bit: u16) {
        self.0 ^= bit;
    }
}

/// Compact bitmask for Watch D3 sensors & PC bridge switches (replaces 9 loose booleans).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatchFlags(pub u16);

impl WatchFlags {
    /// Opt-in active `19/01 {01:03}` RRI/HRV stream (shows "Measuring..." on watch screen).
    /// OFF by default: silent passive `19/03` live HR runs with zero watch-screen banner!
    pub const HRV_RRI: u16 = 1 << 9;
    pub const MEDIA_BRIDGE: u16 = 1 << 1;
    pub const FIND_PC: u16 = 1 << 2;
    pub const IMPERIAL: u16 = 1 << 3;
    pub const AUTO_HR: u16 = 1 << 4;
    pub const TRUSLEEP: u16 = 1 << 5;
    pub const AUTO_SPO2: u16 = 1 << 6;
    pub const HIGH_HR: u16 = 1 << 7;
    pub const LOW_HR: u16 = 1 << 8;
    pub const AUTO_WEATHER: u16 = 1 << 10;
    pub const WIN_NOTIFS: u16 = 1 << 11;
    /// Forward only messenger & email notifications (skip OS/browser/system noise).
    pub const NOTIF_MESSENGERS_ONLY: u16 = 1 << 12;
    /// Pause PC toast forwarding while a fullscreen game/D3D app is active.
    pub const NOTIF_DND_FULLSCREEN: u16 = 1 << 13;

    pub const DEFAULT: Self = Self(
        Self::MEDIA_BRIDGE
            | Self::FIND_PC
            | Self::AUTO_HR
            | Self::TRUSLEEP
            | Self::AUTO_SPO2,
    );

    pub fn has(self, bit: u16) -> bool {
        (self.0 & bit) != 0
    }

    pub fn toggle(&mut self, bit: u16) {
        self.0 ^= bit;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OscSettings {
    pub host: String,
    pub port: u16,
    pub mode: RouteMode,
    pub flags: OscFlags,
    pub bpm_min: u16,
    pub bpm_max: u16,
    pub norm_max: u16,
    pub smooth_pct: u8,
    pub cal_scale: f32,
    pub cal_offset: f32,
    pub chatbox_tpl: String,
    pub chatbox_interval_ms: u16,
    pub custom_routes: Vec<CustomRoute>,
}

impl Default for OscSettings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 9000,
            mode: RouteMode::Auto,
            flags: OscFlags::DEFAULT,
            bpm_min: 55,
            bpm_max: 195,
            norm_max: 200,
            smooth_pct: 15,
            cal_scale: 1.0,
            cal_offset: 0.0,
            chatbox_tpl: "{beat} {bpm} BPM · AVG {avg} · BAT {bat}%".into(),
            chatbox_interval_ms: 2500,
            custom_routes: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceMode {
    #[default]
    HuaweiWatch,
    BleHeartRate,
    PhoneBridge,
}

impl DeviceMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HuaweiWatch => "huawei",
            Self::BleHeartRate => "ble_hr",
            Self::PhoneBridge => "phone_bridge",
        }
    }

    pub fn parse(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("ble_hr") {
            Self::BleHeartRate
        } else if t.eq_ignore_ascii_case("phone_bridge") {
            Self::PhoneBridge
        } else {
            Self::HuaweiWatch
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchShape {
    #[default]
    Rect408x480,
    Round466x466,
}

impl WatchShape {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rect408x480 => "rect",
            Self::Round466x466 => "round",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("round") {
            Self::Round466x466
        } else {
            Self::Rect408x480
        }
    }

    pub fn from_model_name(name: &str) -> Self {
        let low = name.to_ascii_lowercase();
        if low.contains("watch gt")
            || low.contains("watch 4")
            || low.contains("watch 5")
            || low.contains("ultimate")
            || low.contains("buds")
        {
            Self::Round466x466
        } else {
            Self::Rect408x480
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchSettings {
    /// PC subscription. Independent of the watch's all-day HR measurement setting.
    pub live_hr: bool,
    /// Saved Windows Core Audio toggle preferences for the connected Watch D3 (`None` = unchanged).
    pub audio_speaker: Option<bool>,
    pub audio_mic: Option<bool>,
    pub device_mode: DeviceMode,
    pub shape: WatchShape,
    pub bridge_host: String,
    pub bridge_port: u16,
    pub bridge_pin: String,
    pub flags: WatchFlags,
    pub locale: String,
    pub weather_city: String,
    pub weather_temp_c: i8,
    pub weather_cond: WeatherCond,
    pub high_hr_bpm: u8,
    pub low_hr_bpm: u8,
    pub step_goal: u32,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            live_hr: true,
            audio_speaker: None,
            audio_mic: None,
            device_mode: DeviceMode::HuaweiWatch,
            shape: WatchShape::Rect408x480,
            bridge_host: String::new(),
            bridge_port: crate::phone_bridge::DEFAULT_PORT,
            bridge_pin: String::new(),
            flags: WatchFlags::DEFAULT,
            locale: "en-US".into(),
            weather_city: "Moscow".into(),
            weather_temp_c: 18,
            weather_cond: WeatherCond::Sunny,
            high_hr_bpm: 150,
            low_hr_bpm: 45,
            step_goal: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackerArm {
    #[default]
    Left,
    Right,
    Both,
}

impl TrackerArm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Both => "both",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "right" => Self::Right,
            "both" => Self::Both,
            _ => Self::Left,
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Both => 2,
        }
    }
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Right,
            2 => Self::Both,
            _ => Self::Left,
        }
    }
    pub fn has_left(self) -> bool {
        matches!(self, Self::Left | Self::Both)
    }
    pub fn has_right(self) -> bool {
        matches!(self, Self::Right | Self::Both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackerSettings {
    pub enabled: bool,
    pub arm: TrackerArm,
    /// 0 = wrist, 50 = forearm midpoint (between wrist and elbow), 100 = elbow.
    pub position_pct: u8,
    pub use_watch_imu: bool,
    /// Arm proportion scale in percent (80..=120, default 100).
    pub arm_scale_pct: u8,
    /// Pose & sensor smoothing strength (0..=100, default 30).
    pub smoothing_pct: u8,
    /// IK estimation weight vs Watch D3 sensor (0..=100, default 35).
    pub estimate_pct: u8,
    /// Measured shoulder-to-shoulder width in mm (default 350).
    pub shoulder_width_mm: u16,
    /// Measured upper arm length in mm (default 290).
    pub upper_arm_mm: u16,
    /// Measured forearm length in mm (default 260).
    pub forearm_mm: u16,
    /// Persisted verified Watch D3 forearm axis (unit vector * 10000).
    pub watch_axis_q14: Option<[i16; 3]>,
    /// Persisted Waist Vive tracker local forward vector (unit vector * 10000).
    pub waist_fwd_q14: Option<[i16; 3]>,
}

impl Default for TrackerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            arm: TrackerArm::Left,
            position_pct: 50,
            use_watch_imu: true,
            arm_scale_pct: 100,
            smoothing_pct: 30,
            estimate_pct: 35,
            shoulder_width_mm: 350,
            upper_arm_mm: 290,
            forearm_mm: 260,
            watch_axis_q14: None,
            waist_fwd_q14: None,
        }
    }
}

pub(crate) fn encode_unit_q14(v: [f64; 3]) -> Option<[i16; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !n.is_finite() || n < 1e-6 {
        return None;
    }
    Some([
        ((v[0] / n) * 10_000.0).round().clamp(-10_000.0, 10_000.0) as i16,
        ((v[1] / n) * 10_000.0).round().clamp(-10_000.0, 10_000.0) as i16,
        ((v[2] / n) * 10_000.0).round().clamp(-10_000.0, 10_000.0) as i16,
    ])
}

pub(crate) fn decode_unit_q14(q: [i16; 3]) -> Option<[f64; 3]> {
    let v = [f64::from(q[0]) / 10_000.0, f64::from(q[1]) / 10_000.0, f64::from(q[2]) / 10_000.0];
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 0.5).then_some([v[0] / n, v[1] / n, v[2] / n])
}

fn parse_q14_csv(raw: &str) -> Option<[i16; 3]> {
    let mut parts = raw.split(',');
    let x = parts.next()?.trim().parse::<i16>().ok()?;
    let y = parts.next()?.trim().parse::<i16>().ok()?;
    let z = parts.next()?.trim().parse::<i16>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    decode_unit_q14([x, y, z]).and_then(encode_unit_q14)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Passive INI preservation only. No rule parser or execution engine is linked.
    pub(crate) archived_rules: Vec<String>,
    pub language: crate::i18n::Lang,
    pub onboarding_done: bool,
    pub call: crate::call::Pattern,
    pub contact: crate::contact::ContactSettings,
    pub theme: Theme,
    pub osc: OscSettings,
    pub watch: WatchSettings,
    pub tracker: TrackerSettings,
    pub gesture: crate::gesture::GestureSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            archived_rules: Vec::new(),
            language: crate::i18n::Lang::default(),
            onboarding_done: true,
            call: crate::call::Pattern::default(),
            contact: crate::contact::ContactSettings::default(),
            theme: Theme::default(),
            osc: OscSettings::default(),
            watch: WatchSettings::default(),
            tracker: TrackerSettings::default(),
            gesture: crate::gesture::GestureSettings::default(),
        }
    }
}

use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
pub static AUDIT:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
#[cfg(feature="study")]
pub fn data_dir()->Result<PathBuf,String>{Err("Dry run: no personal folders.".into())}
#[cfg(not(feature="study"))]
pub fn data_dir() -> Result<PathBuf, String> {
    if AUDIT.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Personal data is unavailable during the visual audit.".into());
    }
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|base| PathBuf::from(base).join("NyadesPulse"))
        .ok_or_else(|| "Could not determine LocalAppData directory".to_owned())
}

impl Settings {
    pub fn load() -> Self {
        let Ok(dir) = data_dir() else {
            diagnose(Subsystem::Settings, Operation::Load, Outcome::Unavailable);
            return Self::default();
        };
        match fs::read_to_string(dir.join("settings.ini")) {
            Ok(raw) => {
                let settings = Self::parse(&raw);
                diagnose(Subsystem::Settings, Operation::Load, Outcome::Ok);
                settings
            }
            Err(error) => {
                let not_found = error.kind() == std::io::ErrorKind::NotFound;
                diagnose(
                    Subsystem::Settings, Operation::Load,
                    if not_found { Outcome::Defaulted } else { Outcome::Failed },
                );
                let mut cfg = Self::default();
                if not_found && !cfg!(feature = "study") && !AUDIT.load(std::sync::atomic::Ordering::Relaxed) {
                    cfg.onboarding_done = false;
                }
                cfg
            }
        }
    }

    #[cfg(feature="study")]
    pub fn save(&self)->Result<(),String>{
        Ok(())
    }
    #[cfg(not(feature="study"))]
    pub fn save(&self) -> Result<(), String> {
        let saved = (|| {
            let _guard=WRITE_LOCK.lock().map_err(|_|"Settings locked.")?;
            self.save_into(&data_dir()?)
        })();
        diagnose(Subsystem::Settings, Operation::Save,
            if saved.is_ok() { Outcome::Ok } else { Outcome::Failed });
        saved
    }

    fn save_into(&self,dir:&std::path::Path) -> Result<(), String> {
        // Keep even unknown legacy rows exactly as found; they're inert. Do not
        // discard changes made by an external editor, or touch damaged files.
        match fs::read_to_string(dir.join("settings.ini")) {
            Ok(raw) if raw.contains('\0')=>Err("Existing settings need review.".into()),
            Ok(raw)=>{
                let mut next=self.clone();
                next.archived_rules=Self::parse(&raw).archived_rules;
                next.write_ini(dir)
            }
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>self.write_ini(dir),
            Err(e)=>Err(format!("Original settings not readable: {e}")),
        }
    }

    fn write_ini(&self,dir:&std::path::Path)->Result<(),String>{
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join("settings.ini");
        let tmp = dir.join("settings.ini.tmp");
        fs::write(&tmp, self.serialize()).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn serialize(&self) -> String {
        let o = &self.osc;
        let w = &self.watch;
        let mut s = format!(
            "theme={}\ncustom={:06X},{:06X},{:06X},{:06X}\n\
             osc_host={}\nosc_port={}\nmode={}\nosc_flags={}\n\
             bpm_min={}\nbpm_max={}\nnorm_max={}\nsmooth={}\n\
             cal_scale={:.6}\ncal_offset={:.4}\nchatbox_tpl={}\nchatbox_ms={}\n\
             watch_flags={}\nwin_notifs={}\nwatch_locale={}\nweather_city={}\nweather_temp={}\nweather_icon={}\n\
             high_hr={}\nlow_hr={}\nstep_goal={}\n",
            self.theme.index,
            self.theme.custom[0],
            self.theme.custom[1],
            self.theme.custom[2],
            self.theme.custom[3],
            o.host,
            o.port,
            o.mode.as_str(),
            o.flags.0,
            o.bpm_min,
            o.bpm_max,
            o.norm_max,
            o.smooth_pct,
            o.cal_scale,
            o.cal_offset,
            o.chatbox_tpl.replace(['\r', '\n'], " "),
            o.chatbox_interval_ms,
            w.flags.0,
            u8::from(w.flags.has(WatchFlags::WIN_NOTIFS)),
            w.locale,
            w.weather_city.replace(['\r', '\n'], " "),
            w.weather_temp_c,
            w.weather_cond.icon_code(),
            w.high_hr_bpm,
            w.low_hr_bpm,
            w.step_goal,
        );
        let _ = writeln!(s, "language={}", self.language.code());
        let _ = writeln!(s, "onboarding_done={}", u8::from(self.onboarding_done));
        let _ = writeln!(s, "watch_live_hr={}", u8::from(w.live_hr));
        let _ = writeln!(s, "device_mode={}", w.device_mode.as_str());
        let _ = writeln!(s, "watch_shape={}", w.shape.as_str());
        let _ = writeln!(s, "bridge_host={}", w.bridge_host.replace(['\r', '\n'], ""));
        let _ = writeln!(s, "bridge_port={}", w.bridge_port);
        let _ = writeln!(s, "bridge_pin={}", w.bridge_pin.replace(['\r', '\n'], ""));
        if let Some(enabled) = w.audio_speaker {
            let _ = writeln!(s, "watch_audio_speaker={}", u8::from(enabled));
        }
        if let Some(enabled) = w.audio_mic {
            let _ = writeln!(s, "watch_audio_mic={}", u8::from(enabled));
        }
        let _ = writeln!(s, "call_pattern={}",self.call.encode());
        for r in &o.custom_routes {
            let _ = writeln!(
                s,
                "route={}|{}|{}|{}",
                r.address.replace(['|', '\r', '\n'], ""),
                r.source.key(),
                r.param_type.key(),
                u8::from(r.enabled)
            );
        }
        let _=writeln!(s,"background_opacity={}",self.theme.background_opacity);
        let _=writeln!(s,"background_blur={}",self.theme.background_blur);
        let _=writeln!(s,"hue_shift={}\nreduce_motion={}\nreduce_transparency={}",self.theme.hue_shift,
            u8::from(self.theme.reduce_motion),u8::from(self.theme.reduce_transparency));
        for row in &self.archived_rules {let _ = writeln!(s,"{row}");}
        let c = &self.contact;
        let _ = writeln!(s, "contact_active={}\ncontact_port={}\ncontact_cooldown_ms={}\ncontact_threshold_pct={}",
            u8::from(c.active), c.port, c.cooldown_ms, c.threshold_pct);
        let _ = writeln!(s, "contact_hold_ms={}\ncontact_trigger={}", c.hold_ms, c.trigger.key());
        for (i, zone) in c.zones.iter().enumerate() {
            let _ = writeln!(
                s,
                "contact_zone={i}|{}|{}|{}",
                u8::from(zone.enabled),
                zone.address,
                zone.haptic.key()
            );
        }
        let t = &self.tracker;
        let _ = writeln!(
            s,
            "tracker_enabled={}\ntracker_arm={}\ntracker_pos_pct={}\ntracker_watch_imu={}\ntracker_arm_scale={}\ntracker_smoothing={}\ntracker_estimate={}\ntracker_shoulder_mm={}\ntracker_upper_mm={}\ntracker_forearm_mm={}",
            u8::from(t.enabled),
            t.arm.as_str(),
            t.position_pct,
            u8::from(t.use_watch_imu),
            t.arm_scale_pct,
            t.smoothing_pct,
            t.estimate_pct,
            t.shoulder_width_mm,
            t.upper_arm_mm,
            t.forearm_mm,
        );
        if let Some([x, y, z]) = t.watch_axis_q14 {
            let _ = writeln!(s, "tracker_watch_axis={x},{y},{z}");
        }
        if let Some([x, y, z]) = t.waist_fwd_q14 {
            let _ = writeln!(s, "tracker_waist_fwd={x},{y},{z}");
        }
        let g = &self.gesture;
        let _ = writeln!(
            s,
            "gesture_enabled={}\ngesture_twist={}\ngesture_shake={}\ngesture_osc_param={}\ngesture_sensitivity={}",
            u8::from(g.enabled),
            g.twist_action.key(),
            g.shake_action.key(),
            g.osc_param.replace(['\r', '\n'], ""),
            g.sensitivity_pct,
        );
        s
    }

    pub fn parse(raw: &str) -> Self {
        let mut cfg = Self::default();
        // A pre-list installation without an explicit mask never opted into Chatbox.
        if !raw.trim().is_empty() {
            cfg.osc.flags.0 &= !(OscFlags::DIGITS | OscFlags::CHATBOX);
        }
        // Legacy flags may express an existing choice. A dedicated key takes priority;
        // a malformed or conflicting duplicate must never silently turn forwarding on.
        let mut mirror: Option<bool> = None;
        let mut existing_appearance = false;
        for line in raw.trim_start_matches('\u{feff}').lines() {
            if let Some((k, v)) = line.split_once('=') {
                let kt = k.trim();
                let vt = v.trim();
                if !existing_appearance && appearance_key(kt) {
                    cfg.theme = crate::theme::Theme::legacy();
                    existing_appearance = true;
                }
                if matches!(kt,"rules_live"|"rule_port"|"rule") {
                    cfg.archived_rules.push(line.to_owned());
                } else if kt == "call_pattern" {
                    cfg.call=crate::call::Pattern::parse(vt).unwrap_or_default();
                } else if kt == "watch_live_hr" {
                    // Older files have no key and keep automatic streaming. Fail closed
                    // on malformed values or two conflicting choices in the same file.
                    cfg.watch.live_hr &= vt == "1";
                } else if kt == "win_notifs" {
                    mirror = Some(mirror.unwrap_or(true) && vt == "1");
                } else {
                    cfg.apply_kv(kt, vt);
                }
            }
        }
        // Validate the final map, not partial rows against still-unread defaults.
        // Keep ambiguous text visible for correction, but never arm either side.
        for i in 0..cfg.contact.zones.len() {
            if cfg.contact.ambiguous(i) {
                if let Some(zone) = cfg.contact.zones.get_mut(i) { zone.enabled = false; }
            }
        }
        if let Some(enabled) = mirror {
            if enabled { cfg.watch.flags.0 |= WatchFlags::WIN_NOTIFS; }
            else { cfg.watch.flags.0 &= !WatchFlags::WIN_NOTIFS; }
        }
        if cfg.osc.bpm_min + 10 > cfg.osc.bpm_max {
            cfg.osc.bpm_max = (cfg.osc.bpm_min + 10).min(BPM_SCALE_MAX);
        }
        cfg
    }

    fn apply_kv(&mut self, k: &str, v: &str) {
        if self.apply_osc_kv(k, v) {
            return;
        }
        match k {
            "language" => self.language = crate::i18n::Lang::parse(v),
            "onboarding_done" => self.onboarding_done = v != "0",
            "device_mode" => self.watch.device_mode = DeviceMode::parse(v),
            "watch_shape" => self.watch.shape = WatchShape::parse(v),
            "bridge_host" => v.clone_into(&mut self.watch.bridge_host),
            "bridge_port" => if let Ok(p) = v.parse::<u16>() && p > 0 { self.watch.bridge_port = p; },
            "bridge_pin" => v.chars().filter(char::is_ascii_digit).take(8).collect::<String>().clone_into(&mut self.watch.bridge_pin),
            "contact_active" => self.contact.active = v == "1",
            "contact_port" => if let Ok(port) = v.parse::<u16>() && port > 0 { self.contact.port = port; },
            "contact_cooldown_ms" => if let Ok(ms) = v.parse::<u64>() { self.contact.cooldown_ms = ms; },
            "contact_threshold_pct" => if let Ok(n @ 0..=100) = v.parse::<u8>() { self.contact.threshold_pct = n; },
            "contact_hold_ms" => if let Ok(ms) = v.parse::<u64>() { self.contact.hold_ms = ms; },
            "contact_trigger" => if let Some(edge) = crate::contact::Trigger::parse(v) { self.contact.trigger = edge; },
            "contact_zone" => {
                if let Some((index, tail)) = v.split_once('|')
                    && let Ok(i) = index.parse::<usize>()
                    && let Some((enabled, rest)) = tail.split_once('|')
                    && matches!(enabled, "0" | "1")
                {
                    let (address, haptic_raw) = rest.split_once('|').map_or((rest, None), |(a, h)| (a, Some(h)));
                    if crate::contact::valid_address(address)
                        && let Some(zone) = self.contact.zones.get_mut(i)
                    {
                        address.clone_into(&mut zone.address);
                        zone.enabled = enabled == "1";
                        if let Some(h) = haptic_raw {
                            zone.haptic = crate::contact::HapticPreset::parse(h);
                        }
                    }
                }
            }
            "theme" => if let Ok(i) = v.parse::<u8>() { self.theme.index = i.min(6); },
            "background_blur"=>if let Ok(n)=v.parse::<u16>(){self.theme.background_blur=n.min(100) as u8;},
            "background_opacity"=>if let Ok(n)=v.parse::<u8>(){self.theme.background_opacity=n.clamp(if cfg!(feature="rust-glass-ui"){0}else{20},100);},
            "hue_shift" => if let Ok(n)=v.parse::<i16>(){self.theme.hue_shift=n.clamp(-180,180);},
            "reduce_motion" => self.theme.reduce_motion=v=="1",
            "reduce_transparency" => self.theme.reduce_transparency=v=="1",
            "custom" => {
                for (slot, hex) in self.theme.custom.iter_mut().zip(v.split(',')) {
                    if let Ok(c) = u32::from_str_radix(hex.trim().trim_start_matches('#'), 16) {
                        *slot = c & 0x00FF_FFFF;
                    }
                }
            }
            "watch_flags" => if let Ok(f) = v.parse::<u16>() { self.watch.flags = WatchFlags(f); },
            "watch_audio_speaker" => if matches!(v, "0" | "1") { self.watch.audio_speaker = Some(v == "1"); },
            "watch_audio_mic" => if matches!(v, "0" | "1") { self.watch.audio_mic = Some(v == "1"); },
            "watch_locale" if !v.is_empty() => v.clone_into(&mut self.watch.locale),
            "weather_city" if !v.is_empty() => v.clone_into(&mut self.watch.weather_city),
            "weather_temp" => if let Ok(t) = v.parse::<i8>() { self.watch.weather_temp_c = t.clamp(-40, 50); },
            "weather_icon" => if let Ok(ic) = v.parse::<u8>() { self.watch.weather_cond = WeatherCond::from_code(ic); },
            "high_hr" => if let Ok(h) = v.parse::<u8>() { self.watch.high_hr_bpm = h.clamp(100, 180); },
            "low_hr" => if let Ok(l) = v.parse::<u8>() { self.watch.low_hr_bpm = l.clamp(40, 70); },
            "step_goal" => if let Ok(g) = v.parse::<u32>() { self.watch.step_goal = g.clamp(1000, 50_000); },
            "tracker_enabled" => self.tracker.enabled = v == "1",
            "tracker_arm" => self.tracker.arm = TrackerArm::parse(v),
            "tracker_pos_pct" => if let Ok(n) = v.parse::<u8>() { self.tracker.position_pct = n.min(100); },
            "tracker_watch_imu" => self.tracker.use_watch_imu = v == "1",
            "tracker_arm_scale" => if let Ok(n) = v.parse::<u8>() { self.tracker.arm_scale_pct = n.clamp(80, 120); },
            "tracker_smoothing" => if let Ok(n) = v.parse::<u8>() { self.tracker.smoothing_pct = n.min(100); },
            "tracker_estimate" => if let Ok(n) = v.parse::<u8>() { self.tracker.estimate_pct = n.min(100); },
            "tracker_shoulder_mm" => if let Ok(n) = v.parse::<u16>() { self.tracker.shoulder_width_mm = n.clamp(240, 520); },
            "tracker_upper_mm" => if let Ok(n) = v.parse::<u16>() { self.tracker.upper_arm_mm = n.clamp(200, 400); },
            "tracker_forearm_mm" => if let Ok(n) = v.parse::<u16>() { self.tracker.forearm_mm = n.clamp(180, 360); },
            "tracker_watch_axis" => self.tracker.watch_axis_q14 = parse_q14_csv(v),
            "tracker_waist_fwd" => self.tracker.waist_fwd_q14 = parse_q14_csv(v),
            "gesture_enabled" => self.gesture.enabled = v == "1",
            "gesture_twist" => self.gesture.twist_action = crate::gesture::GestureAction::parse(v),
            "gesture_shake" => self.gesture.shake_action = crate::gesture::GestureAction::parse(v),
            "gesture_osc_param" if !v.is_empty() => v.clone_into(&mut self.gesture.osc_param),
            "gesture_sensitivity" => if let Ok(n) = v.parse::<u8>() { self.gesture.sensitivity_pct = n.clamp(20, 100); },
            _ => {}
        }
    }

    fn apply_osc_kv(&mut self, k: &str, v: &str) -> bool {
        match k {
            "osc_host" if !v.is_empty() => v.clone_into(&mut self.osc.host),
            "osc_port" => if let Ok(p) = v.parse::<u16>() && p > 0 { self.osc.port = p; },
            "mode" | "route_mode" => self.osc.mode = RouteMode::parse(v),
            "osc_flags" => if let Ok(f) = v.parse::<u16>() { self.osc.flags = OscFlags(f); },
            "bpm_min" => if let Ok(n) = v.parse::<u16>() { self.osc.bpm_min = n.clamp(BPM_SCALE_MIN, BPM_SCALE_MAX - 10); },
            "bpm_max" => if let Ok(n) = v.parse::<u16>() { self.osc.bpm_max = n.clamp(BPM_SCALE_MIN + 10, BPM_SCALE_MAX); },
            "norm_max" => if let Ok(n @ 1..) = v.parse::<u16>() { self.osc.norm_max = n; },
            "smooth" | "smoothing" => if let Ok(n @ 0..=99) = v.parse::<u8>() { self.osc.smooth_pct = n; },
            "cal_scale" => if let Ok(f) = v.parse::<f32>() && f.is_finite() { self.osc.cal_scale = f.clamp(0.1, 10.0); },
            "cal_offset" => if let Ok(f) = v.parse::<f32>() && f.is_finite() { self.osc.cal_offset = f.clamp(-100.0, 100.0); },
            "chatbox_tpl" if !v.is_empty() => v.clone_into(&mut self.osc.chatbox_tpl),
            "chatbox_ms" => if let Ok(ms) = v.parse::<u16>() { self.osc.chatbox_interval_ms = ms.clamp(1500, 10_000); },
            "route" => {
                let parts: Vec<&str> = v.splitn(5, '|').collect();
                if let [addr, src, ty, en] = parts.as_slice()
                    && !addr.trim().is_empty()
                    && MetricSource::ALL.iter().any(|s| s.key() == *src)
                    && matches!(*ty, "f"|"i"|"b"|"Float"|"Int"|"Bool")
                    && matches!(*en, "0"|"1")
                {
                    self.osc.custom_routes.push(CustomRoute {
                        address: addr.trim().to_owned(),
                        source: MetricSource::from_key(src),
                        param_type: OscParamType::from_key(ty),
                        enabled: *en == "1",
                    });
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod live_hr_settings_tests {
    use super::*;

    #[test]
    fn live_hr_preference_is_not_daily_monitoring_or_output() {
        for (contents, expected) in [
            ("", "watch_live_hr=1"),
            ("watch_live_hr=1\n", "watch_live_hr=1"),
            ("watch_live_hr=0\n", "watch_live_hr=0"),
            ("watch_live_hr=0\nwatch_live_hr=1\n", "watch_live_hr=0"),
            ("watch_live_hr=oops\n", "watch_live_hr=0"),
        ] {
            for flags in [0, WatchFlags::AUTO_HR, WatchFlags::HRV_RRI, u16::MAX] {
                let cfg = Settings::parse(&format!("{contents}watch_flags={flags}\nosc_flags=25\n"));
                let text = cfg.serialize();
                assert!(text.lines().any(|line| line == expected), "{expected}");
                assert_eq!(cfg.watch.flags.0, flags);
                assert_eq!(cfg.osc.flags.0, 25);
                assert_eq!(Settings::parse(&text).watch, cfg.watch);
            }
        }
    }

    #[test]
    fn watch_audio_preferences_round_trip_and_ignore_malformed_values() {
        assert_eq!(Settings::parse("").watch.audio_speaker, None);
        assert_eq!(Settings::parse("").watch.audio_mic, None);
        assert_eq!(
            Settings::parse("watch_audio_speaker=oops\nwatch_audio_mic=2\n").watch.audio_speaker,
            None
        );
        for speaker in [None, Some(false), Some(true)] {
            for mic in [None, Some(false), Some(true)] {
                let mut cfg = Settings::default();
                cfg.watch.audio_speaker = speaker;
                cfg.watch.audio_mic = mic;
                let parsed = Settings::parse(&cfg.serialize());
                assert_eq!(parsed.watch.audio_speaker, speaker);
                assert_eq!(parsed.watch.audio_mic, mic);
            }
        }
    }

    #[test]
    fn device_mode_watch_shape_and_onboarding_round_trip() {
        assert!(Settings::default().onboarding_done);
        assert!(Settings::parse("theme=0\n").onboarding_done);
        assert!(!Settings::parse("onboarding_done=0\n").onboarding_done);
        assert_eq!(WatchShape::from_model_name("HUAWEI WATCH GT 5-123"), WatchShape::Round466x466);
        assert_eq!(WatchShape::from_model_name("HUAWEI WATCH 4 Pro"), WatchShape::Round466x466);
        assert_eq!(WatchShape::from_model_name("HUAWEI WATCH D3-ABC"), WatchShape::Rect408x480);
        assert_eq!(WatchShape::from_model_name("HUAWEI WATCH FIT 3"), WatchShape::Rect408x480);

        let mut cfg = Settings::default();
        cfg.onboarding_done = false;
        cfg.watch.device_mode = DeviceMode::PhoneBridge;
        cfg.watch.bridge_host = "192.168.1.42".into();
        cfg.watch.bridge_port = 39471;
        cfg.watch.bridge_pin = "482913".into();
        cfg.watch.shape = WatchShape::Round466x466;
        let parsed = Settings::parse(&cfg.serialize());
        assert!(!parsed.onboarding_done);
        assert_eq!(parsed.watch.device_mode, DeviceMode::PhoneBridge);
        assert_eq!(parsed.watch.bridge_host, "192.168.1.42");
        assert_eq!(parsed.watch.bridge_port, 39471);
        assert_eq!(parsed.watch.bridge_pin, "482913");
        assert_eq!(parsed.watch.shape, WatchShape::Round466x466);
    }
}
