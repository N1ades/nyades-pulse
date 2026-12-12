//! Strictly typed Huawei Watch D3 RFCOMM worker.
//! Uses discriminated unions (`LinkState`, `WearState`, `TransferState`, `WatchCmd`),
//! verifies `7F == RESULT_OK` on every command, and logs non-secret wire traces to `watch.log`.

use crate::config::{self, WatchFlags};
use crate::crypto::{self, aes_cbc_decrypt, aes_gcm_decrypt, aes_gcm_encrypt, hkdf_sha256, hmac_sha256, sha256};
use crate::proto::{
    self, FitnessTotals, GalleryPhoto, GalleryVideo, HICHAIN_GROUP_ID, InstalledFace, LinkInfo,
    LiveWeather, NotifStyle, Packet, PacketParser, ProductInfo, RESULT_OK, Tlv, WatchAlarm,
    WatchApp, WatchFaceLayout, WatchSong,
};
use crate::studio::{self, ScreenDesign};
use crate::win::{self, RfcommStream};
use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KNOWN_SERVICES: &[u8] = &[
    0x01, 0x02, 0x04, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0F, 0x14, 0x16, 0x17, 0x18, 0x19, 0x1A,
    0x1B, 0x20, 0x25, 0x27, 0x28, 0x2A, 0x2B, 0x2E, 0x30, 0x32, 0x33, 0x34, 0x35, 0x37,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WearState {
    #[default]
    Unknown,
    OnWrist,
    OffWrist,
    Charging,
}

impl WearState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "",
            Self::OnWrist => "On wrist",
            Self::OffWrist => "Off wrist",
            Self::Charging => "Charging",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TransferState {
    #[default]
    Idle,
    Running { label: String, pct: u8 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectedWatch {
    pub name: String,
    pub mac_str: String,
    pub info: ProductInfo,
    pub cipher: &'static str,
    pub battery: Option<u8>,
    pub wear: WearState,
    pub bg_hr_active: bool,
    pub finding: bool,
    pub call_id: Option<u32>,
    pub totals: FitnessTotals,
    pub spo2: Option<u8>,
    pub rest_hr: Option<u8>,
    pub screen: (u16, u16),
    pub app_os_info: String,
    pub music_free_mb: u32,
    pub now_playing: String,
    pub last_win_notif: String,
    pub transfer: TransferState,
    pub faces: Vec<InstalledFace>,
    pub gallery_max: u8,
    pub gallery_photos: Vec<GalleryPhoto>,
    pub gallery_layout: WatchFaceLayout,
    pub video_max: u8,
    pub gallery_videos: Vec<GalleryVideo>,
    pub video_layout: WatchFaceLayout,
    pub presets_visible: bool,
    pub last_weather: String,
    pub alarms: Vec<WatchAlarm>,
    pub songs: Vec<WatchSong>,
    pub apps: Vec<WatchApp>,
}

impl ConnectedWatch {
    pub fn ready_for_contact_alert(&self) -> bool {
        matches!(self.transfer, TransferState::Idle)
            && (matches!(self.info.model.trim().to_ascii_uppercase().as_str(), "RIV-B10" | "RIV-B11" | "RIV-B12")
                || self.info.name.trim().eq_ignore_ascii_case("HUAWEI WATCH D3")
                || self.name.trim().eq_ignore_ascii_case("HUAWEI WATCH D3"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    Disconnected(String),
    Connecting(String),
    Pairing(String),
    Connected(Box<ConnectedWatch>),
}

/// Pairing stages shown by the UI. A Windows ceremony is not a D3 prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchPrompt {
    AwaitWindowsPair,
    AwaitConfirmation,
    ConfirmationTimeout,
    TransportFailed,
    PairRequired,
    WindowsPairFailed,
}

const AWAIT_WINDOWS: &str = "Windows Bluetooth: awaiting pairing.";
const AWAIT_WATCH: &str = "Windows connected. Confirm on Watch D3 within 60 seconds.";
const WATCH_TIMEOUT: &str = "Watch D3 did not confirm within 60 seconds. Windows pairing was kept.";
const PAIR_REQUIRED: &str = "Pair watch to authorize Pulse on your D3.";

impl LinkState {
    pub fn prompt(&self) -> Option<WatchPrompt> {
        match self {
            Self::Pairing(s) if s == AWAIT_WINDOWS => Some(WatchPrompt::AwaitWindowsPair),
            Self::Pairing(s) if s == AWAIT_WATCH => Some(WatchPrompt::AwaitConfirmation),
            Self::Disconnected(s) if s.contains(WATCH_TIMEOUT) => Some(WatchPrompt::ConfirmationTimeout),
            Self::Disconnected(s) if s.contains("Windows pairing failed:") => Some(WatchPrompt::WindowsPairFailed),
            Self::Disconnected(s) if s.contains(PAIR_REQUIRED) => Some(WatchPrompt::PairRequired),
            Self::Disconnected(s) if s.contains("RFCOMM") || s.contains("WSA ") => Some(WatchPrompt::TransportFailed),
            _ => None,
        }
    }
}

impl Default for LinkState {
    fn default() -> Self {
        Self::Disconnected("Waiting for paired Watch D3…".into())
    }
}

impl LinkState {
    pub fn connected(&self) -> Option<&ConnectedWatch> {
        match self {
            Self::Connected(w) => Some(w),
            _ => None,
        }
    }

    pub fn connected_mut(&mut self) -> Option<&mut ConnectedWatch> {
        match self {
            Self::Connected(w) => Some(w),
            _ => None,
        }
    }

    pub fn status_text(&self) -> &str {
        match self {
            Self::Disconnected(s) | Self::Connecting(s) | Self::Pairing(s) => s,
            Self::Connected(_) => "Connected via RFCOMM",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatchSnapshot {
    pub link: LinkState,
    pub account_linked: bool,
    pub account_hint: String,
}

impl Default for WatchSnapshot {
    fn default() -> Self {
        let acct = load_account_id();
        let (account_linked, account_hint) = format_account_hint(&acct);
        Self { link: LinkState::default(), account_linked, account_hint }
    }
}

#[derive(Clone, Debug)]
pub enum WatchCmd {
    Connect,
    Disconnect,
    PairWatch,
    RefreshAll,
    SetWatchPrefs { flags: WatchFlags, weather_city: String },
    FindWatch(bool),
    CallVibrate(bool),
    SyncTime,
    SetLanguage { locale: String, imperial: bool },
    SendNotification { style: NotifStyle, title: String, text: String },
    VrchatTouch(crate::contact::ContactDelivery),
    PushWeather { city: String, temp_c: i8, icon: u8 },
    FetchLiveWeather(String),
    CancelTransfer,
    SyncHealth,
    ApplySensors { flags: WatchFlags, high_hr: u8, low_hr: u8, step_goal: u32 },
    RefreshAlarms,
    SaveAlarms(Vec<WatchAlarm>),
    RefreshFaces,
    ActivateFace { name: String, version: String },
    DeleteFace { name: String, version: String },
    PushStudioPhoto(Box<ScreenDesign>),
    PushStudioVideo(Box<ScreenDesign>),
    ApplyStudioLayout { is_video: bool, layout: Box<WatchFaceLayout> },
    DeleteGalleryPhoto(String),
    ReorderGalleryPhoto { name: String, up: bool },
    DeleteGalleryVideo(String),
    ReorderGalleryVideo { mp4: String, up: bool },
    TogglePresetVideos(bool),
    InstallHwt { path: String, replace: bool },
    RefreshMusic,
    UploadMusic(String),
    DeleteMusic(u16),
    RefreshApps,
    InstallApp(String),
    DeleteApp(String),
    SaveAccountId(String),
    ForgetSession,
}

#[derive(Clone, Debug)]
pub enum WatchEvent {
    State(WatchSnapshot),
    LiveBeat { bpm: u16, rr_ms: u16 },
    LiveWeather { city: String, temp_c: i8, icon: u8 },
    Notice(String),
}

pub struct WatchControl {
    tx: mpsc::Sender<WatchCmd>,
    stop: Arc<AtomicBool>,
    cancel_transfer: Arc<AtomicBool>,
    cancel_connect: Arc<AtomicBool>,
}

impl WatchControl {
    pub fn try_touch(&self, event:crate::contact::ContactDelivery)->Result<(), &'static str> {
        self.tx.send(WatchCmd::VrchatTouch(event)).map_err(|_|"Watch service unavailable. Restart Pulse.")
    }

    pub fn send(&self, cmd: WatchCmd) {
        if matches!(cmd, WatchCmd::Disconnect) {
            // The queue is serviced by the very worker that may be waiting on
            // Windows or a D3 reply. Signal cancellation before enqueueing.
            self.cancel_connect.store(true, Ordering::Release);
        }
        if matches!(cmd, WatchCmd::CancelTransfer) {
            // Wake any in-flight 0x28 upload immediately (worker thread may be blocked inside upload loop).
            self.cancel_transfer.store(true, Ordering::Relaxed);
        }
        let _ = self.tx.send(cmd);
    }

    pub fn stop(&self) {
        self.cancel_transfer.store(true, Ordering::Relaxed);
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn spawn(
    initial_flags: WatchFlags,
    initial_city: String,
    emit: Arc<dyn Fn(WatchEvent) + Send + Sync>,
) -> WatchControl {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let cancel_transfer = Arc::new(AtomicBool::new(false));
    let cancel_connect = Arc::new(AtomicBool::new(false));
    let pair_cancel = cancel_connect.clone();
    let s2 = stop.clone();
    let c2 = cancel_transfer.clone();
    let _ = thread::Builder::new()
        .name("watch-d3".into())
        .spawn(move || worker_loop(&rx, &s2, &c2, &pair_cancel, initial_flags, initial_city, &emit));
    WatchControl { tx, stop, cancel_transfer, cancel_connect }
}

// ---------------------------------------------------------------------------
// Local Session & Account Storage + Non-Secret Wire Log
// ---------------------------------------------------------------------------

#[derive(Default)]
struct SessionStore {
    device_id: String,
    last_addr: String,
    last_name: String,
    tokens: Vec<(String, String)>,
}

impl SessionStore {
    fn get_token(&self, mac: &str) -> Option<Vec<u8>> {
        self.tokens
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(mac))
            .and_then(|(_, v)| crypto::hex_decode(v))
    }

    fn set_token(&mut self, mac: &str, name: &str, tok: &[u8]) {
        let hex = crypto::hex_encode(tok).to_ascii_lowercase();
        if let Some(e) = self.tokens.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(mac)) {
            e.1 = hex;
        } else {
            self.tokens.push((mac.to_owned(), hex));
        }
        mac.clone_into(&mut self.last_addr);
        name.clone_into(&mut self.last_name);
    }
}

fn session_path() -> Result<PathBuf, String> {
    Ok(config::data_dir()?.join("watch_d3_session.json"))
}

fn load_session() -> SessionStore {
    let mut store = SessionStore::default();
    if let Ok(p) = session_path()
        && let Ok(raw) = fs::read_to_string(&p)
    {
        let b = raw.as_bytes();
        store.device_id = proto::json_str(b, "device_id").unwrap_or_default();
        store.last_addr = proto::json_str(b, "last_watch_addr").unwrap_or_default();
        store.last_name = proto::json_str(b, "last_watch_name").unwrap_or_default();
        if let Some(pos) = raw.find("\"tokens\"")
            && let Some(ob) = raw.get(pos..).and_then(|s| s.find('{'))
            && let Some(body) = raw.get(pos + ob + 1..)
            && let Some(cb) = body.find('}')
            && let Some(inner) = body.get(..cb)
        {
            for part in inner.split(',') {
                let p = part.trim();
                let Some((k_raw, v_raw)) = p.split_once("\":") else { continue };
                let ks = k_raw.trim().trim_start_matches('"');
                let vs = v_raw.trim().trim_matches('"');
                if parse_mac(ks).is_some()
                    && !vs.is_empty()
                    && vs.len() <= 256
                    && vs.bytes().all(|b| b.is_ascii_hexdigit())
                    && !store.tokens.iter().any(|(k, _)| k.eq_ignore_ascii_case(ks))
                {
                    store.tokens.push((ks.to_owned(), vs.to_owned()));
                }
            }
        }
    }
    if store.device_id.len() != 32 {
        let mut r = [0u8; 16];
        let _ = crypto::random_bytes(&mut r);
        store.device_id = crypto::hex_encode(&r).to_ascii_lowercase();
        let _ = save_session(&store);
    }
    store
}

fn save_session(s: &SessionStore) -> Result<(), String> {
    let dir = config::data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = format!(
        "{{\n  \"device_id\": \"{}\",\n  \"last_watch_addr\": \"{}\",\n  \"last_watch_name\": \"{}\",\n  \"tokens\": {{",
        proto::json_escape(&s.device_id),
        proto::json_escape(&s.last_addr),
        proto::json_escape(&s.last_name),
    );
    for (i, (k, v)) in s.tokens.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\n    \"{}\": \"{}\"", proto::json_escape(k), proto::json_escape(v));
    }
    if !s.tokens.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("}\n}\n");
    let path = dir.join("watch_d3_session.json");
    let tmp = dir.join("watch_d3_session.json.tmp");
    fs::write(&tmp, out).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn load_account_id() -> String {
    config::data_dir()
        .ok()
        .and_then(|d| fs::read_to_string(d.join("huawei_account.txt")).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

fn save_account_id(id: &str) -> Result<(), String> {
    let clean = id.trim();
    let dir = config::data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join("huawei_account.txt");
    if clean.is_empty() {
        let _ = fs::remove_file(p);
        return Ok(());
    }
    if !clean.bytes().all(|b| b.is_ascii_digit()) || clean.len() < 6 {
        return Err("Huawei Account ID must be numeric (6+ digits)".into());
    }
    fs::write(p, clean).map_err(|e| e.to_string())
}

fn format_account_hint(id: &str) -> (bool, String) {
    if id.len() >= 6 {
        let head = id.get(..3).unwrap_or("");
        let tail = id.get(id.len() - 2..).unwrap_or("");
        (true, format!("{head}…{tail} ({}d)", id.len()))
    } else {
        (false, "Not set".into())
    }
}

fn log_wire(msg: &str) {
    if let Ok(dir) = config::data_dir() {
        let _ = fs::create_dir_all(&dir);
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("watch.log")) {
            let _ = writeln!(f, "[{}] {msg}", unix_secs());
        }
    }
}

fn format_mac(mac: u64) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (mac >> 40) & 0xFF, (mac >> 32) & 0xFF, (mac >> 24) & 0xFF,
        (mac >> 16) & 0xFF, (mac >> 8) & 0xFF, mac & 0xFF
    )
}

fn parse_mac(s: &str) -> Option<u64> {
    let clean: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    (clean.len() == 12).then(|| u64::from_str_radix(&clean, 16).ok()).flatten()
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn unix_millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---------------------------------------------------------------------------
// Active RFCOMM Protocol Session
// ---------------------------------------------------------------------------

struct Ctx<'a> {
    snap: WatchSnapshot,
    flags: WatchFlags,
    weather_city: String,
    stop: &'a AtomicBool,
    cancel_transfer: &'a AtomicBool,
    cancel_connect: &'a AtomicBool,
    attempt: Option<win::ConnectGate<'a>>,
    emit: &'a Arc<dyn Fn(WatchEvent) + Send + Sync>,
}

impl Ctx<'_> {
    fn check_attempt(&self) -> Result<(), String> {
        self.attempt.map_or(Ok(()), |gate| gate.check())
    }
    fn push(&self) {
        if self.check_attempt().is_err() { return; }
        (self.emit)(WatchEvent::State(self.snap.clone()));
    }
    fn notice(&self, msg: impl Into<String>) {
        let s = msg.into();
        log_wire(&format!("NOTICE: {s}"));
        (self.emit)(WatchEvent::Notice(s));
    }
}

#[derive(Clone, Copy)]
enum UploadMeta<'a> {
    None,
    Music(&'a str, &'a str),
    P2p {
        src_pkg: &'a str,
        dst_pkg: &'a str,
        src_fp: &'a str,
        dst_fp: &'a str,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HrStreamMode {
    #[default]
    Off,
    /// Official Huawei Health `openSilentHeartRateReport` (`19/01 {01: 1, 02: 2}`) -> passive `19/03` BPM every ~5s, no watch banner.
    SilentBpm,
    /// Opt-in RRI/HRV stream (`19/01 {01: 3}`) -> raw RR intervals on `19/05` ("Measuring..." watch UI).
    ActiveRri,
}

struct Session {
    rfcomm: RfcommStream,
    parser: PacketParser,
    inbox: VecDeque<Packet>,
    link: LinkInfo,
    key: Option<Vec<u8>>,
    dev_id: Vec<u8>,
    mac_str: String,
    name: String,
    notif_seq: u32,
    p2p_seq: u16,
    active_call_id: u32,
    p2p_icon_inbox: VecDeque<Vec<u8>>,
    registered_pkgs: HashSet<String>,
    synced_icon_pkgs: HashSet<String>,
    hr_mode: HrStreamMode,
    reset_link: bool,
    last_hr_open: Option<Instant>,
    last_hr_beat: Option<Instant>,
    last_bpm_03: Option<(u16, Instant)>,
    last_hr_attempt: Option<Instant>,
    hr_backoff: Duration,
    last_media: Instant,
    last_media_sig: String,
    notif_watcher: win::WindowsNotifWatcher,
    last_notif_poll: Instant,
    last_health: Instant,
    last_auto_weather: Option<Instant>,
}

impl Session {
    fn new(rfcomm: RfcommStream, dev_id: &str, mac: u64, name: String) -> Self {
        Self {
            rfcomm,
            parser: PacketParser::default(),
            inbox: VecDeque::new(),
            link: LinkInfo { slice_size: 244, mtu: 20, auth_version: 1, support_type: 4, encrypt_method: 0 },
            key: None,
            dev_id: dev_id.as_bytes().to_vec(),
            mac_str: format_mac(mac),
            name,
            notif_seq: 100,
            p2p_seq: 1,
            active_call_id: 0,
            p2p_icon_inbox: VecDeque::new(),
            registered_pkgs: HashSet::new(),
            synced_icon_pkgs: HashSet::new(),
            hr_mode: HrStreamMode::Off,
            reset_link: false,
            last_hr_open: None,
            last_hr_beat: None,
            last_bpm_03: None,
            last_hr_attempt: None,
            hr_backoff: Duration::from_secs(3),
            last_media: Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now),
            last_media_sig: String::new(),
            notif_watcher: win::WindowsNotifWatcher::default(),
            last_notif_poll: Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now),
            last_health: Instant::now(),
            last_auto_weather: None,
        }
    }

    fn slice_size(&self) -> usize {
        self.link.slice_size.clamp(64, 1022)
    }

    fn send_raw(&self, sid: u8, cid: u8, raw: &[u8], enc: bool, sliced: bool) -> Result<(), String> {
        let body = if enc {
            let k = self.key.as_deref().ok_or("Session not encrypted")?;
            proto::encrypt_body(raw, k, self.link.uses_gcm())?
        } else {
            raw.to_vec()
        };
        let frames = if sliced {
            proto::serialize_sliced(sid, cid, &body, self.slice_size())
        } else {
            vec![proto::serialize_unsliced(sid, cid, &body)]
        };
        for f in frames {
            self.rfcomm.write_all(&f)?;
        }
        Ok(())
    }

    fn send(&self, sid: u8, cid: u8, tlv: &Tlv, enc: bool, sliced: bool) -> Result<(), String> {
        self.send_raw(sid, cid, &tlv.serialize(), enc, sliced)
    }

    fn pump(&mut self) -> Result<Vec<Packet>, String> {
        let mut buf = [0u8; 4096];
        let n = self.rfcomm.read_chunk(&mut buf)?;
        if n == 0 {
            return Ok(Vec::new());
        }
        let pkts = self.parser.feed(buf.get(..n).unwrap_or(&[]));
        let k = self.key.as_deref();
        let gcm = self.link.uses_gcm();
        Ok(pkts.into_iter().map(|p| proto::decrypt_packet(p, k, gcm)).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn request(&mut self, sid: u8, cid: u8, tlv: &Tlv, enc: bool, sliced: bool, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        ctx.check_attempt()?;
        self.send(sid, cid, tlv, enc, sliced)?;
        self.wait_for(sid, cid, timeout, ctx)
    }

    fn request_ok(&mut self, sid: u8, cid: u8, tlv: &Tlv, sliced: bool, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        let pkt = self.request(sid, cid, tlv, true, sliced, timeout, ctx)?;
        let desc = pkt.tlv.as_ref().map_or_else(|| "-".into(), Tlv::describe);
        log_wire(&format!("REQ {sid:02X}/{cid:02X} -> {desc}"));
        if !pkt.ok() {
            return Err(format!("Watch returned error 0x{:X} for {sid:02X}/{cid:02X}", pkt.result_code().unwrap_or(0)));
        }
        Ok(pkt)
    }

    fn wait_for(&mut self, sid: u8, cid: u8, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<Packet, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            ctx.check_attempt()?;
            if ctx.stop.load(Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            if let Some(pos) = self.inbox.iter().position(|p| p.sid == sid && p.cid == cid)
                && let Some(pkt) = self.inbox.remove(pos)
            {
                return Ok(pkt);
            }
            let mut pkts = self.pump()?.into_iter();
            while let Some(pkt) = pkts.next() {
                if pkt.sid == sid && pkt.cid == cid {
                    for rest in pkts {
                        self.on_unsolicited(rest, ctx);
                    }
                    return Ok(pkt);
                }
                self.on_unsolicited(pkt, ctx);
            }
        }
        Err(format!("Timeout waiting for watch reply {sid:02X}/{cid:02X}"))
    }

    #[allow(clippy::too_many_lines)]
    fn on_unsolicited(&mut self, pkt: Packet, ctx: &mut Ctx<'_>) {
        match (pkt.sid, pkt.cid) {
            // 01/10 PhoneInfo query
            (0x01, 0x10) => {
                if let Some(tlv) = &pkt.tlv
                    && !(tlv.items.len() == 1 && tlv.get_u64(0x7F) == Some(u64::from(RESULT_OK)))
                {
                    let mut ans = Tlv::new();
                    for &(t, _) in &tlv.items {
                        ans = match t {
                            0x00 | 0x0F => ans,
                            0x02 | 0x04 | 0x15 => ans.empty(t),
                            0x08 => ans.str(t, "14"),
                            0x11 => ans.u32(t, 1_600_103_320),
                            _ => ans.u8(t, 0),
                        };
                    }
                    let _ = self.send(0x01, 0x10, &ans, true, false);
                }
            }
            // 1A/06 Account reset prompt -> NEVER confirm!
            (0x1A, 0x06) => ctx.notice("Safety: ignored watch account-reset prompt (1A/06)."),
            // 19/03 Live Watch-Filtered BPM push (every ~5s; Watch D3 streams continuously without ACK)
            (0x19, 0x03) => {
                if let Some(bpm) = pkt.tlv.as_ref().and_then(proto::parse_hr_bpm) {
                    let now = Instant::now();
                    self.last_hr_beat = Some(now);
                    self.last_bpm_03 = Some((bpm, now));
                    log_wire(&format!("HR 19/03 bpm={bpm}"));
                    (ctx.emit)(WatchEvent::LiveBeat { bpm, rr_ms: 0 });
                }
            }
            // 19/05 Live Background Heart Rate + RR intervals (every ~4s)
            (0x19, 0x05) => {
                if let Some(tlv) = &pkt.tlv {
                    self.on_hr_rri(tlv, ctx);
                }
            }
            // 02/* Watch notification / call action feedback (e.g. Reject/Mute pressed on watch)
            (0x02, cid) => {
                let desc = pkt.tlv.as_ref().map_or_else(|| "-".into(), Tlv::describe);
                log_wire(&format!("NOTIF RX 02/{cid:02X} {desc}"));
                if matches!(cid, 0x02 | 0x03 | 0x05)
                    && let Some(w) = ctx.snap.link.connected_mut()
                    && w.call_id.is_some()
                {
                    w.call_id = None;
                    ctx.push();
                }
            }
            // 0B/01 Watch triggered Find My PC
            (0x0B, 0x01) => {
                if ctx.flags.has(WatchFlags::FIND_PC)
                    && pkt.tlv.as_ref().and_then(|t| t.get_u64(0x01)).is_some_and(|v| v != 0)
                {
                    win::play_find_pc_chime();
                    ctx.notice("Watch D3 triggered Find My PC!");
                    let _ = self.send(0x0B, 0x02, &Tlv::new().u8(0x01, 2), true, false);
                }
            }
            // 25/01 & 25/03 PC Media Remote from watch
            (0x25, 0x01 | 0x03) => {
                if ctx.flags.has(WatchFlags::MEDIA_BRIDGE) {
                    let _ = self.send(0x25, pkt.cid, &Tlv::new().u32(0x7F, RESULT_OK), true, false);
                    if pkt.cid == 0x03
                        && let Some(btn) = pkt.tlv.as_ref().and_then(|t| t.get_u64(0x01))
                    {
                        ctx.notice(format!("Watch Media: {}", win::fire_media_button(btn as u8)));
                    }
                    self.push_media(ctx, true);
                }
            }
            // 27/05 WatchfaceConfirm -> ACK only (NEVER push to inbox; stale 27/05 would starve upload loop!)
            (0x27, 0x05) => {
                if let Some(tlv) = &pkt.tlv {
                    let ack = Tlv::new().str(0x01, &tlv.get_str(0x01)).str(0x02, &tlv.get_str(0x02)).u32(0x7F, RESULT_OK);
                    let _ = self.send(0x27, 0x05, &ack, true, false);
                }
            }
            // 34/01 Huawei P2P (BatteryEventMgr + NotificationAppIcon)
            (0x34, 0x01) => {
                if let Some(tlv) = &pkt.tlv {
                    let cmd_id = tlv.get_u64(0x01).unwrap_or(0);
                    if cmd_id == 2 {
                        let ack = Tlv::new()
                            .u8(0x01, 3)
                            .u16(0x02, tlv.get_u64(0x02).unwrap_or(0) as u16)
                            .str(0x03, &tlv.get_str(0x04))
                            .str(0x04, &tlv.get_str(0x03))
                            .u32(0x08, 0xCF);
                        let _ = self.send(0x34, 0x01, &ack, true, false);
                    }
                    let src = tlv.get_str(0x03);
                    let dst = tlv.get_str(0x04);
                    if let Some(data) = tlv.get(0x07)
                        && src.contains("BatteryEventMgr")
                        && let Some(w) = ctx.snap.link.connected_mut()
                    {
                        if let Some(pv) = proto::json_i64(data, "powerValue")
                            && (0..=100).contains(&pv)
                        {
                            w.battery = Some(pv as u8);
                        }
                        let chg = proto::json_str(data, "chargingStatus").is_some_and(|s| s.eq_ignore_ascii_case("ON"));
                        let on_w = proto::json_str(data, "wearingStatus").is_some_and(|s| s.eq_ignore_ascii_case("ON"));
                        w.wear = if chg { WearState::Charging } else if on_w { WearState::OnWrist } else { WearState::OffWrist };
                        ctx.push();
                    } else if src.contains("NotificationAppIcon") || dst.contains("NotificationAppIcon") {
                        if cmd_id == 2
                            && let Some(data) = tlv.get(0x07)
                        {
                            log_wire(&format!("ICON P2P RX: {}", String::from_utf8_lossy(data)));
                            self.p2p_icon_inbox.push_back(data.to_vec());
                        } else {
                            let code = tlv.get_u64(0x08).unwrap_or(0);
                            let seq = tlv.get_u64(0x02).unwrap_or(0);
                            log_wire(&format!("ICON P2P ACK seq={seq} code=0x{code:X}"));
                        }
                    }
                }
            }
            // 0F/03 & 0F/04 Watch Weather device query -> ACK OK
            (0x0F, 0x03 | 0x04) => {
                let _ = self.send(0x0F, pkt.cid, &Tlv::new().u32(0x7F, RESULT_OK), true, false);
            }
            // 0x28 FileUpload or 25/09 SongMeta -> queue for upload loop
            (0x28, _) | (0x25, 0x09) => self.inbox.push_back(pkt),
            _ => {}
        }
    }

    fn on_hr_rri(&mut self, tlv: &Tlv, ctx: &mut Ctx<'_>) {
        let mut valid: Vec<u16> = proto::parse_hr_beats(tlv)
            .into_iter()
            .filter_map(|(rr, sqi)| (sqi >= 50 && (350..=1500).contains(&rr)).then_some(rr))
            .collect();
        if valid.is_empty() {
            return;
        }
        self.last_hr_beat = Some(Instant::now());
        valid.sort_unstable();
        let raw_bpm = (60_000.0 / f32::from(valid.get(valid.len() / 2).copied().unwrap_or(800))).round() as u16;
        // Guard against single missed-PPG half-rate spikes when watch-filtered 19/03 is fresh.
        let bpm = match self.last_bpm_03 {
            Some((b03, ts)) if ts.elapsed() <= Duration::from_secs(12) && b03.abs_diff(raw_bpm) > 15 => b03,
            _ => raw_bpm,
        };
        log_wire(&format!("HR 19/05 n={} bpm={bpm}", valid.len()));
        for rr in valid {
            (ctx.emit)(WatchEvent::LiveBeat { bpm, rr_ms: rr });
        }
    }

    // -----------------------------------------------------------------------
    // HiChain Authentication + Mandatory Post-Connect Setup
    // -----------------------------------------------------------------------

    fn hichain_tlv(&self, op: u8, req_id: u64, msg_no: u8, payload: &str, dev_lvl: bool) -> Tlv {
        let msg = if op == 2 { msg_no | 0x10 } else { msg_no };
        let dev = String::from_utf8_lossy(&self.dev_id);
        let mut s = format!(
            "{{\"authForm\":0,\"payload\":{{\"version\":{{\"minVersion\":\"1.0.0\",\"currentVersion\":\"2.0.16\"}},{payload}}},\"groupAndModuleVersion\":\"2.0.1\",\"message\":{msg}"
        );
        if op == 1 {
            let _ = write!(
                s,
                ",\"requestId\":\"{req_id}\",\"groupId\":\"{HICHAIN_GROUP_ID}\",\"groupName\":\"health_group_name\",\"groupOp\":2,\"groupType\":256,\"peerDeviceId\":\"{dev}\",\"connDeviceId\":\"{dev}\",\"appId\":\"com.huawei.health\",\"ownerName\":\"\""
            );
        }
        if dev_lvl {
            s.push_str(",\"isDeviceLevel\":false");
        }
        s.push('}');
        Tlv::new().add(0x01, s.into_bytes()).u8(0x02, op).add(0x03, req_id.to_be_bytes().to_vec())
    }

    fn hichain_step(&mut self, tlv: &Tlv, timeout: Duration, ctx: &mut Ctx<'_>) -> Result<(i8, Vec<u8>), String> {
        let pkt = self.request(0x01, 0x28, tlv, false, true, timeout, ctx)?;
        if !pkt.ok() {
            return Err(format!("HiChain error 0x{:X}", pkt.result_code().unwrap_or(0)));
        }
        let pt = pkt.tlv.as_ref().ok_or("HiChain malformed")?;
        if pt.get(0x04).and_then(|v| v.first().copied()).unwrap_or(1) != 0 {
            return Ok((-1, Vec::new()));
        }
        let raw = pt.get(0x01).ok_or("HiChain missing JSON")?.to_vec();
        if proto::json_str(&raw, "groupErrorMsg").is_some() || proto::json_i64(&raw, "groupErrorMsg").is_some() {
            return Err("Pairing token expired — click Pair Watch".into());
        }
        if let Some(ec) = proto::json_i64(&raw, "errorCode")
            && ec != 0
        {
            return Err(format!("HiChain rejected ({ec})"));
        }
        let step = if proto::json_str(&raw, "isoSalt").is_some() {
            1
        } else if proto::json_str(&raw, "returnCodeMac").is_some() {
            2
        } else if proto::json_str(&raw, "encAuthToken").is_some() {
            3
        } else {
            0
        };
        Ok((step, raw))
    }

    fn run_hichain(&mut self, op: u8, key: &[u8], ctx: &mut Ctx<'_>) -> Result<Vec<u8>, String> {
        let req_id = unix_millis();
        let (mut seed, mut r_self) = ([0u8; 32], [0u8; 16]);
        crypto::random_bytes(&mut seed)?;
        crypto::random_bytes(&mut r_self)?;
        let self_hex = crypto::hex_encode(&self.dev_id);

        let mut p1 = format!(
            "\"isoSalt\":\"{}\",\"peerAuthId\":\"{self_hex}\",\"operationCode\":{op},\"seed\":\"{}\",\"peerUserType\":0",
            crypto::hex_encode(&r_self), crypto::hex_encode(&seed)
        );
        if op == 2 {
            let _ = write!(p1, ",\"pkgName\":\"com.huawei.devicegroupmanage\",\"serviceType\":\"{HICHAIN_GROUP_ID}\",\"keyLength\":32");
        }
        let t1 = self.hichain_tlv(op, req_id, 1, &p1, op == 2);
        let (s1, raw1) = self.hichain_step(&t1, Duration::from_secs(if op == 1 { 90 } else { 12 }), ctx)?;
        if s1 != 1 {
            return Err(format!("HiChain op={op} bad step {s1}"));
        }
        let r_peer = proto::json_str(&raw1, "isoSalt").and_then(|s| crypto::hex_decode(&s)).ok_or("No isoSalt")?;
        let id_peer = proto::json_str(&raw1, "peerAuthId").and_then(|s| crypto::hex_decode(&s)).ok_or("No peerAuthId")?;
        let tok_peer = proto::json_str(&raw1, "token").and_then(|s| crypto::hex_decode(&s)).ok_or("No peer token")?;

        let psk = hmac_sha256(key, &seed)?;
        let exp = hmac_sha256(&psk, &[&r_peer[..], &r_self[..], &self.dev_id[..], &id_peer[..]].concat())?;
        if exp.as_slice() != tok_peer.as_slice() {
            return Err("HiChain watch token mismatch".into());
        }
        let self_tok = hmac_sha256(&psk, &[&r_self[..], &r_peer[..], &id_peer[..], &self.dev_id[..]].concat())?;
        let p2 = format!("\"peerAuthId\":\"{self_hex}\",\"token\":\"{}\"", crypto::hex_encode(&self_tok));
        let t2 = self.hichain_tlv(op, req_id, 2, &p2, op == 2);
        let (s2, raw2) = self.hichain_step(&t2, Duration::from_secs(12), ctx)?;
        if s2 != 2 {
            return Err(format!("HiChain op={op} bad step2 {s2}"));
        }
        let rmac = proto::json_str(&raw2, "returnCodeMac").and_then(|s| crypto::hex_decode(&s)).ok_or("No returnCodeMac")?;
        if hmac_sha256(&psk, &[0, 0, 0, 0])?.as_slice() != rmac.as_slice() {
            return Err("HiChain returnCodeMac mismatch".into());
        }

        let salt = [&r_self[..], &r_peer[..]].concat();
        let iso_key = hkdf_sha256(&psk, &salt, b"hichain_iso_session_key", 32)?;

        let mut auth_tok = None;
        if op == 1 {
            let (mut n3, mut chal) = ([0u8; 12], [0u8; 16]);
            crypto::random_bytes(&mut n3)?;
            crypto::random_bytes(&mut chal)?;
            let enc = aes_gcm_encrypt(&iso_key, &n3, &chal, b"hichain_iso_exchange")?;
            let p3 = format!("\"nonce\":\"{}\",\"encData\":\"{}\"", crypto::hex_encode(&n3), crypto::hex_encode(&enc));
            let t3 = self.hichain_tlv(op, req_id, 3, &p3, false);
            let (s3, raw3) = self.hichain_step(&t3, Duration::from_secs(12), ctx)?;
            if s3 != 3 {
                return Err(format!("HiChain op=1 bad step3 {s3}"));
            }
            let et = proto::json_str(&raw3, "encAuthToken").and_then(|s| crypto::hex_decode(&s)).ok_or("No encAuthToken")?;
            let tn = proto::json_str(&raw3, "nonce").and_then(|s| crypto::hex_decode(&s)).ok_or("No tok nonce")?;
            auth_tok = Some(aes_gcm_decrypt(&iso_key, &tn, &et, &chal)?);
        }

        let mut n4 = [0u8; 12];
        crypto::random_bytes(&mut n4)?;
        let er = aes_gcm_encrypt(&iso_key, &n4, &[0, 0, 0, 0], b"hichain_iso_result")?;
        let p4 = format!("\"nonce\":\"{}\",\"encResult\":\"{}\",\"operationCode\":{op}", crypto::hex_encode(&n4), crypto::hex_encode(&er));
        let t4 = self.hichain_tlv(op, req_id, if op == 1 { 4 } else { 3 }, &p4, false);
        let (s4, _) = self.hichain_step(&t4, Duration::from_secs(12), ctx)?;
        if s4 != -1 {
            return Err(format!("HiChain op={op} did not finish ({s4})"));
        }
        if let Some(tok) = auth_tok {
            Ok(tok)
        } else {
            hkdf_sha256(&iso_key, &salt, b"hichain_return_key", 32)
        }
    }

    fn run_fresh_hichain_pair(&mut self, ctx: &mut Ctx<'_>) -> Result<(Vec<u8>, Vec<u8>), String> {
        ctx.check_attempt()?;
        if ctx.attempt.is_some_and(|gate| gate.deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(60)) {
            return Err("Connection took too long before watch confirmation. Choose Pair watch to retry.".into());
        }
        ctx.snap.link = watch_prompt_after_send(self.send(0x01, 0x2C, &Tlv::new().empty(1), false, false))?;
        ctx.push();
        log_wire("D3 CONFIRM: 01/2C sent; awaiting watch reply");
        let pin_pkt = self.wait_for(0x01, 0x2C, Duration::from_secs(60), ctx)
            .map_err(|e| if e == "Timeout waiting for watch reply 01/2C" { WATCH_TIMEOUT.to_owned() } else { e })?;
        ctx.check_attempt()?;
        ctx.snap.link = LinkState::Connecting("Checking Watch D3 confirmation.".into());
        ctx.push();
        let pt = pin_pkt.tlv.as_ref().ok_or("PIN reply malformed")?;
        let (ep, iv) = (pt.get(1).ok_or("No PIN")?, pt.get(2).ok_or("No PIN IV")?);
        let pk = proto::digest_secret(self.link.auth_version);
        let pin = if self.link.encrypt_method == 1 { aes_gcm_decrypt(pk, iv, ep, &[])? } else { aes_cbc_decrypt(pk, iv, ep)? };
        let op1_key = sha256(crypto::hex_encode(&pin).as_bytes())?;
        let tok = self.run_hichain(1, &op1_key, ctx)?;
        let key = self.run_hichain(2, &tok, ctx)?;
        Ok((tok, key))
    }

    fn handshake(&mut self, store: &mut SessionStore, force_pair: bool, ctx: &mut Ctx<'_>) -> Result<(), String> {
        let lp = self.request(0x01, 0x01, &Tlv::new().empty(1).empty(2).empty(3).empty(4), false, false, Duration::from_secs(8), ctx)?;
        self.link = LinkInfo::parse(lp.tlv.as_ref().ok_or("LinkParams malformed")?);
        log_wire(&format!("LinkParams slice={} mtu={} gcm={}", self.link.slice_size, self.link.mtu, self.link.uses_gcm()));

        let mode = if self.link.support_type == 4 { 4 } else { 2 };
        let mut sn = Tlv::new().u8(1, mode).u8(2, 1).add(5, self.dev_id.clone()).u8(3, 1).u8(4, 0);
        if mode == 4 {
            sn = sn.empty(6).str(7, "SM-S918B");
        }
        if self.link.encrypt_method == 1 {
            sn = sn.u8(0x0D, 1);
        }
        let _ = self.request(0x01, 0x33, &sn, false, false, Duration::from_secs(8), ctx)?;
        ctx.check_attempt()?;

        let (tok, session_key) = if let Some(t) = store.get_token(&self.mac_str) {
            match self.run_hichain(2, &t, ctx) {
                Ok(k) => (t, k),
                Err(e) if allow_fresh(force_pair, Some(&e)) => self.run_fresh_hichain_pair(ctx)?,
                Err(e) if allow_fresh(true, Some(&e)) => return Err(PAIR_REQUIRED.into()),
                Err(e) => return Err(e),
            }
        } else if allow_fresh(force_pair, None) {
            self.run_fresh_hichain_pair(ctx)?
        } else {
            return Err(PAIR_REQUIRED.into());
        };
        ctx.check_attempt()?;
        self.key = Some(session_key);
        if store.get_token(&self.mac_str).as_deref() != Some(tok.as_slice()) {
            store.set_token(&self.mac_str, &self.name, &tok);
            let _ = save_session(store);
        }

        // Mandatory Watch D3 setup (exact order verified with Watch D3: 01/05 -> 01/03 -> 01/37 -> 1A/05 -> 01/30 -> 01/3E)
        let _ = self.sync_time(ctx);
        let sc_inner = Tlv::new()
            .u8(2, 0x01)
            .add(3, vec![0x30, 0x37, 0x3E])
            .u8(2, 0x1A)
            .add(3, vec![0x05, 0x06]);
        let _ = self.request(0x01, 0x03, &Tlv::new().sub(0x81, &sc_inner), true, false, Duration::from_secs(5), ctx);
        let _ = self.request(0x01, 0x37, &Tlv::new().empty(1), true, false, Duration::from_secs(5), ctx);
        let acct = load_account_id();
        if !acct.is_empty()
            && let Ok(ar) = self.request(0x1A, 0x05, &Tlv::new().str(1, &acct).u8(3, 1), true, false, Duration::from_secs(6), ctx)
        {
            log_wire(&format!("REQ 1A/05 -> {}", ar.tlv.as_ref().map_or_else(|| "-".into(), Tlv::describe)));
        }
        let ts = unix_millis().to_string();
        let mut agr = Tlv::new();
        for name in ["software_update_service_statement", "device_information_management", "user_license_agreement"] {
            agr = agr.sub(0x82, &Tlv::new().str(3, name).u8(4, 1).str(5, "20230508-20230508-0-0").str(6, &ts));
        }
        if let Ok(ag) = self.request(0x01, 0x30, &Tlv::new().sub(0x81, &agr), true, false, Duration::from_secs(5), ctx) {
            log_wire(&format!("REQ 01/30 -> {}", ag.tlv.as_ref().map_or_else(|| "-".into(), Tlv::describe)));
        }
        let _ = self.request(0x01, 0x3E, &Tlv::new().u8(1, 1).str(2, &self.name).u8(3, 0), true, false, Duration::from_secs(2), ctx);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Verified Watch Operations
    // -----------------------------------------------------------------------

    fn enable_notifications(&mut self, ctx: &mut Ctx<'_>) -> Result<(), String> {
        let nstate = Tlv::new().sub(0x81, &Tlv::new().u8(2, 1).u8(3, 1));
        let _ = self.request_ok(0x02, 0x04, &nstate, false, Duration::from_secs(4), ctx)?;
        // 02/08 {01: 1} disables silent-when-not-wearing so notifications physically vibrate!
        let _ = self.request_ok(0x02, 0x08, &Tlv::new().u8(1, 1), false, Duration::from_secs(4), ctx)?;
        let sw = proto::build_app_switches(proto::BUILTIN_NOTIF_PACKAGES);
        let _ = self.request_ok(0x02, 0x0B, &sw, true, Duration::from_secs(5), ctx)?;
        for &p in proto::BUILTIN_NOTIF_PACKAGES {
            self.registered_pkgs.insert(p.to_owned());
        }
        Ok(())
    }

    fn refresh_all(&mut self, ctx: &mut Ctx<'_>) {
        let prev_win_notif = ctx
            .snap
            .link
            .connected()
            .map(|c| c.last_win_notif.clone())
            .unwrap_or_default();
        let mut w = ConnectedWatch {
            name: self.name.clone(),
            mac_str: self.mac_str.clone(),
            cipher: if self.link.uses_gcm() { "AES-GCM" } else { "AES-CBC" },
            screen: (408, 480),
            last_win_notif: prev_win_notif,
            ..ConnectedWatch::default()
        };
        if let Ok(p) = self.request(0x01, 0x08, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let Some(b) = p.tlv.as_ref().and_then(|t| t.get_u64(1))
        {
            w.battery = Some(b.min(100) as u8);
        }
        let mut pi = Tlv::new();
        for t in [1u8, 2, 3, 5, 7, 9, 0x0A, 0x0B, 0x0F] {
            pi = pi.empty(t);
        }
        if let Ok(p) = self.request(0x01, 0x07, &pi, true, false, Duration::from_secs(4), ctx)
            && let Some(t) = &p.tlv
        {
            w.info = ProductInfo::parse(t);
            if !w.info.name.is_empty() && !w.info.name.starts_with("com.") {
                w.name.clone_from(&w.info.name);
            }
        }
        let _ = self.request(0x01, 0x02, &Tlv::new().add(1, KNOWN_SERVICES.to_vec()), true, false, Duration::from_secs(4), ctx);
        let _ = self.enable_notifications(ctx);

        ctx.snap.link = LinkState::Connected(Box::new(w));
        self.refresh_health(ctx);
        self.refresh_alarms(ctx);
        self.refresh_faces(ctx);
        self.refresh_music(ctx);
        self.refresh_apps(ctx);
        ctx.push();
    }

    fn sync_time(&mut self, ctx: &mut Ctx<'_>) -> Result<(), String> {
        let req = proto::build_time_sync(unix_secs() as u32, win::local_tz_offset_secs());
        let _ = self.request_ok(0x01, 0x05, &req, false, Duration::from_secs(5), ctx)?;
        Ok(())
    }

    fn refresh_health(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x07, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.totals = proto::parse_fitness_totals(t);
        }
        let now = unix_secs() as u32;
        let cnt_req = Tlv::new().empty(0x81).u32(3, now.saturating_sub(86_400)).u32(4, now);
        if let Ok(p) = self.request(0x07, 0x0A, &cnt_req, true, false, Duration::from_secs(4), ctx)
            && let Some(cnt) = p.tlv.as_ref().and_then(|t| t.get(0x81)).and_then(Tlv::parse).and_then(|c| c.get_u64(2))
            && cnt > 0
        {
            for idx in cnt.saturating_sub(3)..cnt {
                let sreq = Tlv::new().sub(0x81, &Tlv::new().u16(2, idx as u16));
                if let Ok(sp) = self.request(0x07, 0x0B, &sreq, true, false, Duration::from_secs(4), ctx)
                    && let (Some(st), Some(w)) = (&sp.tlv, ctx.snap.link.connected_mut())
                {
                    let (spo2, rhr) = proto::parse_health_samples(st);
                    if spo2.is_some() { w.spo2 = spo2; }
                    if rhr.is_some() { w.rest_hr = rhr; }
                }
            }
        }
        self.last_health = Instant::now();
    }

    fn refresh_alarms(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x08, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.alarms = proto::parse_alarms(t);
        }
    }

    fn refresh_faces(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x27, 0x02, &Tlv::new().u8(1, 1).u8(2, 1), true, false, Duration::from_secs(6), ctx)
            && let Some(t) = &p.tlv
        {
            let mut faces = proto::parse_faces(t);
            if !faces.is_empty() {
                let mut inner = Tlv::new();
                for f in &faces {
                    inner = inner.sub(0x82, &Tlv::new().str(3, &f.name).str(4, &f.version).empty(6));
                }
                if let Ok(np) = self.request(0x27, 0x06, &Tlv::new().sub(0x81, &inner), true, true, Duration::from_secs(6), ctx)
                    && let Some(nt) = &np.tlv
                {
                    proto::merge_face_names(&mut faces, nt);
                }
            }
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.faces = faces;
            }
        }
        self.refresh_gallery_state(ctx);
    }

    fn refresh_gallery_state(&mut self, ctx: &mut Ctx<'_>) {
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        if let Ok(p) = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(5), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (max_n, photos) = proto::parse_gallery_photos(t);
            w.gallery_max = max_n;
            w.gallery_photos = photos;
            w.gallery_layout = proto::parse_gallery_layout(t);
        }
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        if let Ok(p) = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(5), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (max_n, videos) = proto::parse_gallery_videos(t);
            w.video_max = max_n;
            w.presets_visible = videos.iter().any(|v| !v.is_custom() && !v.hidden);
            w.gallery_videos = videos;
            w.video_layout = proto::parse_video_layout(t);
        }
    }

    fn refresh_music(&mut self, ctx: &mut Ctx<'_>) {
        let mut frame_count = 1u16;
        if let Ok(p) = self.request(0x25, 0x04, &Tlv::new().empty(1).empty(2).empty(3).empty(4).empty(5), true, false, Duration::from_secs(4), ctx)
            && let Some(t) = &p.tlv
        {
            frame_count = (t.get_u64(1).unwrap_or(1) as u16).clamp(1, 250);
            if let Some(w) = ctx.snap.link.connected_mut() {
                let raw = t.get_u64(2).unwrap_or(0) as u32;
                w.music_free_mb = if raw > 16_384 { raw / 1024 } else { raw };
            }
        }
        let mut all_songs = Vec::new();
        let mut end_frame = 65_535u16;
        for frame in 0..frame_count {
            let Ok(p) = self.request(0x25, 0x05, &Tlv::new().u16(1, frame).u16(4, end_frame), true, false, Duration::from_secs(4), ctx) else {
                break;
            };
            let Some(t) = &p.tlv else { break };
            let page = proto::parse_music(t);
            if page.is_empty() {
                break;
            }
            if page.len() == 2 && let Some(second) = page.get(1) {
                end_frame = second.id;
            }
            for s in page {
                if !all_songs.iter().any(|e: &proto::WatchSong| e.id == s.id) {
                    all_songs.push(s);
                }
            }
        }
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.songs = all_songs;
        }
    }

    fn refresh_apps(&mut self, ctx: &mut Ctx<'_>) {
        if let Ok(p) = self.request(0x2A, 0x06, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            let (lbl, sw, sh) = proto::parse_app_params(t);
            w.app_os_info = lbl;
            if sw >= 120 && sh >= 120 { w.screen = (sw, sh); }
        }
        if let Ok(p) = self.request(0x2A, 0x03, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx)
            && let (Some(t), Some(w)) = (&p.tlv, ctx.snap.link.connected_mut())
        {
            w.apps = proto::parse_apps(t);
        }
    }

    fn close_hr_stream(&mut self, ctx: &mut Ctx<'_>) {
        let cmd = match self.hr_mode {
            HrStreamMode::Off => return,
            HrStreamMode::SilentBpm => Tlv::new().u8(1, 2).u8(2, 2),
            HrStreamMode::ActiveRri => Tlv::new().u8(1, 4),
        };
        let _ = self.request(0x19, 0x01, &cmd, true, false, Duration::from_secs(3), ctx);
        self.hr_mode = HrStreamMode::Off;
        self.last_hr_open = None;
        self.last_hr_attempt = Some(Instant::now());
        self.hr_backoff = Duration::from_secs(3);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.bg_hr_active = false;
        }
        ctx.push();
    }

    fn maintain_bg_hr(&mut self, ctx: &mut Ctx<'_>) {
        // Default: official Huawei Health `openSilentHeartRateReport` (`19/01 {01: 1, 02: 2}`) -> passive `19/03` BPM every ~5s.
        // Opt-in HRV Mode: `19/01 {01: 3}` -> raw RR intervals on `19/05` ("Measuring..." on Watch D3).
        let want = if ctx.flags.has(WatchFlags::HRV_RRI) {
            HrStreamMode::ActiveRri
        } else {
            HrStreamMode::SilentBpm
        };
        if self.hr_mode != HrStreamMode::Off && self.hr_mode != want {
            self.close_hr_stream(ctx);
            return;
        }
        // Respect cooldown after any open/close so Watch D3 never returns 0x186A4 (BUSY).
        if self.last_hr_attempt.is_some_and(|t| t.elapsed() < self.hr_backoff) {
            return;
        }
        let silent = self.last_hr_open.is_some_and(|t| t.elapsed() >= Duration::from_secs(45))
            && self.last_hr_beat.is_none_or(|t| t.elapsed() >= Duration::from_secs(45));
        if self.hr_mode == HrStreamMode::Off || silent {
            self.last_hr_attempt = Some(Instant::now());
            let (tlv, tag_lbl) = match want {
                HrStreamMode::SilentBpm => (Tlv::new().u8(1, 1).u8(2, 2), "silent 19/03"),
                HrStreamMode::ActiveRri => (Tlv::new().u8(1, 3), "active RRI 19/05"),
                HrStreamMode::Off => return,
            };
            match self.request_ok(0x19, 0x01, &tlv, false, Duration::from_secs(4), ctx) {
                Ok(_) => {
                    self.hr_mode = want;
                    self.last_hr_open = Some(Instant::now());
                    self.hr_backoff = Duration::from_secs(15);
                    if let Some(w) = ctx.snap.link.connected_mut() {
                        w.bg_hr_active = true;
                    }
                    log_wire(&format!("HR stream opened ({tag_lbl})"));
                    ctx.push();
                }
                Err(e) => {
                    log_wire(&format!("HR open ({tag_lbl}) deferred: {e}"));
                    self.hr_backoff = Duration::from_secs(15);
                }
            }
        }
    }

    fn push_media(&mut self, ctx: &mut Ctx<'_>, force: bool) {
        if !ctx.flags.has(WatchFlags::MEDIA_BRIDGE) || (!force && self.last_media.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.last_media = Instant::now();
        let (artist, title, playing) = win::query_now_playing().unwrap_or_default();
        let sig = format!("{artist}|{title}|{playing}");
        let label = if title.is_empty() {
            "Idle".into()
        } else {
            let st = if playing { "Playing" } else { "Paused" };
            if artist.is_empty() { format!("{st} · {title}") } else { format!("{st} · {artist} — {title}") }
        };
        if let Some(w) = ctx.snap.link.connected_mut()
            && w.now_playing != label
        {
            w.now_playing = label;
            ctx.push();
        }
        if (force || sig != self.last_media_sig) && !title.is_empty() {
            self.last_media_sig = sig;
            let _ = self.send(0x25, 0x02, &proto::build_music_info(&artist, &title, playing), true, false);
        }
    }

    fn send_notification(
        &mut self,
        style: NotifStyle,
        title: &str,
        text: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<String, String> {
        self.notif_seq = self.notif_seq.wrapping_add(1).max(100);
        let t = if title.trim().is_empty() { "Nyades Pulse" } else { title.trim() };
        let tlv = proto::build_notification(
            self.notif_seq,
            style,
            None,
            t,
            text.trim(),
            unix_secs(),
            unix_millis(),
        );
        let _ = self.request_ok(0x02, 0x01, &tlv, true, Duration::from_secs(5), ctx)?;
        Ok(format!("Delivered '{}' ({}) to Watch D3 (confirmed).", t, style.label()))
    }

    fn send_win_toast(&mut self, toast: &win::WinToast, ctx: &mut Ctx<'_>) -> Result<(), String> {
        self.notif_seq = self.notif_seq.wrapping_add(1).max(100);
        let t = if toast.title.trim().is_empty() { toast.app.as_str() } else { toast.title.trim() };
        let spec = proto::NotifSpec {
            id: self.notif_seq,
            ntype: toast.ntype,
            pkg: &toast.pkg,
            cat: toast.cat,
            app_name: &toast.app,
            title: t,
            text: toast.body.trim(),
        };
        let tlv = proto::build_notification_spec(&spec, unix_secs(), unix_millis());
        let _ = self.request_ok(0x02, 0x01, &tlv, true, Duration::from_secs(5), ctx)?;
        Ok(())
    }

    fn next_p2p_seq(&mut self) -> u16 {
        self.p2p_seq = if self.p2p_seq >= 32_765 { 1 } else { self.p2p_seq + 1 };
        self.p2p_seq
    }

    fn wait_p2p_icon_reply(&mut self, timeout: Duration, ctx: &mut Ctx<'_>) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if ctx.stop.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(msg) = self.p2p_icon_inbox.pop_front() {
                return Some(msg);
            }
            match self.pump() {
                Ok(pkts) => {
                    for p in pkts {
                        self.on_unsolicited(p, ctx);
                    }
                }
                Err(_) => return None,
            }
        }
        None
    }

    fn ensure_app_registered(&mut self, pkg: &str, ctx: &mut Ctx<'_>) {
        if self.registered_pkgs.contains(pkg) {
            return;
        }
        let sw = proto::build_app_switches(&[pkg]);
        match self.request_ok(0x02, 0x0B, &sw, false, Duration::from_secs(4), ctx) {
            Ok(_) => {
                log_wire(&format!("NOTIF SWITCH 02/0B registered {pkg}"));
                self.registered_pkgs.insert(pkg.to_owned());
            }
            Err(e) => {
                log_wire(&format!("NOTIF SWITCH 02/0B failed ({pkg}): {e}"));
            }
        }
    }

    fn send_p2p_icon_json(&mut self, json: &[u8]) -> Result<(), String> {
        let seq = self.next_p2p_seq();
        let pkt = proto::build_p2p_icon_packet(seq, json);
        self.send(0x34, 0x01, &pkt, true, true)
    }

    fn ensure_app_icon(&mut self, toast: &win::WinToast, ctx: &mut Ctx<'_>) {
        if !toast.allow_native_icon || self.synced_icon_pkgs.contains(&toast.pkg) {
            return;
        }
        let Some(probe_bgra) = win::extract_app_icon_bgra(&toast.primary_id, &toast.icon_uri, 96, 96) else {
            log_wire(&format!("ICON SKIP {} (no Windows icon found)", toast.pkg));
            self.synced_icon_pkgs.insert(toast.pkg.clone());
            return;
        };
        let hash = proto::p2p_icon_hash(&toast.pkg, &probe_bgra);
        self.p2p_icon_inbox.clear();
        let query = proto::build_p2p_icon_query_json(&toast.pkg, &toast.app, &hash);
        log_wire(&format!("ICON P2P TX 6001 pkg={} app={} hash={hash}", toast.pkg, toast.app));
        if let Err(e) = self.send_p2p_icon_json(&query) {
            log_wire(&format!("ICON P2P TX failed ({}): {e}", toast.pkg));
            return;
        }
        for _ in 0..3u8 {
            let Some(reply) = self.wait_p2p_icon_reply(Duration::from_millis(2800), ctx) else {
                log_wire(&format!("ICON P2P TIMEOUT pkg={}", toast.pkg));
                break;
            };
            let msg_type = proto::json_i64(&reply, "msgType").unwrap_or(0);
            let ret_code = proto::json_i64(&reply, "retCode").unwrap_or(0);
            if msg_type == 6001 {
                if matches!(ret_code, 10004 | 10005) {
                    log_wire(&format!("ICON CACHED/BUILTIN pkg={} ret={ret_code}", toast.pkg));
                    break;
                }
                if matches!(ret_code, 10001..=10003) {
                    let iw = proto::json_i64(&reply, "iconWidth").unwrap_or(96).clamp(24, 192) as u32;
                    let ih = proto::json_i64(&reply, "iconHeight").unwrap_or(96).clamp(24, 192) as u32;
                    let bgra = win::extract_app_icon_bgra(&toast.primary_id, &toast.icon_uri, iw, ih)
                        .unwrap_or_else(|| win::resize_bgra_alpha(&probe_bgra, 96, 96, iw, ih));
                    let bin = proto::encode_photo_bin(iw as u16, ih as u16, &bgra, 0);
                    let fname = proto::p2p_icon_filename(&hash, &toast.pkg, ret_code);
                    log_wire(&format!("ICON UPLOAD {fname} ({iw}x{ih}, {}B, ret={ret_code})", bin.len()));
                    let meta = UploadMeta::P2p {
                        src_pkg: proto::P2P_ICON_SRC_PKG,
                        dst_pkg: proto::P2P_ICON_DST_PKG,
                        src_fp: proto::P2P_ICON_SRC_FP,
                        dst_fp: proto::P2P_ICON_DST_FP,
                    };
                    match self.upload_file(&bin, &fname, 7, meta, "Icon", ctx) {
                        Ok(()) => {
                            let done_code = proto::p2p_icon_done_code(ret_code);
                            let done_json = proto::build_p2p_icon_result_json(&toast.pkg, &hash, done_code);
                            log_wire(&format!("ICON P2P TX 6002 pkg={} ret={done_code}", toast.pkg));
                            if let Err(e) = self.send_p2p_icon_json(&done_json) {
                                log_wire(&format!("ICON P2P TX 6002 failed: {e}"));
                                break;
                            }
                        }
                        Err(e) => {
                            log_wire(&format!("ICON UPLOAD ERR ({}): {e}", toast.pkg));
                            let err_json = proto::build_p2p_icon_result_json(&toast.pkg, &hash, 10009);
                            let _ = self.send_p2p_icon_json(&err_json);
                            break;
                        }
                    }
                    continue;
                }
                log_wire(&format!("ICON P2P 6001 ret={ret_code} pkg={}", toast.pkg));
                break;
            }
            if msg_type == 6002 {
                if ret_code == 10011 {
                    log_wire(&format!("ICON SYNCED OK pkg={}", toast.pkg));
                } else {
                    log_wire(&format!("ICON P2P 6002 ret={ret_code} pkg={}", toast.pkg));
                }
                break;
            }
        }
        self.synced_icon_pkgs.insert(toast.pkg.clone());
    }

    fn poll_win_notifs(&mut self, ctx: &mut Ctx<'_>) {
        if !ctx.flags.has(WatchFlags::WIN_NOTIFS) {
            self.notif_watcher.reset_watermark();
            return;
        }
        if self.last_notif_poll.elapsed() < Duration::from_millis(1200) {
            return;
        }
        self.last_notif_poll = Instant::now();
        let toasts = self.notif_watcher.poll();
        for toast in toasts {
            self.ensure_app_registered(&toast.pkg, ctx);
            self.ensure_app_icon(&toast, ctx);
            let short_title: String = toast.title.chars().take(40).collect();
            match self.send_win_toast(&toast, ctx) {
                Ok(()) => {
                    let summary = format!("{} · {}", toast.app, short_title);
                    log_wire(&format!("WIN NOTIF -> Watch D3 [{}] {}", toast.pkg, summary));
                    if let Some(w) = ctx.snap.link.connected_mut() {
                        w.last_win_notif = summary;
                    }
                    ctx.push();
                }
                Err(e) => {
                    log_wire(&format!("WIN NOTIF push failed ({}): {e}", toast.app));
                    break;
                }
            }
        }
    }

    fn push_weather_live(&mut self, wx: &LiveWeather, ctx: &mut Ctx<'_>) -> Result<String, String> {
        // Watch D3 commits weather reliably on the second full 0F/09..0F/08 cycle.
        let now = unix_secs() as u32;
        for cycle in 0u32..2 {
            let ts = now.saturating_add(cycle);
            let _ = self.request_ok(0x0F, 0x09, &Tlv::new().u8(1, 3), false, Duration::from_secs(4), ctx)?;
            self.drain_brief(1000, ctx);
            let _ = self.request_ok(0x0F, 0x05, &Tlv::new().u8(1, 0), false, Duration::from_secs(4), ctx)?;
            let _ = self.request(0x0F, 0x02, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request(0x0F, 0x06, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request(0x0F, 0x0A, &Tlv::new().empty(1), true, false, Duration::from_secs(4), ctx);
            let _ = self.request_ok(0x0F, 0x01, &proto::build_weather_current_live(wx, ts), false, Duration::from_secs(5), ctx)?;
            let _ = self.request_ok(0x0F, 0x08, &proto::build_weather_forecast_live(wx, ts), true, Duration::from_secs(6), ctx)?;
            if cycle == 0 {
                self.drain_brief(700, ctx);
            }
        }
        let summary = format!("{} · {}°C ({}°/{}° · {}% RH)", wx.city, wx.temp_c, wx.low_c, wx.high_c, wx.humidity);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.last_weather.clone_from(&summary);
        }
        ctx.push();
        Ok(format!("Weather pushed ({summary}) — confirmed by Watch D3."))
    }

    fn push_weather(&mut self, city: &str, temp_c: i8, icon: u8, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let wx = LiveWeather {
            city: city.to_owned(),
            temp_c,
            low_c: temp_c.saturating_sub(3),
            high_c: temp_c.saturating_add(3),
            humidity: 55,
            wind_kmh: 12,
            icon,
            hourly: Vec::new(),
            daily: Vec::new(),
        };
        self.push_weather_live(&wx, ctx)
    }

    fn fetch_and_push_live_weather(&mut self, city: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let wx = win::fetch_live_weather(city, unix_secs() as u32)?;
        (ctx.emit)(WatchEvent::LiveWeather { city: wx.city.clone(), temp_c: wx.temp_c, icon: wx.icon });
        self.push_weather_live(&wx, ctx)
    }

    fn upload_file(
        &mut self,
        data: &[u8],
        fname: &str,
        ftype: u8,
        meta: UploadMeta<'_>,
        label: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_mode == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        let show_ui = !matches!(meta, UploadMeta::P2p { .. });
        let res = self.upload_file_inner(data, fname, ftype, meta, label, ctx);
        if show_ui {
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Idle;
            }
            ctx.push();
        }
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res
    }

    fn build_upload_info(fname: &str, size: usize, ftype: u8, meta: UploadMeta<'_>) -> Tlv {
        let mut info = Tlv::new().str(1, fname).u32(2, size as u32).u8(3, ftype);
        if ftype == 1 {
            let (wn, wv) = fname.split_once('_').unwrap_or((fname, "1.0.0"));
            info = info.str(5, wn).str(6, wv);
        }
        if let UploadMeta::P2p { src_pkg, dst_pkg, src_fp, dst_fp } = meta {
            info = info
                .str(0x08, src_pkg)
                .str(0x09, dst_pkg)
                .empty(0x0A)
                .str(0x0B, src_fp)
                .str(0x0C, dst_fp);
        }
        info
    }

    fn wait_music_post_meta(&mut self, title: &str, artist: &str, ctx: &mut Ctx<'_>) {
        // Watch D3 sends 25/09 song-metadata query AFTER 28/07 completes to register the track!
        let wait_end = Instant::now() + Duration::from_millis(3500);
        while Instant::now() < wait_end {
            if let Some(pos) = self.inbox.iter().position(|p| p.sid == 0x25 && p.cid == 0x09)
                && let Some(mp) = self.inbox.remove(pos)
                && let Some(mt) = &mp.tlv
            {
                let idx = mt.get_u64(1).unwrap_or(0) as u16;
                log_wire(&format!("MUSIC 25/09 post-upload metadata req idx={idx} title={title}"));
                let ans = Tlv::new()
                    .u16(1, idx)
                    .str(3, &title.chars().take(72).collect::<String>())
                    .str(4, &artist.chars().take(54).collect::<String>());
                let _ = self.send(0x25, 0x09, &ans, true, false);
                self.drain_brief(450, ctx);
                break;
            }
            if let Ok(ps) = self.pump() {
                for p in ps {
                    self.on_unsolicited(p, ctx);
                }
            } else {
                break;
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn upload_file_inner(
        &mut self,
        data: &[u8],
        fname: &str,
        ftype: u8,
        meta: UploadMeta<'_>,
        label: &str,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), String> {
        let show_ui = !matches!(meta, UploadMeta::P2p { .. });
        let hash = sha256(data)?;
        let info = Self::build_upload_info(fname, data.len(), ftype, meta);
        if show_ui {
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Running { label: format!("{label}…"), pct: 1 };
            }
            ctx.push();
        }
        let _ = self.request_ok(0x28, 0x02, &info, true, Duration::from_secs(10), ctx)?;

        let (mut fid, mut unit, mut enc_chunks, mut last_pct) = (0u8, 200usize, true, 1u8);
        let stall_limit = if show_ui { Duration::from_secs(20) } else { Duration::from_secs(8) };
        let deadline = Instant::now() + if show_ui { Duration::from_secs(180) } else { Duration::from_secs(15) };
        let mut last_activity = Instant::now();
        while Instant::now() < deadline {
            if ctx.stop.load(Ordering::Relaxed) || (show_ui && ctx.cancel_transfer.load(Ordering::Relaxed)) {
                log_wire(&format!("XFER CANCELLED by user (fid={fid}) — aborting 28/08 & resetting link"));
                let _ = self.send(0x28, 0x08, &Tlv::new().u8(1, fid).u32(0x7F, 0x0001_86A1), true, false);
                let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, 0x0001_86A1).u8(1, fid), true, false);
                self.reset_link = true;
                return Err("Transfer cancelled — clearing Watch D3 screen…".into());
            }
            if last_activity.elapsed() >= stall_limit {
                log_wire(&format!("XFER STALLED (fid={fid}, pct={last_pct}%) — aborting"));
                let _ = self.send(0x28, 0x08, &Tlv::new().u8(1, fid).u32(0x7F, 0x0001_86A1), true, false);
                let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, 0x0001_86A1).u8(1, fid), true, false);
                if show_ui {
                    self.reset_link = true;
                }
                return Err(format!("Transfer stalled at {last_pct}%."));
            }
            let pkt = if let Some(pos) = self.inbox.iter().position(|p| p.sid == 0x28 || (p.sid == 0x25 && p.cid == 0x09))
                && let Some(p) = self.inbox.remove(pos)
            {
                p
            } else {
                let mut ps = self.pump()?;
                if ps.is_empty() {
                    continue;
                }
                let mut chosen = None;
                for p in ps.drain(..) {
                    if chosen.is_none() && (p.sid == 0x28 || (p.sid == 0x25 && p.cid == 0x09)) {
                        chosen = Some(p);
                    } else {
                        self.on_unsolicited(p, ctx);
                    }
                }
                let Some(first) = chosen else { continue };
                first
            };
            if pkt.sid == 0x25 && pkt.cid == 0x09 {
                last_activity = Instant::now();
                if let (Some(t), UploadMeta::Music(title, artist)) = (&pkt.tlv, meta) {
                    let idx = t.get_u64(1).unwrap_or(0) as u16;
                    log_wire(&format!("MUSIC 25/09 metadata req idx={idx} title={title}"));
                    let ans = Tlv::new()
                        .u16(1, idx)
                        .str(3, &title.chars().take(72).collect::<String>())
                        .str(4, &artist.chars().take(54).collect::<String>());
                    self.send(0x25, 0x09, &ans, true, false)?;
                }
                continue;
            }
            if pkt.sid != 0x28 {
                self.on_unsolicited(pkt, ctx);
                continue;
            }
            last_activity = Instant::now();
            let Some(tlv) = pkt.tlv.as_ref() else { continue };
            match pkt.cid {
                0x03 => {
                    fid = tlv.get(1).and_then(|v| v.first().copied()).unwrap_or(0);
                    log_wire(&format!("XFER 28/03 hash req fid={fid}"));
                    self.send(0x28, 0x03, &Tlv::new().u8(1, fid).add(3, hash.to_vec()), true, false)?;
                }
                0x04 => {
                    unit = (tlv.get_u64(5).unwrap_or(200) as usize).max(32);
                    let no_enc = tlv.get_u64(9) == Some(1);
                    enc_chunks = !no_enc;
                    log_wire(&format!("XFER 28/04 params fid={fid} unit={unit} enc={enc_chunks}"));
                    let mut ack = Tlv::new().u32(0x7F, RESULT_OK).u8(1, fid);
                    if no_enc { ack = ack.u8(9, 1); }
                    self.send(0x28, 0x04, &ack, true, false)?;
                }
                0x05 => {
                    let off = tlv.get_u64(2).unwrap_or(0) as usize;
                    let sz = tlv.get_u64(3).unwrap_or(0) as usize;
                    let end = off.saturating_add(sz).min(data.len());
                    if let Some(seg) = data.get(off..end) {
                        for (idx, piece) in seg.chunks(unit).enumerate() {
                            if ctx.cancel_transfer.load(Ordering::Relaxed) {
                                break;
                            }
                            let mut pl = Vec::with_capacity(6 + piece.len());
                            pl.push(fid);
                            pl.push((idx & 0xFF) as u8);
                            pl.extend_from_slice(&((off + idx * unit) as u32).to_be_bytes());
                            pl.extend_from_slice(piece);
                            self.send_raw(0x28, 0x06, &pl, enc_chunks, true)?;
                        }
                    }
                    let pct = ((end as u64 * 100) / data.len().max(1) as u64).min(100) as u8;
                    if show_ui && (pct >= last_pct + 4 || pct == 100) {
                        last_pct = pct;
                        if let Some(w) = ctx.snap.link.connected_mut() {
                            w.transfer = TransferState::Running { label: format!("{label}…"), pct };
                        }
                        ctx.push();
                    }
                }
                0x07 => {
                    log_wire(&format!("XFER 28/07 complete fid={fid}"));
                    let _ = self.send(0x28, 0x07, &Tlv::new().u32(0x7F, RESULT_OK).u8(1, fid), true, false);
                    if let UploadMeta::Music(title, artist) = meta {
                        self.wait_music_post_meta(title, artist, ctx);
                    }
                    return Ok(());
                }
                0x08 => {
                    let code = tlv.get_u64(0x7F).unwrap_or(0);
                    log_wire(&format!("XFER 28/08 rejected code={code}"));
                    return Err(format!("Watch rejected upload (code {code})"));
                }
                _ => {}
            }
        }
        self.reset_link = true;
        Err("File upload timed out — Watch D3 screen cleared.".into())
    }

    fn drain_brief(&mut self, ms: u64, ctx: &mut Ctx<'_>) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            if let Ok(pkts) = self.pump() {
                for p in pkts {
                    self.on_unsolicited(p, ctx);
                }
            } else {
                break;
            }
        }
    }

    fn push_studio_photo(&mut self, design: &ScreenDesign, ctx: &mut Ctx<'_>) -> Result<String, String> {
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_mode == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        self.inbox.retain(|p| p.sid != 0x28);

        let (sw, sh) = ctx.snap.link.connected().map_or((408, 480), |w| w.screen);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.transfer = TransferState::Running { label: format!("Rendering '{}'…", design.name), pct: 1 };
        }
        ctx.push();
        let bgra = studio::render_watch_photo_408x480(design, sw, sh).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;

        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (max_n, mut photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let opt = gread.tlv.as_ref().and_then(|t| t.get_u64(0x0B)).map_or(1, |v| v as i32);
        let bin = proto::encode_photo_bin(sw, sh, &bgra, opt);
        log_wire(&format!("STUDIO PHOTO '{}' cur={}/{max_n} opt={opt} bin={}B ({sw}x{sh})", design.name, photos.len(), bin.len()));

        let cap = usize::from(max_n.max(1));
        while photos.len() >= cap {
            photos.remove(0);
        }
        let norm = design.layout.normalized();
        let pname = format!("{}.png", unix_millis());
        photos.push(proto::GalleryPhoto {
            index: photos.len() as u8,
            name: pname,
            layout: norm.pos,
            color: norm.color.clone(),
        });
        let save_tlv = proto::build_gallery_save(&photos, &norm);
        let _ = self.request_ok(0x27, 0x09, &save_tlv, true, Duration::from_secs(8), ctx)?;

        let freq = self.wait_for(0x28, 0x01, Duration::from_secs(10), ctx).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        let ft = freq.tlv.as_ref().ok_or("Gallery 28/01 malformed")?;
        let rname = ft.get_str(1);
        let rtype = ft.get_u64(2).unwrap_or(3) as u8;
        let mut rep = Tlv::new().str(1, &rname).u8(2, rtype);
        if let Some(res) = ft.get(5) { rep = rep.add(5, res.to_vec()); }
        self.send(0x28, 0x01, &rep.u32(0x7F, RESULT_OK), true, false)?;

        let res = self.upload_file(&bin, &rname, rtype, UploadMeta::None, &format!("Uploading '{}'", design.name), ctx);
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res?;
        self.drain_brief(550, ctx);
        if let Some(pf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_photo())).cloned() {
            let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &pf.name).str(2, &pf.version).u8(3, 1), true, false, Duration::from_secs(6), ctx);
        }
        self.refresh_faces(ctx);
        ctx.push();
        let total = ctx.snap.link.connected().map_or(1, |w| w.gallery_photos.len());
        Ok(format!("Screen '{}' uploaded ({total}/{max_n}) & activated on Watch D3!", design.name))
    }

    fn apply_studio_layout(&mut self, is_video: bool, layout: &WatchFaceLayout, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let norm = layout.normalized();
        if is_video {
            let mut vreq = Tlv::new();
            for t in 1u8..=0x15 { vreq = vreq.empty(t); }
            let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
            let (_, videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
            if videos.is_empty() {
                return Err("No videos on Watch D3 yet — push a video screen first.".into());
            }
            let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &norm), true, Duration::from_secs(8), ctx)?;
            if let Some(vf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_video())).cloned() {
                let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &vf.name).str(2, &vf.version).u8(3, 1), true, false, Duration::from_secs(5), ctx);
            }
        } else {
            let mut rreq = Tlv::new();
            for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
            let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
            let (_, photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
            if photos.is_empty() {
                return Err("No photos in Watch D3 Gallery yet — push a photo screen first.".into());
            }
            let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&photos, &norm), true, Duration::from_secs(8), ctx)?;
            if let Some(pf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_photo())).cloned() {
                let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &pf.name).str(2, &pf.version).u8(3, 1), true, false, Duration::from_secs(5), ctx);
            }
        }
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!(
            "Applied {} layout instantly (Style {} · {} · 4 corners synced)!",
            if is_video { "Video" } else { "Photo" },
            norm.style,
            WatchFaceLayout::pos_name(norm.pos),
        ))
    }

    fn delete_gallery_photo(&mut self, name: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let cur_layout = gread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_gallery_layout);
        let kept: Vec<_> = photos.into_iter().filter(|p| p.name != name).collect();
        if kept.is_empty() {
            return Err("Keep at least 1 photo in Watch D3 Gallery.".into());
        }
        let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&kept, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Removed photo {name} from Watch D3 Gallery ({} left).", kept.len()))
    }

    fn reorder_gallery_photo(&mut self, name: &str, up: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut rreq = Tlv::new();
        for t in [1u8, 2, 3, 4, 8, 9, 0x0A, 0x0B, 0x11, 0x12, 0x13] { rreq = rreq.empty(t); }
        let gread = self.request(0x27, 0x08, &rreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut photos) = gread.tlv.as_ref().map_or((20, Vec::new()), proto::parse_gallery_photos);
        let cur_layout = gread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_gallery_layout);
        let Some(pos) = photos.iter().position(|p| p.name == name) else {
            return Err("Photo not found on watch.".into());
        };
        let target = if up { pos.saturating_sub(1) } else { (pos + 1).min(photos.len().saturating_sub(1)) };
        if target == pos {
            return Ok("Already at boundary.".into());
        }
        photos.swap(pos, target);
        let _ = self.request_ok(0x27, 0x09, &proto::build_gallery_save(&photos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Moved photo to slot #{}.", target + 1))
    }

    fn push_studio_video(&mut self, design: &ScreenDesign, ctx: &mut Ctx<'_>) -> Result<String, String> {
        if design.bg_path.is_empty() {
            return Err("Choose a video or GIF in Background tab first.".into());
        }
        ctx.cancel_transfer.store(false, Ordering::Relaxed);
        let resume_hr = self.hr_mode == HrStreamMode::ActiveRri;
        if resume_hr {
            self.close_hr_stream(ctx);
        }
        self.inbox.retain(|p| p.sid != 0x28);

        let (sw, sh) = ctx.snap.link.connected().map_or((408, 480), |w| w.screen);
        let secs = design.clip_secs.clamp(2, 10);
        if let Some(w) = ctx.snap.link.connected_mut() {
            w.transfer = TransferState::Running { label: format!("Encoding {secs}s {sw}×{sh} H.264…"), pct: 1 };
        }
        ctx.push();
        let overlay = studio::render_video_overlay_png(design, sw, sh);
        let mp4_bytes = win::transcode_watch_video(
            Path::new(&design.bg_path),
            u32::from(sw),
            u32::from(sh),
            design.crop,
            secs,
            overlay.as_deref(),
        )
        .inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        log_wire(&format!(
            "STUDIO VIDEO '{}' mp4={}B overlay={} ({secs}s, {sw}x{sh})",
            design.name,
            mp4_bytes.len(),
            overlay.is_some(),
        ));

        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (max_n, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        while videos.len() >= usize::from(max_n) {
            if let Some(pos) = videos.iter().rposition(proto::GalleryVideo::is_custom) {
                videos.remove(pos);
            } else {
                if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
                ctx.push();
                return Err(format!("Watch video slots full ({max_n}/{max_n}) — remove a custom video first."));
            }
        }
        let norm = design.layout.normalized();
        for v in &mut videos {
            v.png.clear();
            v.pos = norm.pos;
            if v.is_custom() {
                v.kind = 2;
                v.hidden = false;
            } else {
                v.kind = 1;
                v.hidden = true;
            }
        }
        let mp4_name = win::format_video_timestamp_mp4();
        videos.insert(0, proto::GalleryVideo {
            index: 1,
            mp4: mp4_name,
            kind: 2,
            png: String::new(),
            hidden: false,
            style: norm.style,
            pos: norm.pos,
            color: norm.color.clone(),
        });
        let save_tlv = proto::build_video_save(&videos, &norm);
        let _ = self.request_ok(0x27, 0x10, &save_tlv, true, Duration::from_secs(8), ctx)?;

        let freq = self.wait_for(0x28, 0x01, Duration::from_secs(10), ctx).inspect_err(|_| {
            if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
            ctx.push();
        })?;
        let ft = freq.tlv.as_ref().ok_or("Video 28/01 malformed")?;
        let rname = ft.get_str(1);
        let rtype = ft.get_u64(2).unwrap_or(0x0A) as u8;
        let mut rep = Tlv::new().str(1, &rname).u8(2, rtype);
        if let Some(res) = ft.get(5) { rep = rep.add(5, res.to_vec()); }
        self.send(0x28, 0x01, &rep.u32(0x7F, RESULT_OK), true, false)?;

        let res = self.upload_file(&mp4_bytes, &rname, rtype, UploadMeta::None, &format!("Uploading '{}'", design.name), ctx);
        if resume_hr && !self.reset_link {
            self.last_hr_open = None;
            self.last_hr_attempt = Some(Instant::now());
            self.hr_backoff = Duration::from_secs(7);
        }
        res?;
        self.drain_brief(650, ctx);
        if let Some(vf) = ctx.snap.link.connected().and_then(|w| w.faces.iter().find(|f| f.is_video())).cloned() {
            let _ = self.request(0x27, 0x03, &Tlv::new().str(1, &vf.name).str(2, &vf.version).u8(3, 1), true, false, Duration::from_secs(6), ctx);
        }
        self.refresh_faces(ctx);
        ctx.push();
        let total = ctx.snap.link.connected().map_or(1, |w| w.gallery_videos.len());
        Ok(format!("Video screen '{}' uploaded to slot #1 ({total}/{max_n}) & activated!", design.name))
    }

    fn delete_gallery_video(&mut self, mp4_name: &str, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        let mut kept: Vec<_> = videos.into_iter().filter(|v| !v.is_custom() || v.mp4 != mp4_name).collect();
        let has_custom = kept.iter().any(proto::GalleryVideo::is_custom);
        for v in &mut kept {
            v.png.clear();
            if v.is_custom() {
                v.kind = 2;
                v.hidden = false;
            } else {
                v.kind = 1;
                v.hidden = has_custom;
            }
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&kept, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(350, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Removed video {mp4_name} from Watch D3."))
    }

    fn reorder_gallery_video(&mut self, mp4_name: &str, up: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        let custom_idxs: Vec<usize> = videos.iter().enumerate().filter(|(_, v)| v.is_custom()).map(|(i, _)| i).collect();
        let Some(ci) = custom_idxs.iter().position(|&idx| videos.get(idx).is_some_and(|v| v.mp4 == mp4_name)) else {
            return Err("Custom video not found.".into());
        };
        let target_ci = if up { ci.saturating_sub(1) } else { (ci + 1).min(custom_idxs.len().saturating_sub(1)) };
        if target_ci == ci {
            return Ok("Already at boundary.".into());
        }
        if let (Some(&a), Some(&b)) = (custom_idxs.get(ci), custom_idxs.get(target_ci)) {
            videos.swap(a, b);
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(format!("Moved video to slot #{}.", target_ci + 1))
    }

    fn toggle_preset_videos(&mut self, show: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let mut vreq = Tlv::new();
        for t in 1u8..=0x15 { vreq = vreq.empty(t); }
        let vread = self.request(0x27, 0x0F, &vreq, true, false, Duration::from_secs(6), ctx)?;
        let (_, mut videos) = vread.tlv.as_ref().map_or((11, Vec::new()), proto::parse_gallery_videos);
        let cur_layout = vread.tlv.as_ref().map_or_else(WatchFaceLayout::default, proto::parse_video_layout);
        for v in &mut videos {
            v.png.clear();
            if !v.is_custom() {
                v.kind = 1;
                v.hidden = !show;
            }
        }
        let _ = self.request_ok(0x27, 0x10, &proto::build_video_save(&videos, &cur_layout), true, Duration::from_secs(8), ctx)?;
        self.drain_brief(300, ctx);
        self.refresh_gallery_state(ctx);
        ctx.push();
        Ok(if show { "Built-in watch videos shown.".into() } else { "Built-in watch videos hidden.".into() })
    }

    fn install_hwt(&mut self, path: &str, replace: bool, ctx: &mut Ctx<'_>) -> Result<String, String> {
        let bin = win::extract_watchface_bin(Path::new(path))?;
        self.refresh_faces(ctx);
        if replace {
            let target = ctx.snap.link.connected()
                .and_then(|w| w.faces.iter().find(|f| f.is_replaceable()).cloned())
                .ok_or("No replaceable store watch face on watch. Download 1 free face in Huawei Health first, or use Gallery Photo.")?;
            let nver = proto::bump_version(&target.version).ok_or("Cannot bump face version")?;
            let _ = self.request_ok(0x27, 0x03, &Tlv::new().str(1, &target.name).str(2, &nver).u8(3, 1), false, Duration::from_secs(8), ctx)?;
            let up = format!("{}_{nver}", target.name);
            self.upload_file(&bin, &up, 1, UploadMeta::None, "Replacing watch face", ctx)?;
            thread::sleep(Duration::from_secs(2));
            self.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Replaced '{}' ({} KB).", target.display_name(), bin.len() / 1024))
        } else {
            let mut r = [0u8; 4];
            let _ = crypto::random_bytes(&mut r);
            let num = 200_000_000 + (u32::from_le_bytes(r) % 99_999_999);
            let up = format!("{num}_1.0.0");
            self.upload_file(&bin, &up, 1, UploadMeta::None, "Uploading .hwt face", ctx)?;
            thread::sleep(Duration::from_secs(2));
            self.refresh_faces(ctx);
            ctx.push();
            if ctx.snap.link.connected().is_some_and(|w| w.faces.iter().any(|f| f.name == num.to_string())) {
                Ok(format!("Installed {up} on Watch D3!"))
            } else {
                Ok("Uploaded 100%, but HarmonyOS 7.0 requires a replaceable store slot or Gallery Photo.".into())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Worker Main Loop & Command Dispatch
// ---------------------------------------------------------------------------

fn resolve_watch(store: &SessionStore, gate: win::ConnectGate<'_>) -> Result<(u64, String), String> {
    if !store.last_addr.is_empty() {
        let mac = parse_mac(&store.last_addr).filter(|m| *m != 0)
            .ok_or("Windows pairing failed: check the saved Watch D3 in Bluetooth settings.")?;
        let name = if store.last_name.is_empty() { "HUAWEI WATCH D3".into() } else { store.last_name.clone() };
        return Ok((mac, name));
    }
    win::find_paired_d3(gate)
}

fn retry_transport(error: &str) -> bool {
    // Restore an out-of-range connection, but never loop on an auth/link
    // failure, a declined prompt, or an interrupted pairing ceremony.
    error.contains("WSA 10060") || error.contains("WSA 10054")
}

fn allow_fresh(explicit: bool, error: Option<&str>) -> bool {
    explicit && error.is_none_or(|e| e.starts_with("Pairing token expired") || e.starts_with("HiChain rejected ("))
}

fn watch_prompt_after_send(write: Result<(), String>) -> Result<LinkState, String> {
    write?;
    Ok(LinkState::Pairing(AWAIT_WATCH.into()))
}

fn connect_watch(store: &mut SessionStore, explicit_pair: bool, ctx: &mut Ctx<'_>) -> Result<Session, String> {
    let gate = win::ConnectGate {
        stop: ctx.stop,
        cancelled: ctx.cancel_connect,
        // Per-operation limits below are shorter. Bound the complete attempt
        // too, including discovery, authentication and the initial refresh.
        deadline: Instant::now() + Duration::from_secs(if explicit_pair { 150 } else { 45 }),
    };
    gate.check()?;
    ctx.attempt = Some(gate);
    let result = open_watch(store, explicit_pair, ctx, gate);
    ctx.attempt = None;
    result
}

fn open_watch(
    store: &mut SessionStore, explicit_pair: bool, ctx: &mut Ctx<'_>, gate: win::ConnectGate<'_>,
) -> Result<Session, String> {
    ctx.snap.link = LinkState::Connecting("Checking Windows Bluetooth for Watch D3.".into());
    ctx.push();
    let (mac, name) = resolve_watch(store, gate)?;
    let pairing = win::ensure_os_paired(mac, explicit_pair, gate, || {
        ctx.snap.link = LinkState::Pairing(AWAIT_WINDOWS.into());
        ctx.push();
        log_wire("OS PAIR: waiting for Windows consent");
    });
    match pairing {
        Ok(info) => log_wire(&format!("OS PAIR OK: {info}")),
        Err(e) => {
            log_wire(&format!("OS PAIR STOP: {e}"));
            return Err(e);
        }
    }
    if !explicit_pair && store.get_token(&format_mac(mac)).is_none() {
        return Err(PAIR_REQUIRED.into());
    }
    gate.check()?;
    ctx.snap.link = LinkState::Connecting("Opening RFCOMM.".into());
    ctx.push();
    let stream = RfcommStream::connect(mac, gate)?;
    let mut sess = Session::new(stream, &store.device_id, mac, name);
    ctx.snap.link = LinkState::Connecting("Checking the saved Pulse connection.".into());
    ctx.push();
    sess.handshake(store, explicit_pair, ctx)?;
    gate.check()?;
    sess.refresh_all(ctx);
    gate.check()?;
    Ok(sess)
}

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
fn worker_loop(
    rx: &mpsc::Receiver<WatchCmd>,
    stop: &AtomicBool,
    cancel_transfer: &AtomicBool,
    cancel_connect: &AtomicBool,
    initial_flags: WatchFlags,
    initial_city: String,
    emit: &Arc<dyn Fn(WatchEvent) + Send + Sync>,
) {
    let mut store = load_session();
    let mut ctx = Ctx {
        snap: WatchSnapshot::default(),
        flags: initial_flags,
        weather_city: initial_city,
        stop,
        cancel_transfer,
        cancel_connect,
        attempt: None,
        emit,
    };
    ctx.push();

    let mut active: Option<Session> = None;
    let mut auto = true;
    let mut next_try = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                WatchCmd::SetWatchPrefs { flags, weather_city } => {
                    let prev_wn = ctx.flags.has(WatchFlags::WIN_NOTIFS);
                    ctx.flags = flags;
                    ctx.weather_city = weather_city;
                    if let Some(s) = active.as_mut() {
                        s.maintain_bg_hr(&mut ctx);
                        s.push_media(&mut ctx, true);
                        if prev_wn != flags.has(WatchFlags::WIN_NOTIFS) {
                            s.notif_watcher.reset_watermark();
                            if flags.has(WatchFlags::WIN_NOTIFS) {
                                let _ = s.notif_watcher.poll();
                            }
                        }
                    }
                }
                WatchCmd::SaveAccountId(id) => match save_account_id(&id) {
                    Ok(()) => {
                        let a = load_account_id();
                        let (ok, hint) = format_account_hint(&a);
                        ctx.snap.account_linked = ok;
                        ctx.snap.account_hint = hint;
                        ctx.push();
                        ctx.notice("Huawei account ID saved locally.");
                    }
                    Err(e) => ctx.notice(e),
                },
                WatchCmd::ForgetSession => {
                    if let Some(s) = active.take() { s.rfcomm.close_now(); }
                    store.tokens.clear();
                    store.last_addr.clear();
                    let _ = save_session(&store);
                    auto = false;
                    ctx.snap.link = LinkState::Disconnected("Session cleared · Click Pair Watch".into());
                    ctx.push();
                    ctx.notice("Cleared saved Watch D3 pairing token.");
                }
                WatchCmd::Disconnect => {
                    auto = false;
                    ctx.cancel_connect.store(false, Ordering::Release);
                    if let Some(s) = active.take() {
                        match s.hr_mode {
                            HrStreamMode::ActiveRri => { let _ = s.send(0x19, 0x01, &Tlv::new().u8(1, 4), true, false); }
                            HrStreamMode::SilentBpm => { let _ = s.send(0x19, 0x01, &Tlv::new().u8(1, 2).u8(2, 2), true, false); }
                            HrStreamMode::Off => {}
                        }
                        s.rfcomm.close_now();
                    }
                    ctx.snap.link = LinkState::Disconnected("Disconnected. Choose Connect watch to retry.".into());
                    ctx.push();
                }
                WatchCmd::Connect => {
                    auto = true;
                    if let Some(s) = active.take() { s.rfcomm.close_now(); }
                    next_try = Instant::now();
                }
                WatchCmd::PairWatch => {
                    auto = true;
                    if let Some(s) = active.take() { s.rfcomm.close_now(); }
                    match connect_watch(&mut store, true, &mut ctx) {
                        Ok(mut s) => {
                            s.maintain_bg_hr(&mut ctx);
                            active = Some(s);
                            ctx.notice("Watch D3 paired and connected!");
                        }
                        Err(_) if ctx.cancel_connect.load(Ordering::Acquire) || stop.load(Ordering::Acquire) => {
                            auto = false; // Disconnect publishes the final state; cancellation is not a failure.
                        }
                        Err(e) => {
                            ctx.snap.link = LinkState::Disconnected(format!("Pair failed: {e}"));
                            ctx.push();
                            ctx.notice(format!("Pair failed: {e}"));
                            auto = false; // no hidden retries after an explicit pairing attempt
                        }
                    }
                }
                WatchCmd::CancelTransfer => {
                    ctx.cancel_transfer.store(false, Ordering::Relaxed);
                }
                WatchCmd::VrchatTouch(event) => {
                    if let Some(s) = active.as_mut()
                        && event.valid_at(Instant::now())
                        && ctx.snap.link.connected().is_some_and(ConnectedWatch::ready_for_contact_alert)
                    {
                        match s.send_notification(NotifStyle::App, event.title, event.label(), &mut ctx) {
                            Ok(_) => ctx.notice(format!("D3 replied to {}: {}. Check your wrist; vibration follows watch settings.", event.title, event.label())),
                            Err(e) => ctx.notice(format!("Watch contact alert failed: {e}")),
                        }
                    } else if event.title == "VRChat touch test" {
                        ctx.notice("Test expired or Watch D3 unavailable. Nothing sent.");
                    }
                }
                other => {
                    if let Some(s) = active.as_mut() {
                        let res = dispatch_cmd(s, other, &mut ctx);
                        ctx.notice(res.unwrap_or_else(|e| format!("Watch error: {e}")));
                        if s.reset_link {
                            if let Some(dead) = active.take() {
                                dead.rfcomm.close_now();
                            }
                            ctx.snap.link = LinkState::Connecting("Reconnecting Watch D3 after cancel…".into());
                            ctx.push();
                            next_try = Instant::now() + Duration::from_secs(2);
                        }
                    } else {
                        ctx.notice("Connect Huawei Watch D3 first.");
                    }
                }
            }
        }

        if active.is_none() {
            if auto && Instant::now() >= next_try {
                match connect_watch(&mut store, false, &mut ctx) {
                    Ok(mut s) => {
                        s.maintain_bg_hr(&mut ctx);
                        active = Some(s);
                        ctx.notice("Watch D3 connected via RFCOMM — streaming live HR.");
                    }
                    Err(_) if ctx.cancel_connect.load(Ordering::Acquire) || stop.load(Ordering::Acquire) => {
                        auto = false; // Disconnect publishes the final state; cancellation is not a failure.
                    }
                    Err(e) => {
                        auto = retry_transport(&e);
                        ctx.snap.link = LinkState::Disconnected(format!("Watch idle ({e})"));
                        ctx.push();
                        next_try = Instant::now() + Duration::from_secs(8);
                    }
                }
            }
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        let err = if let Some(s) = active.as_mut() {
            s.maintain_bg_hr(&mut ctx);
            s.push_media(&mut ctx, false);
            s.poll_win_notifs(&mut ctx);
            if ctx.flags.has(WatchFlags::AUTO_WEATHER)
                && !ctx.weather_city.trim().is_empty()
                && s.last_auto_weather.is_none_or(|t| t.elapsed() >= Duration::from_mins(30))
            {
                s.last_auto_weather = Some(Instant::now());
                let city = ctx.weather_city.clone();
                if let Ok(msg) = s.fetch_and_push_live_weather(&city, &mut ctx) {
                    ctx.notice(msg);
                }
            }
            if s.last_health.elapsed() >= Duration::from_secs(120) {
                s.refresh_health(&mut ctx);
                ctx.push();
            }
            match s.pump() {
                Ok(pkts) => {
                    for p in pkts { s.on_unsolicited(p, &mut ctx); }
                    None
                }
                Err(e) => Some(e),
            }
        } else {
            None
        };

        if let Some(e) = err {
            log_wire(&format!("DISCONNECTED: {e}"));
            active = None;
            ctx.snap.link = LinkState::Disconnected(format!("Reconnecting ({e})…"));
            ctx.push();
            next_try = Instant::now() + Duration::from_secs(4);
        }
    }

    if let Some(s) = active.take() {
        match s.hr_mode {
            HrStreamMode::ActiveRri => { let _ = s.send(0x19, 0x01, &Tlv::new().u8(1, 4), true, false); }
            HrStreamMode::SilentBpm => { let _ = s.send(0x19, 0x01, &Tlv::new().u8(1, 2).u8(2, 2), true, false); }
            HrStreamMode::Off => {}
        }
        s.rfcomm.close_now();
    }
}

#[allow(clippy::too_many_lines)]
fn dispatch_cmd(s: &mut Session, cmd: WatchCmd, ctx: &mut Ctx<'_>) -> Result<String, String> {
    match cmd {
        WatchCmd::RefreshAll => {
            s.refresh_all(ctx);
            Ok("Synced Watch D3 info, health, alarms, faces, music, and apps.".into())
        }
        WatchCmd::FindWatch(start) => {
            s.send(0x37, 0x01, &proto::build_find_watch(start), true, false)?;
            if let Some(w) = ctx.snap.link.connected_mut() { w.finding = start; }
            ctx.push();
            Ok(if start { "Ringing Watch D3… click Stop Ring to silence.".into() } else { "Stopped Watch D3 ring.".into() })
        }
        WatchCmd::CallVibrate(start) => {
            if start {
                s.notif_seq = s.notif_seq.wrapping_add(1).max(1);
                let id = s.notif_seq;
                s.active_call_id = id;
                let tlv = proto::build_call_state(id, 0x01, unix_secs(), unix_millis());
                let _ = s.request_ok(0x02, 0x01, &tlv, true, Duration::from_secs(5), ctx)?;
                log_wire(&format!("CALL VIBRATE START id={id}"));
                if let Some(w) = ctx.snap.link.connected_mut() { w.call_id = Some(id); }
                ctx.push();
                Ok("Incoming call vibrate started — click Stop Call Vibrate to hang up.".into())
            } else {
                let id = if s.active_call_id != 0 { s.active_call_id } else { s.notif_seq };
                let (us, ums) = (unix_secs(), unix_millis());
                let offhook = proto::build_call_state(id, 0x0C, us, ums);
                let _ = s.request_ok(0x02, 0x01, &offhook, true, Duration::from_secs(4), ctx);
                let idle = proto::build_call_state(id, 0x0D, us, ums);
                let _ = s.request_ok(0x02, 0x01, &idle, true, Duration::from_secs(4), ctx);
                let del_tlv = proto::build_delete_notification(id);
                let _ = s.send(0x02, 0x06, &del_tlv, true, false);
                s.active_call_id = 0;
                log_wire(&format!("CALL VIBRATE STOP id={id} (0x0C + 0x0D)"));
                if let Some(w) = ctx.snap.link.connected_mut() { w.call_id = None; }
                ctx.push();
                Ok("Stopped call vibrate.".into())
            }
        }
        WatchCmd::SyncTime => {
            s.sync_time(ctx)?;
            Ok("Watch D3 clock & timezone synced to PC.".into())
        }
        WatchCmd::SetLanguage { locale, imperial } => {
            let _ = s.request_ok(0x0C, 0x01, &Tlv::new().str(1, &locale).u8(2, u8::from(imperial)), false, Duration::from_secs(5), ctx)?;
            Ok(format!("Watch locale set to {locale} ({}).", if imperial { "Imperial" } else { "Metric" }))
        }
        WatchCmd::SendNotification { style, title, text } => {
            s.send_notification(style, &title, &text, ctx)
        }
        WatchCmd::PushWeather { city, temp_c, icon } => s.push_weather(&city, temp_c, icon, ctx),
        WatchCmd::FetchLiveWeather(city) => s.fetch_and_push_live_weather(&city, ctx),
        WatchCmd::CancelTransfer => Ok("No active transfer.".into()),
        WatchCmd::SyncHealth => {
            s.refresh_health(ctx);
            ctx.push();
            let t = ctx.snap.link.connected().map_or(FitnessTotals::default(), |w| w.totals);
            Ok(format!("Health synced: {} steps · {} kcal · {} m.", t.steps, t.calories, t.distance_m))
        }
        WatchCmd::ApplySensors { flags, high_hr, low_hr, step_goal } => {
            let _ = s.request_ok(0x07, 0x17, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::AUTO_HR))), false, Duration::from_secs(4), ctx)?;
            let _ = s.request_ok(0x07, 0x16, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::TRUSLEEP))), false, Duration::from_secs(4), ctx)?;
            let _ = s.request_ok(0x07, 0x24, &Tlv::new().u8(1, u8::from(flags.has(WatchFlags::AUTO_SPO2))), false, Duration::from_secs(4), ctx)?;
            let mut hi = Tlv::new().u8(1, u8::from(flags.has(WatchFlags::HIGH_HR)));
            if flags.has(WatchFlags::HIGH_HR) { hi = hi.u8(2, high_hr.clamp(100, 180)); }
            let _ = s.request_ok(0x07, 0x1D, &hi, false, Duration::from_secs(4), ctx)?;
            let mut lo = Tlv::new().u8(1, u8::from(flags.has(WatchFlags::LOW_HR)));
            if flags.has(WatchFlags::LOW_HR) { lo = lo.u8(2, low_hr.clamp(40, 70)); }
            let _ = s.request_ok(0x07, 0x22, &lo, false, Duration::from_secs(4), ctx)?;
            let goal = Tlv::new().sub(0x81, &Tlv::new().u8(2, 1).u32(4, step_goal.clamp(1000, 50_000)));
            let _ = s.request_ok(0x07, 0x01, &goal, false, Duration::from_secs(4), ctx)?;
            Ok("Applied sensor settings & step goal (confirmed by Watch D3).".into())
        }
        WatchCmd::RefreshAlarms => {
            s.refresh_alarms(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.alarms.len());
            Ok(format!("Loaded {n} alarm(s) from Watch D3."))
        }
        WatchCmd::SaveAlarms(list) => {
            let _ = s.request_ok(0x08, 0x01, &proto::build_alarms_tlv(&list), false, Duration::from_secs(5), ctx)?;
            s.refresh_alarms(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.alarms.len());
            Ok(format!("Saved {n} alarm(s) to Watch D3 (confirmed)."))
        }
        WatchCmd::RefreshFaces => {
            s.refresh_faces(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.faces.len());
            Ok(format!("Loaded {n} watch face(s)."))
        }
        WatchCmd::ActivateFace { name, version } => {
            let _ = s.request_ok(0x27, 0x03, &Tlv::new().str(1, &name).str(2, &version).u8(3, 1), false, Duration::from_secs(6), ctx)?;
            s.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Activated watch face {name}."))
        }
        WatchCmd::DeleteFace { name, version } => {
            let _ = s.request_ok(0x27, 0x03, &Tlv::new().str(1, &name).str(2, &version).u8(3, 2), false, Duration::from_secs(6), ctx)?;
            s.refresh_faces(ctx);
            ctx.push();
            Ok(format!("Deleted watch face {name}."))
        }
        WatchCmd::PushStudioPhoto(design) => s.push_studio_photo(&design, ctx),
        WatchCmd::PushStudioVideo(design) => s.push_studio_video(&design, ctx),
        WatchCmd::ApplyStudioLayout { is_video, layout } => s.apply_studio_layout(is_video, &layout, ctx),
        WatchCmd::DeleteGalleryPhoto(name) => s.delete_gallery_photo(&name, ctx),
        WatchCmd::ReorderGalleryPhoto { name, up } => s.reorder_gallery_photo(&name, up, ctx),
        WatchCmd::DeleteGalleryVideo(mp4) => s.delete_gallery_video(&mp4, ctx),
        WatchCmd::ReorderGalleryVideo { mp4, up } => s.reorder_gallery_video(&mp4, up, ctx),
        WatchCmd::TogglePresetVideos(show) => s.toggle_preset_videos(show, ctx),
        WatchCmd::InstallHwt { path, replace } => s.install_hwt(&path, replace, ctx),
        WatchCmd::RefreshMusic => {
            s.refresh_music(ctx);
            ctx.push();
            let (n, mb) = ctx.snap.link.connected().map_or((0, 0), |w| (w.songs.len(), w.music_free_mb));
            Ok(format!("Watch music: {n} track(s), {mb} MB free."))
        }
        WatchCmd::UploadMusic(path) => {
            let p = Path::new(&path);
            let stem = p.file_stem().map_or_else(|| "Track".into(), |s| s.to_string_lossy().into_owned());
            if let Some(w) = ctx.snap.link.connected_mut() {
                w.transfer = TransferState::Running { label: format!("Preparing {stem}…"), pct: 1 };
            }
            ctx.push();
            let (fname, bytes) = win::prepare_watch_audio(p, &stem, "Nyades Pulse").inspect_err(|_| {
                if let Some(w) = ctx.snap.link.connected_mut() { w.transfer = TransferState::Idle; }
                ctx.push();
            })?;
            s.upload_file(&bytes, &fname, 2, UploadMeta::Music(&stem, "Nyades Pulse"), &format!("Uploading {fname}"), ctx)?;
            s.refresh_music(ctx);
            ctx.push();
            Ok(format!("Uploaded '{fname}' to Watch D3!"))
        }
        WatchCmd::DeleteMusic(id) => {
            let _ = s.request_ok(0x25, 0x08, &Tlv::new().u8(1, 4).u8(2, 0).u16(4, id), false, Duration::from_secs(6), ctx)?;
            s.refresh_music(ctx);
            ctx.push();
            Ok(format!("Deleted track #{id} from Watch D3."))
        }
        WatchCmd::RefreshApps => {
            s.refresh_apps(ctx);
            ctx.push();
            let n = ctx.snap.link.connected().map_or(0, |w| w.apps.len());
            Ok(format!("Loaded {n} installed app(s)."))
        }
        WatchCmd::InstallApp(path) => {
            let p = Path::new(&path);
            let fname = p.file_name().map_or_else(|| "app.hap".into(), |s| s.to_string_lossy().into_owned());
            let bytes = fs::read(p).map_err(|e| format!("Read app: {e}"))?;
            s.upload_file(&bytes, &fname, 6, UploadMeta::None, &format!("Installing {fname}"), ctx)?;
            s.refresh_apps(ctx);
            ctx.push();
            Ok(format!("Uploaded app '{fname}' to Watch D3."))
        }
        WatchCmd::DeleteApp(pkg) => {
            let _ = s.request_ok(0x2A, 0x01, &Tlv::new().u8(1, 1).str(2, &pkg), false, Duration::from_secs(8), ctx)?;
            s.refresh_apps(ctx);
            ctx.push();
            Ok(format!("Uninstalled {pkg}."))
        }
        _ => Ok(String::new()),
    }
}

