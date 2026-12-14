//! Test-build-only movement data. No arbitrary payloads, strings, or identifiers.
use serde_json::json;

pub(super) fn batch(link: u64, stream: u64, index: usize, tick: u64, watch_ms: u64, axes: &[[i16; 3]]) -> Option<String> {
    let sensor = ["acc", "gyro"].get(index)?;
    if axes.is_empty() || axes.len() > 64 { return None; }
    Some(json!({"schema":1,"kind":"d3_batch","link_generation":link,"stream_generation":stream,
        "sensor":sensor,"tick":tick,"watch_utc_ms":watch_ms,"samples":axes}).to_string())
}

#[cfg(all(feature = "vr-diagnostic-capture", not(any(test, feature = "study"))))]
mod capture {
    use super::*;
    use crate::{elbow::temporal::Frame, vr_source::Pose, ui::Page};

    pub(crate) fn sensor(link: u64, stream: u64, index: usize, tick: u64, watch_ms: u64, axes: &[[i16; 3]]) {
        if let Some(line) = batch(link, stream, index, tick, watch_ms, axes) {
            super::super::enqueue_replay(line);
        }
    }

    pub(crate) fn paired(link: u64, stream: u64, end_seq: u64, count: usize, acc_tick: u64, gyro_tick: u64) {
        super::super::enqueue_replay(json!({"schema":1,"kind":"d3_paired","link_generation":link,
            "stream_generation":stream,"end_sequence":end_seq,"count":count,
            "acc_tick":acc_tick,"gyro_tick":gyro_tick}).to_string());
    }

    pub(crate) fn optical(left: bool, p: Pose) {
        super::super::enqueue_replay(json!({"schema":1,"kind":"optical","left":left,
            "origin_generation":p.epoch,"age_us":p.at.elapsed().as_micros() as u64,
            "head":p.head,"hand":p.hand,"right":p.right,"up":p.up,"forward":p.forward}).to_string());
    }

    pub(crate) fn estimate(f: Frame, variant: u8, now: std::time::Instant) {
        let age = |at| now.checked_duration_since(at).map(|d| d.as_micros() as u64);
        let views = f.diagnostic.views.map(|v| json!({"state":format!("{:?}",v.state),
            "shoulder":v.shoulder,"elbow":v.point,"spread_m":v.spread_m,
            "oldest_input_age_us":v.oldest.and_then(age),
            "choices":&v.choices[..usize::from(v.n).min(v.choices.len())]}));
        super::super::enqueue_replay(json!({"schema":1,"kind":"preview_estimate",
            "left":f.diagnostic.side,"origin_generation":f.diagnostic.epoch,"variant":variant,
            "scene":format!("{:?}",f.status),"d3_age_us":f.diagnostic.d3_at.and_then(age),
            "valid_for_vr_output":false,"views":views}).to_string());
    }

    pub(crate) fn lifecycle(line: Option<u32>, column: Option<u32>) {
        let kind = if line.is_some() { "rust_panic" } else { "capture_start" };
        super::super::enqueue_replay(json!({"schema":1,"kind":kind,
            "app_version":env!("CARGO_PKG_VERSION"),"source_line":line,"source_column":column,
            "dashboard_feature":cfg!(feature="vr-dashboard"),"motion_capture":true,"elbow_diagnostic_transport":cfg!(feature="elbow-diagnostic-transport")}).to_string());
    }

    #[derive(Debug)]
    pub(crate) enum StartGate { NoSide, Busy, NoWaist, NoWatch, SensorsUnavailable }

    pub(crate) fn preview_gate(state: StartGate, left: Option<bool>, variant: u8) {
        super::super::enqueue_replay(json!({"schema":1,"kind":"preview_start_denied",
            "left":left,"variant":variant,"cause":format!("{state:?}")}).to_string());
    }

    pub(crate) fn preview_stop(why: &'static str, left: Option<bool>) {
        let cause = match why {
            "Preview left the foreground. Start again to resume." => "foreground_lost",
            "The watch is closing its sensor stream." => "watch_closing",
            "The D3 connection changed. Start again to resume." => "watch_link_changed",
            "Changed view. Waiting for the watch to stop." => "variant_changed",
            "D3 is no longer available. Start again when connected." => "watch_unavailable",
            "The D3 stream changed. Start again to resume." => "watch_stream_changed",
            "The D3 stream stopped." => "watch_stopped",
            "The watch did not confirm both sensors." => "start_not_confirmed",
            "D3 readings went stale. Start again to resume." => "watch_stale",
            "Sensor or tracking origin changed. Start again." => "estimator_input_changed",
            "The preview changed. No new watch request was made." => "preview_changed",
            "The watch is busy. Start again when connected." => "watch_busy",
            "Stopped by user. Local diagnostic log stays on this PC." => "user_stop",
            "Preview closed." => "preview_closed",
            "SteamVR input off" => "steamvr_off",
            "Open SteamVR yourself to continue" => "runtime_missing",
            "Waiting for SteamVR tracking" => "runtime_starting",
            "Headset pose unavailable" => "head_missing",
            "Selected controller pose unavailable" => "hand_missing",
            "No fresh SteamVR pose" => "optical_stale",
            "SteamVR or tracking origin changed. Start again." => "origin_or_runtime_changed",
            "SteamVR input unavailable" => "optical_failed",
            _ => "unspecified",
        };
        super::super::enqueue_replay(json!({"schema":1,"kind":"preview_stop",
            "left":left,"cause":cause}).to_string());
    }


    pub(crate) fn motion_rejected(link: u64, stream: u64, bytes: usize) {
        super::super::enqueue_replay(json!({"schema":1,"kind":"d3_malformed_batch",
            "link_generation":link,"stream_generation":stream,"bytes":bytes}).to_string());
    }

    pub(crate) fn page(from: Page, to: Page) {
        if from == to { return; }
        super::super::enqueue_replay(json!({"schema":1,"kind":"page_changed",
            "from":format!("{from:?}"),"to":format!("{to:?}")}).to_string());
    }
}

#[cfg(all(feature = "vr-diagnostic-capture", not(any(test, feature = "study"))))]
pub(crate) use capture::*;

