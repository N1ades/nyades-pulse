//! Compact always-on-top Liquid Glass Mini-Widget (`228 × 56` DIP floating capsule)
//! powered by `liquid-glass-win::MiniWidgetHandle`.
//!
//! Left-drag moves anywhere on screen, double-click opens the main window, and right-click closes.

use crate::canvas::{Canvas, Font, Rect};
use crate::runtime::Runtime;
use crate::theme;
use liquid_glass_win::mini_widget::{MiniWidgetConfig, MiniWidgetHandle};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const W_DIP: f32 = 228.0;
const H_DIP: f32 = 56.0;

static HANDLE: Mutex<Option<MiniWidgetHandle>> = Mutex::new(None);

pub(crate) fn is_open() -> bool {
    HANDLE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(MiniWidgetHandle::is_open))
        .unwrap_or(false)
}

pub(crate) fn close() {
    if let Ok(mut g) = HANDLE.lock()
        && let Some(handle) = g.take()
    {
        handle.close();
    }
}

pub(crate) fn toggle(rt: &Arc<Runtime>, on_open_main: Arc<dyn Fn() + Send + Sync>) {
    if is_open() {
        close();
        return;
    }
    let rt2 = Arc::clone(rt);
    let mut cfg = MiniWidgetConfig::capsule("Nyades Pulse Mini", "NyadesPulse.MiniWidget.01");
    cfg.width_dip = W_DIP;
    cfg.height_dip = H_DIP;
    cfg.refresh_interval = Duration::from_millis(120);

    let spawn_res = MiniWidgetHandle::spawn(
        cfg,
        move |lg_cv, pw, ph, scale| {
            let cfg = rt2.settings();
            let snap = rt2.snapshot();
            render_mini_capsule(lg_cv, pw, ph, scale, &cfg.theme, &snap);
        },
        move || on_open_main(),
    );
    if let Ok(handle) = spawn_res
        && let Ok(mut g) = HANDLE.lock()
    {
        *g = Some(handle);
    }
}

fn render_mini_capsule(
    cv: &mut liquid_glass_win::Canvas,
    pw: u32,
    ph: u32,
    scale: f32,
    th: &theme::Theme,
    snap: &crate::runtime::AppSnapshot,
) {
    let [bg, panel, fg, accent] = th.palette();
    let dark = theme::is_dark(panel);
    let fg = theme::legible(fg, &[panel, bg]);
    let accent = theme::legible(accent, &[panel, bg]);
    let ok = theme::legible(if dark { 0x69e1_ac } else { 0x0867_42 }, &[panel, bg]);
    let signal = theme::legible(if dark { 0xff6b_82 } else { 0xc925_42 }, &[panel, bg]);
    let muted = theme::legible(theme::blend(panel, fg, 0.76), &[panel, bg]);
    let alpha: u8 = if th.reduce_transparency {
        255
    } else {
        (175.0 + f32::from(th.background_opacity) * 0.72).clamp(175.0, 248.0) as u8
    };

    cv.begin(pw, ph, scale, bg);
    cv.clear_transparent();

    let shell = Rect::new(1.5, 1.5, W_DIP - 3.0, H_DIP - 3.0);
    cv.rounded(shell, 26.5, panel, alpha);
    cv.ring(shell, 26.5, 1.2, theme::blend(panel, fg, 0.28));

    let cw = snap.watch.link.connected();
    let live = snap.hr.live && snap.hr.bpm > 0 && cw.is_some();

    // Pulsing heart / status dot
    let dot_r = if live && snap.hr.beat_pulse && !th.reduce_motion {
        6.0
    } else {
        4.6
    };
    let dot_col = if live {
        signal
    } else if cw.is_some() {
        ok
    } else {
        muted
    };
    cv.dot(22.0, H_DIP * 0.5, dot_r, dot_col);

    // BPM / status readout
    let semi = Canvas::map_font(Font::Semibold);
    if live {
        let bpm_s = snap.hr.bpm.to_string();
        cv.text(semi, 24.0, 35.0, 14.0, fg, &bpm_s);
        let bw = cv.measure(semi, 24.0, &bpm_s);
        cv.text(semi, 11.0, 38.0 + bw, 24.5, muted, "BPM");
    } else if cw.is_some() {
        cv.text(semi, 14.5, 35.0, 19.0, fg, "Watch D3");
    } else {
        cv.text(semi, 14.5, 35.0, 19.0, muted, "Offline");
    }

    // Mini sparkline (last 20 samples)
    let hist = &snap.hr.history;
    if hist.len() >= 2 && live {
        let start = hist.len().saturating_sub(20);
        let slice = &hist[start..];
        let min_b = slice.iter().map(|p| p.0).min().unwrap_or(60);
        let max_b = slice.iter().map(|p| p.0).max().unwrap_or(100).max(min_b + 8);
        let span = f32::from(max_b - min_b);
        let mut pts = Vec::with_capacity(slice.len());
        let gx = 114.0f32;
        let gw = 58.0f32;
        let gy = 14.0f32;
        let gh = 28.0f32;
        for (i, &(b, _)) in slice.iter().enumerate() {
            let x = gx + gw * (i as f32 / (slice.len() - 1) as f32);
            let frac = (f32::from(b.saturating_sub(min_b)) / span).clamp(0.0, 1.0);
            let y = gy + gh * (1.0 - frac);
            pts.push((x, y));
        }
        cv.polyline(&pts, 2.0, accent, false);
    }

    // Battery pill right
    if let Some(bat) = cw.and_then(|w| w.battery) {
        let bs = format!("{bat}%");
        let w_txt = cv.measure(semi, 12.0, &bs);
        cv.text(semi, 12.0, W_DIP - 16.0 - w_txt, 21.0, ok, &bs);
    }
}
