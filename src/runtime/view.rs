//! UI boundary shared by native transports and in-memory study.
use crate::{contact::ContactStatus, osc::ChannelView, watch::WatchSnapshot};
use std::time::Instant;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HrSnapshot {
    /// Time since receipt on this PC, not the watch measurement timestamp.
    pub age_seconds: Option<u32>,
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
    pub beat_pulse: bool,
    pub history: Vec<(u16, u16)>,
}

#[derive(Clone, Debug, Default)]
pub struct Feedback {
    pub status: ContactStatus,
    pub observed: Option<(usize, f32, Instant)>,
    pub cooldown_ms: u64,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackerSnapshot {
    pub enabled: bool,
    pub steamvr_connected: bool,
    pub driver_installed: bool,
    pub driver_active: bool,
    pub has_head: bool,
    pub has_left_ctrl: bool,
    pub has_right_ctrl: bool,
    pub has_waist: bool,
    pub watch_imu_active: bool,
    pub watch_imu_aligned: bool,
    pub watch_gyro_active: bool,
    pub publishing_left: bool,
    pub publishing_right: bool,
    pub tpose_countdown: Option<u8>,
    pub driver_v2_qpc: bool,
    pub learned_watch_axis: Option<[i16; 3]>,
    pub calibrated_arm: Option<(u16, u16, u16, Option<[i16; 3]>)>,
    pub calibration_seq: u64,
    pub last_gesture: Option<String>,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct AppSnapshot {
    pub hr: HrSnapshot,
    pub watch: WatchSnapshot,
    pub tracker: TrackerSnapshot,
    pub vrchat_running: bool,
    pub legacy_error: bool,
    pub feedback: Feedback,
    pub pkt_per_sec: f32,
    pub channels: Vec<ChannelView>,
    pub chatbox_preview: String,
    pub notice_seq: u64,
    pub notice: String,
}

impl AppSnapshot {
    pub fn tray_tooltip(&self) -> String {
        if cfg!(feature = "study") {
            return "Nyades Pulse · Simulation · No devices connected".into();
        }
        let ble = crate::ble_hr::snapshot();
        let bat = self
            .watch
            .link
            .connected()
            .and_then(|w| w.battery)
            .or(ble.battery)
            .map_or_else(String::new, |b| format!(" · Bat {b}%"));
        if self.hr.live && self.hr.bpm > 0 {
            let vrc = if self.vrchat_running {
                " · VRChat"
            } else {
                ""
            };
            format!("Nyades Pulse — {} BPM{bat}{vrc}", self.hr.bpm)
        } else if let Some(w) = self.watch.link.connected() {
            let name = if w.name.is_empty() { "Huawei Watch" } else { w.name.as_str() };
            format!("Nyades Pulse — {name} linked{bat}")
        } else if ble.connected {
            format!("Nyades Pulse — {} linked{bat}", ble.device_name)
        } else {
            "Nyades Pulse — Waiting for watch".into()
        }
    }
}
