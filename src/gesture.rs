//! Watch D3 wrist gesture detector (Double Twist & Double Shake) + desktop/VRChat triggers.
//!
//! Pure, allocation-free detection over Watch D3 6-DOF IMU samples (`1g = 4096` counts,
//! `gyro_res_bits` = `rad/s` per LSB with `0.001_065` fallback). Designed for crisp
//! deliberate wrist motions with strict hysteresis and cooldown so typing/waving never false-fires.

#[cfg(not(feature = "study"))]
use crate::watch::arm_api::Pair;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GestureAction {
    #[default]
    None,
    VrchatOscParam,
    VrchatMute,
    MediaPlayPause,
    MediaNext,
    RecalibrateTracker,
}

impl GestureAction {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::VrchatOscParam,
        Self::VrchatMute,
        Self::MediaPlayPause,
        Self::MediaNext,
        Self::RecalibrateTracker,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::VrchatOscParam => "osc",
            Self::VrchatMute => "mute",
            Self::MediaPlayPause => "media_play",
            Self::MediaNext => "media_next",
            Self::RecalibrateTracker => "recalibrate",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "osc" => Self::VrchatOscParam,
            "mute" => Self::VrchatMute,
            "media_play" => Self::MediaPlayPause,
            "media_next" => Self::MediaNext,
            "recalibrate" => Self::RecalibrateTracker,
            _ => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::VrchatOscParam => "VRChat OSC pulse",
            Self::VrchatMute => "VRChat mic mute",
            Self::MediaPlayPause => "Play / Pause media",
            Self::MediaNext => "Next media track",
            Self::RecalibrateTracker => "Recalibrate T-pose",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&a| a == self).unwrap_or(0);
        *Self::ALL
            .get((i + 1) % Self::ALL.len())
            .unwrap_or(&Self::None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureKind {
    DoubleTwist,
    DoubleShake,
}

impl GestureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::DoubleTwist => "Double twist",
            Self::DoubleShake => "Double shake",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GestureSettings {
    pub enabled: bool,
    pub twist_action: GestureAction,
    pub shake_action: GestureAction,
    pub osc_param: String,
    /// 20..=100 (higher = easier to trigger, lower = requires sharper flick).
    pub sensitivity_pct: u8,
}

impl Default for GestureSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            twist_action: GestureAction::MediaPlayPause,
            shake_action: GestureAction::VrchatMute,
            osc_param: "/avatar/parameters/Nyades/GestureTwist".into(),
            sensitivity_pct: 60,
        }
    }
}

impl GestureSettings {
    pub fn any_active(&self) -> bool {
        self.enabled
            && (self.twist_action != GestureAction::None
                || self.shake_action != GestureAction::None)
    }

    pub fn action_for(&self, kind: GestureKind) -> GestureAction {
        match kind {
            GestureKind::DoubleTwist => self.twist_action,
            GestureKind::DoubleShake => self.shake_action,
        }
    }
}

#[cfg(not(feature = "study"))]
#[derive(Default)]
pub struct GestureDetector {
    gyro_scale: f64,
    gyro_scale_seeded: bool,
    // Double-twist state: tracks dominant rotational axis & first flick polarity
    twist_axis: usize,
    twist_sign: i8,
    twist_first_ms: Option<u64>,
    twist_cooldown_until_ms: u64,
    // Double-shake state: tracks distinct high-g jolts away from 1g rest (re-arms on return to rest)
    shake_rearmed: bool,
    shake_peaks: u8,
    shake_last_peak_ms: Option<u64>,
    shake_cooldown_until_ms: u64,
}

