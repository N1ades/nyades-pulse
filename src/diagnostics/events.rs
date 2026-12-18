//! Every field that reaches the application diagnostic writer is a closed enum.
//! No free-form strings or Debug values from another module are accepted.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Deserialize)]
pub(crate) enum Subsystem {
    App,
    Window,
    Settings,
    Bluetooth,
    Watch,
    Notifications,
    Alarms,
    Studio,
    Gallery,
    LiveHr,
    Interval,
    Health,
    WatchFaces,
    Weather,
    WatchMusic,
    WatchApps,
    CallPulse,
    History,
    Osc,
    Touch,
    Accelerometer,
    Calibration,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Deserialize)]
pub(crate) enum Operation {
    Startup,
    Shutdown,
    #[cfg_attr(any(feature = "study", test), allow(dead_code))]
    Panic,
    Launch,
    Load,
    Save,
    SaveAppearance,
    SaveCallPattern,
    SaveLiveHr,
    SaveLanguage,
    SaveAudioPrefs,
    Open,
    Connect,
    Pair,
    Authenticate,
    Reconnect,
    Disconnect,
    Start,
    Stop,
    Enable,
    Send,
    Receive,
    Read,
    Write,
    Sync,
    Refresh,
    Activate,
    Delete,
    Reorder,
    Install,
    Upload,
    ApplyLayout,
    AutoLayout,
    Find,
    Configure,
    ForgetSession,
    Resolve,
    OpenChannel,
    CheckWindowsPairing,
    Query,
    Bind,
    Test,
    Preview,
    Render,
    StopAcc,
    StopGyro,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Deserialize)]
pub(crate) enum Outcome {
    Started,
    Ok,
    Failed,
    Unavailable,
    Rejected,
    Timeout,
    Unverified,
    Cancelled,
    Busy,
    Disconnected,
    Skipped,
    Invalid,
    Complete,
    Pending,
    Sent,
    Acknowledged,
    Recovered,
    Defaulted,
}
impl Outcome {
    pub(crate) const fn level(self) -> &'static str {
        match self {
            Self::Failed => "ERROR",
            Self::Timeout
            | Self::Invalid
            | Self::Unavailable
            | Self::Rejected
            | Self::Unverified
            | Self::Disconnected => "WARN",
            _ => "INFO",
        }
    }
}