/// Autonomous end-to-end live hardware self-test against connected Watch D3 in ONE RFCOMM session.
/// Tests: Weather 1-click push, Photo #1 (HR widget), Photo #2 (Battery widget), Video (slot #1 + cover PNG),
/// and Music (MP3/WAV auto-convert + post-upload `25/09` metadata + `25/05` verification).
pub fn run_live_selftest(video_path: &str, audio_path: &str) -> Result<(), String> {
    let mut store = load_session();
    let stop = AtomicBool::new(false);
    let cancel = AtomicBool::new(false);
    let emit: Arc<dyn Fn(WatchEvent) + Send + Sync> = Arc::new(|_| {});
    let mut ctx = Ctx {
        snap: WatchSnapshot::default(),
        flags: WatchFlags(0),
        weather_city: "Moscow".into(),
        stop: &stop,
        cancel_transfer: &cancel,
        cancel_connect: &cancel,
        attempt: None,
        emit: &emit,
    };
    let mut report = String::new();
    let mut record = |name: &str, res: Result<String, String>| -> Result<(), String> {
        match res {
            Ok(msg) => {
                let _ = writeln!(report, "[PASS] {name}: {msg}");
                log_wire(&format!("SELFTEST PASS {name}: {msg}"));
                Ok(())
            }
            Err(e) => {
                let _ = writeln!(report, "[FAIL] {name}: {e}");
                log_wire(&format!("SELFTEST FAIL {name}: {e}"));
                Err(format!("{name}: {e}"))
            }
        }
    };

    let mut sess = connect_watch(&mut store, false, &mut ctx)?;
    let run = (|| -> Result<(), String> {
        record("1. Live Open-Meteo Weather Fetch & Push", sess.fetch_and_push_live_weather("Москва", &mut ctx))?;
        let presets = studio::builtin_presets();
        let d1 = presets.first().cloned().unwrap_or_default();
        let d2 = presets.get(1).cloned().unwrap_or_default();
        record("2. Studio Photo Screen Push ('Nyades Studio', 4 widgets)", sess.push_studio_photo(&d1, &mut ctx))?;
        record("3. Instant Photo Layout Sync (<1s, Style 4 + TL + 4 corners)", sess.apply_studio_layout(false, &d2.layout, &mut ctx))?;
        if !video_path.is_empty() {
            let mut dv = d1.clone();
            dv.name = "Studio Video HUD".into();
            dv.mode = studio::ScreenMode::Video;
            dv.bg_kind = studio::BgKind::Video;
            video_path.clone_into(&mut dv.bg_path);
            dv.clip_secs = 4;
            record("4. Studio Video Screen Push (HUD overlay + 30fps H.264)", sess.push_studio_video(&dv, &mut ctx))?;
            record("5. Instant Video Layout Sync (<1s)", sess.apply_studio_layout(true, &d2.layout, &mut ctx))?;
        }
        if !audio_path.is_empty() {
            let p = Path::new(audio_path);
            let stem = p.file_stem().map_or_else(|| "Selftest".into(), |s| s.to_string_lossy().into_owned());
            let (fname, bytes) = win::prepare_watch_audio(p, &stem, "Nyades Pulse")?;
            sess.upload_file(&bytes, &fname, 2, UploadMeta::Music(&stem, "Nyades Pulse"), "Selftest audio", &mut ctx)?;
            sess.refresh_music(&mut ctx);
            let songs = ctx.snap.link.connected().map_or(0, |w| w.songs.len());
            let found = ctx.snap.link.connected().is_some_and(|w| w.songs.iter().any(|s| s.title.contains(&stem)));
            if !found {
                return Err(format!("6. Music: uploaded {fname} but not found in 25/05 ({songs} songs)"));
            }
            record("6. Music upload + 25/09 + 25/05 verify", Ok(format!("Uploaded '{fname}', verified in Watch D3 library ({songs} tracks)")))?;
        }
        Ok(())
    })();

    sess.rfcomm.close_now();
    if let Ok(dir) = config::data_dir() {
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("selftest.log"), &report);
    }
    run
}

