//! Shared by the real device driver and the isolated UI runner.
use crate::config::WatchFlags;
use crate::proto::{
    FitnessTotals, GalleryPhoto, GalleryVideo, InstalledFace, NotifStyle, ProductInfo, WatchAlarm,
    WatchApp, WatchFaceLayout, WatchSong,
};
use crate::studio::ScreenDesign;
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
    Running {
        label: String,
        pct: u8,
    },
}

/// Quick choices in seconds. Other positive durations are allowed.
pub const PERIODIC_INTERVALS: [u64; 4] = [60, 300, 900, 3600];

/// Use the actual monotonic timer's range, not a sensor limit or a UI preset.
pub fn valid_interval(seconds: u64) -> bool {
    seconds != 0 && std::time::Instant::now()
        .checked_add(std::time::Duration::from_secs(seconds)).is_some()
}

/// A schedule belongs to one open session. It is never restored on reconnect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeriodicHr {
    #[default]
    Off,
    Starting,
    Waiting,
    Stopping,
    Sleeping,
    Paused,
}

/// Status of Pulse's reporting request, not the physical optical sensor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveHrRelease {
    #[default]
    Idle,
    Stopping,
    Acknowledged,
    Unverified,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectedWatch {
    pub motion: acc_api::View,
    /// Local generation, never a persistent hardware identifier.
    pub layout_session:u64,
    pub layout_reply:Option<crate::studio::layout_auto::AutoReply>,
    pub layout_rows:Vec<(bool,String,WatchFaceLayout)>,
    pub name: String,
    pub mac_str: String,
    /// Evidence from the authorized session; never a persisted device identity.
    pub(crate) contact_device: contact_gate::ContactDevice,
    pub info: ProductInfo,
    pub cipher: &'static str,
    pub battery: Option<u8>,
    pub wear: WearState,
    /// Explicit report on this connection, not a missing value or charging.
    pub off_wrist: bool,
    /// Selection preserved; do not silently reopen after a removal.
    pub live_wrist_paused: bool,
    pub wrist_epoch: u64,
    pub bg_hr_active: bool,
    pub live_hr_release: LiveHrRelease,
    pub periodic_hr: PeriodicHr,
    pub periodic_secs: u64,
    pub periodic_supported: bool,
    /// An existing stream has not been confirmed closed. Never reconnect silently.
    pub live_hr_needs_reconnect: bool,
    pub finding: bool,
    pub call_id: Option<u32>,
    pub call_status: &'static str,
    pub(crate) call_trace: crate::call::session_trace::Trace,
    pub totals: FitnessTotals,
    pub totals_valid: bool,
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

#[path = "acc_api.rs"]
pub mod acc_api;
#[path = "contact_gate.rs"]
pub(crate) mod contact_gate;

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

pub(crate) const AWAIT_WINDOWS: &str = "Windows Bluetooth: awaiting pairing.";
pub(crate) const AWAIT_WATCH: &str = "Windows connected. Confirm on Watch D3 within 60 seconds.";
pub(crate) const WATCH_TIMEOUT: &str =
    "Watch D3 did not confirm within 60 seconds. Windows pairing was kept.";
pub(crate) const PAIR_REQUIRED: &str = "Pair watch to authorize Pulse on your D3.";

impl LinkState {
    pub fn prompt(&self) -> Option<WatchPrompt> {
        match self {
            Self::Pairing(s) if s == AWAIT_WINDOWS => Some(WatchPrompt::AwaitWindowsPair),
            Self::Pairing(s) if s == AWAIT_WATCH => Some(WatchPrompt::AwaitConfirmation),
            Self::Disconnected(s) if s.contains(WATCH_TIMEOUT) => {
                Some(WatchPrompt::ConfirmationTimeout)
            }
            Self::Disconnected(s) if s.contains("Windows pairing failed:") => {
                Some(WatchPrompt::WindowsPairFailed)
            }
            Self::Disconnected(s) if s.contains(PAIR_REQUIRED) => Some(WatchPrompt::PairRequired),
            Self::Disconnected(s) if s.contains("RFCOMM") || s.contains("WSA ") => {
                Some(WatchPrompt::TransportFailed)
            }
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
#[cfg_attr(feature = "study", derive(Default))]
pub struct WatchSnapshot {
    pub link: LinkState,
    pub account_linked: bool,
    pub account_hint: String,
}

#[derive(Clone, Debug)]
pub enum WatchCmd {
    StartMotion(acc_api::Request),
    #[cfg(all(feature="arm-source", not(feature="study")))]
    StartArm(crate::watch::arm_api::Submission),
    ResumeLive { session: u64, interruption: u64 },
    StartPeriodic { session: u64, interval_secs: u64 },
    StopPeriodic { session: u64 },
    Connect,
    Disconnect,
    PairWatch,
    RepairBluetooth,
    RefreshAll,
    SetWatchPrefs {
        flags: WatchFlags,
        weather_city: String,
    },
    FindWatch(bool),
    #[cfg(not(feature="study"))]
    CallPulse(super::pulse_worker::Request),
    #[cfg(not(feature="study"))]
    RetryCallStop(crate::call::timer::CallKey,std::sync::Arc<std::sync::atomic::AtomicBool>),
    SyncTime,
    SetLanguage {
        locale: String,
        imperial: bool,
    },
    SendNotification {
        style: NotifStyle,
        title: String,
        text: String,
    },
    VrchatTouch(crate::contact::ContactDelivery, u64),
    PushWeather {
        city: String,
        temp_c: i8,
        icon: u8,
    },
    FetchLiveWeather(String),
    CancelTransfer,
    SyncHealth,
    ApplySensors {
        flags: WatchFlags,
        high_hr: u8,
        low_hr: u8,
        step_goal: u32,
    },
    RefreshAlarms,
    SaveAlarms(Vec<WatchAlarm>),
    RefreshFaces,
    ActivateFace {
        name: String,
        version: String,
    },
    DeleteFace {
        name: String,
        version: String,
    },
    PushStudioPhoto(Box<ScreenDesign>),
    PushStudioVideo(Box<ScreenDesign>),
    #[cfg(not(feature="study"))]
    AutoLayout(crate::studio::layout_auto::AutoRequest),
    ApplyStudioLayout {
        is_video: bool,
        layout: Box<WatchFaceLayout>,
    },
    DeleteGalleryPhoto(String),
    ReorderGalleryPhoto {
        name: String,
        up: bool,
    },
    DeleteGalleryVideo(String),
    ReorderGalleryVideo {
        mp4: String,
        up: bool,
    },
    TogglePresetVideos(bool),
    InstallHwt {
        path: String,
        replace: bool,
    },
    RefreshMusic,
    UploadMusic(String),
    DeleteMusic(u16),
    RefreshApps,
    InstallApp(String),
    DeleteApp(String),
    SaveAccountId(String),
    ClearAccountId,
    SelectWatch {
        mac: String,
        name: String,
    },
    SetBridgeTarget {
        enabled: bool,
        host: String,
        port: u16,
        pin: String,
    },
    ForgetSession,
}