#[cfg(not(feature = "study"))]
impl GestureDetector {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feeds a batch of Watch D3 IMU samples and returns at most one triggered gesture.
    pub fn ingest(&mut self, pairs: &[Pair], sensitivity_pct: u8) -> Option<GestureKind> {
        // Sensitivity 100 => easier (factor 0.72), Sensitivity 20 => stricter (factor 1.36)
        let sens = f64::from(sensitivity_pct.clamp(20, 100));
        let factor = 1.52 - sens * 0.008;
        let twist_rad_s = 3.8 * factor; // ~218 deg/s at default sensitivity=60 (factor=1.04)
        let shake_delta_g = 1.45 * factor;

        for p in pairs {
            if !self.gyro_scale_seeded {
                let res = f64::from(f32::from_bits(p.gyro_res_bits));
                self.gyro_scale = if res.is_finite() && (1e-5..=5e-2).contains(&res) {
                    res
                } else {
                    0.001_065
                };
                self.gyro_scale_seeded = true;
            }
            let t = p.utc_ms;

            // ── 1. Double wrist twist (two opposite-polarity rotational peaks within 110..700 ms) ──
            let g = [
                f64::from(p.gyro[0]) * self.gyro_scale,
                f64::from(p.gyro[1]) * self.gyro_scale,
                f64::from(p.gyro[2]) * self.gyro_scale,
            ];
            let (dom_axis, dom_val) = g
                .iter()
                .copied()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap_or((0, 0.0));

            if t >= self.twist_cooldown_until_ms && dom_val.abs() >= twist_rad_s {
                let sign = if dom_val > 0.0 { 1i8 } else { -1i8 };
                match self.twist_first_ms {
                    Some(first_t) if t.saturating_sub(first_t) > 720 => {
                        self.twist_axis = dom_axis;
                        self.twist_sign = sign;
                        self.twist_first_ms = Some(t);
                    }
                    Some(first_t)
                        if t.saturating_sub(first_t) >= 110
                            && dom_axis == self.twist_axis
                            && sign == -self.twist_sign =>
                    {
                        self.twist_first_ms = None;
                        self.twist_cooldown_until_ms = t.saturating_add(1300);
                        self.shake_cooldown_until_ms = t.saturating_add(900);
                        self.shake_peaks = 0;
                        return Some(GestureKind::DoubleTwist);
                    }
                    None => {
                        self.twist_axis = dom_axis;
                        self.twist_sign = sign;
                        self.twist_first_ms = Some(t);
                    }
                    _ => {}
                }
            }

            // ── 2. Double wrist shake (two distinct high-g jolts away from 1g rest within 110..650 ms) ──
            let acc_g = [
                f64::from(p.acc[0]) / 4096.0,
                f64::from(p.acc[1]) / 4096.0,
                f64::from(p.acc[2]) / 4096.0,
            ];
            let mag_g = (acc_g[0] * acc_g[0] + acc_g[1] * acc_g[1] + acc_g[2] * acc_g[2]).sqrt();
            let excess_g = (mag_g - 1.0).abs();
            if excess_g < shake_delta_g * 0.5 {
                self.shake_rearmed = true;
            } else if t >= self.shake_cooldown_until_ms
                && self.shake_rearmed
                && excess_g >= shake_delta_g
            {
                self.shake_rearmed = false;
                match self.shake_last_peak_ms {
                    Some(last_t) if t.saturating_sub(last_t) > 650 => {
                        self.shake_peaks = 1;
                        self.shake_last_peak_ms = Some(t);
                    }
                    Some(last_t) if t.saturating_sub(last_t) >= 110 => {
                        self.shake_peaks = self.shake_peaks.saturating_add(1);
                        self.shake_last_peak_ms = Some(t);
                        if self.shake_peaks >= 2 {
                            self.shake_peaks = 0;
                            self.shake_last_peak_ms = None;
                            self.shake_cooldown_until_ms = t.saturating_add(1500);
                            self.twist_cooldown_until_ms = t.saturating_add(900);
                            self.twist_first_ms = None;
                            return Some(GestureKind::DoubleShake);
                        }
                    }
                    None => {
                        self.shake_peaks = 1;
                        self.shake_last_peak_ms = Some(t);
                    }
                    _ => {}
                }
            }
        }
        None
    }
}

/// Sends a Windows virtual media key (`Play/Pause` or `Next Track`) via `user32::keybd_event`.
/// Only called in production when the user explicitly enabled wrist gesture triggers.
#[cfg(not(feature = "study"))]
pub fn send_media_key(action: GestureAction) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
    }
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    let vk: u8 = match action {
        GestureAction::MediaPlayPause => 0xB3, // VK_MEDIA_PLAY_PAUSE
        GestureAction::MediaNext => 0xB0,      // VK_MEDIA_NEXT_TRACK
        _ => return,
    };
    unsafe {
        keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY, 0);
        keybd_event(vk, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
    }
}

#[cfg(feature = "study")]
pub fn send_media_key(_action: GestureAction) {}

#[cfg(all(test, not(feature = "study")))]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sample(utc_ms: u64, acc: [i16; 3], gyro: [i16; 3]) -> Pair {
        Pair {
            session: 1,
            stream: 1,
            sequence: utc_ms,
            received: Instant::now(),
            tick: utc_ms,
            utc_ms,
            gyro_tick: utc_ms,
            gyro_utc_ms: utc_ms,
            batch_index: 0,
            batch_count: 1,
            acc,
            gyro,
            gyro_res_bits: 0.001_f32.to_bits(),
        }
    }

    #[test]
    fn double_twist_detects_cleanly_and_ignores_single_or_gentle_motion() {
        let mut det = GestureDetector::default();
        // Gentle motion never triggers
        for t in (0..2000).step_by(20) {
            assert_eq!(det.ingest(&[sample(t, [0, 4096, 0], [800, -400, 300])], 60), None);
        }
        // Single sharp twist does not trigger
        assert_eq!(det.ingest(&[sample(2100, [0, 4096, 0], [4500, 0, 0])], 60), None);
        // Same-direction continuation does not trigger
        assert_eq!(det.ingest(&[sample(2280, [0, 4096, 0], [4600, 0, 0])], 60), None);
        // Opposite-direction return twist within window triggers cleanly
        assert_eq!(
            det.ingest(&[sample(2360, [0, 4096, 0], [-4500, 0, 0])], 60),
            Some(GestureKind::DoubleTwist)
        );
        // Cooldown prevents immediate double-fire
        assert_eq!(det.ingest(&[sample(2600, [0, 4096, 0], [5000, 0, 0])], 60), None);
        assert_eq!(det.ingest(&[sample(2800, [0, 4096, 0], [-5000, 0, 0])], 60), None);
    }

    #[test]
    fn double_shake_triggers_on_two_sharp_jolts() {
        let mut det = GestureDetector::default();
        assert_eq!(det.ingest(&[sample(100, [0, 4096, 0], [0, 0, 0])], 60), None);
        assert_eq!(det.ingest(&[sample(140, [0, 12000, 0], [0, 0, 0])], 60), None);
        assert_eq!(det.ingest(&[sample(260, [0, 4096, 0], [0, 0, 0])], 60), None);
        assert_eq!(
            det.ingest(&[sample(320, [0, 12500, 0], [0, 0, 0])], 60),
            Some(GestureKind::DoubleShake)
        );
    }
}