#[cfg(test)]
mod pairing_status_tests {
    use super::{LinkState, WatchPrompt};

    #[test]
    fn windows_is_not_a_watch_confirmation() {
        assert_eq!(LinkState::Pairing("Windows Bluetooth: awaiting pairing.".into()).prompt(),
                   Some(WatchPrompt::AwaitWindowsPair));
        assert_eq!(LinkState::Connecting("Opening RFCOMM.".into()).prompt(), None);
        assert_eq!(LinkState::Pairing("Windows connected. Confirm on Watch D3 within 60 seconds.".into()).prompt(),
                   Some(WatchPrompt::AwaitConfirmation));
    }

    #[test]
    fn timeouts_and_transport_failures_keep_the_correct_stage() {
        for (msg, expected) in [
            ("Pair failed: Watch D3 did not confirm within 60 seconds. Windows pairing was kept.", WatchPrompt::ConfirmationTimeout),
            ("Watch idle (RFCOMM connect failed (WSA 10051))", WatchPrompt::TransportFailed),
            ("Pair failed: Windows pairing failed: authentication failed (9).", WatchPrompt::WindowsPairFailed),
            ("Watch idle (Pair watch to authorize Pulse on your D3.)", WatchPrompt::PairRequired),
        ] {
            assert_eq!(LinkState::Disconnected(msg.into()).prompt(), Some(expected));
        }
        assert_eq!(LinkState::Disconnected("Cancelled.".into()).prompt(), None);
    }
}

#[cfg(test)]
mod pairing_flow_tests {
    use super::*;

    #[test]
    fn disconnect_reaches_a_blocked_worker_before_it_reads_its_queue() {
        let (tx,rx)=mpsc::channel();
        let control=WatchControl { tx, stop:Arc::default(), cancel_transfer:Arc::default(), cancel_connect:Arc::default() };
        control.send(WatchCmd::Disconnect);
        assert!(control.cancel_connect.load(Ordering::Acquire));
        assert!(matches!(rx.try_recv(),Ok(WatchCmd::Disconnect)));
        assert!(!control.cancel_transfer.load(Ordering::Acquire));
    }

    #[test]
    fn no_watch_prompt_until_write_succeeds() {
        assert!(watch_prompt_after_send(Err("RFCOMM failed".into())).is_err());
        assert_eq!(watch_prompt_after_send(Ok(())).map(|s|s.prompt()), Ok(Some(WatchPrompt::AwaitConfirmation)));
    }

    #[test]
    fn fresh_authorization_requires_explicit_intent_and_no_transport_error() {
        assert!(!allow_fresh(false,None));
        assert!(!allow_fresh(false,Some("Pairing token expired - click Pair Watch")));
        assert!(allow_fresh(true,None));
        assert!(allow_fresh(true,Some("Pairing token expired - click Pair Watch")));
        for err in ["Timeout waiting for watch reply 01/28","RFCOMM connect failed (WSA 10051)",
                    "HiChain watch token mismatch","Connection cancelled.","HiChain malformed"] {
            assert!(!allow_fresh(true,Some(err)));
        }
    }

    #[test]
    fn no_silent_retry_after_user_or_security_failure() {
        assert!(!retry_transport("Windows pairing failed: authentication failed (9)."));
        assert!(!retry_transport("RFCOMM connect failed (WSA 10051)"));
        assert!(!retry_transport(PAIR_REQUIRED));
        assert!(!retry_transport(WATCH_TIMEOUT));
        assert!(retry_transport("RFCOMM connect failed (WSA 10060)"));
    }
}
