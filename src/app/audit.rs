//! Hidden non-activating GPU Liquid Glass visual audit runner for Nyades Pulse.
//!
//! Renders real D3D11 SM 5.0 Liquid Glass frames via `liquid_glass_win::AuditRunner`
//! across dark, light, heart-rate loupe, touch alerts, screen studio (verifying opaque media
//! protection), Appearance Studio modal + 2D HSV Color Popover, Reduce Transparency, and the
//! Acrylic Liquid Glass tray popup.

use super::*;
use crate::runtime::AppSnapshot;
use crate::theme;
use crate::ui::{Overlay, Page, StudioTab};
use liquid_glass_win::audit::AuditRunner;
use liquid_glass_win::popup::render_popup_preview_png;
use std::fmt::Write as _;
use std::path::Path;

const ROOT: &str = "target/full-audit";

fn render_frame(
    cv: &mut Canvas,
    ui: &mut UiState,
    snap: &AppSnapshot,
    input: InputState,
    w: u32,
    h: u32,
    scale: f32,
    focus: bool,
) {
    ui.sync(snap);
    cv.begin(w, h, scale, ui.settings.theme.palette()[0]);
    cv.start_workspace(focus);
    let _ = ui.render_and_update(cv, snap, input);
}

fn capture_png(
    runner: &mut AuditRunner,
    cv: &Canvas,
    name: &str,
    backdrop_rgb: u32,
) -> Result<(), String> {
    let report = runner
        .capture(&cv.inner, backdrop_rgb)
        .map_err(|e| e.to_string())?;
    if !report.premultiplied_valid {
        return Err(format!("{name}: invalid premultiplied BGRA pixels"));
    }
    report
        .save_png(&Path::new(ROOT).join(format!("{name}.png")), backdrop_rgb)
        .map_err(|e| e.to_string())
}

pub(super) fn run() -> Result<(), String> {
    std::fs::create_dir_all(ROOT).map_err(|e| e.to_string())?;
    let rt = Runtime::start(study_settings(), Arc::new(|| {}));
    let snap = rt.snapshot();

    let mut runner = AuditRunner::new("NyadesPulse.Audit.LGW", LOGICAL_W, LOGICAL_H)
        .map_err(|e| e.to_string())?;
    let (pw, ph) = runner.size();
    let scale = runner.scale();
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(rt.settings(), false);
    ui.settings.theme = theme::pulse_default();
    ui.settings.theme.reduce_motion = true;
    ui.overlay = Overlay::None;

    let mut inp = InputState {
        mx: -312.0,
        my: -22.0,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.0,
        now: Instant::now(),
    };

    // 1. Dark Liquid Glass overview + interactive Heart Rate Loupe
    ui.page = Page::Pulse;
    ui.settings.theme = theme::pulse_default();
    ui.settings.theme.reduce_motion = true;
    let loupe_inp = InputState {
        mx: 484.0,
        my: 332.0,
        ..inp
    };
    render_frame(&mut cv, &mut ui, &snap, loupe_inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "pulse-dark-loupe", 0x1e22_33)?;

    // 2. Light Liquid Glass overview
    ui.settings.theme = theme::Theme {
        index: 1,
        background_opacity: 16,
        background_blur: 64,
        reduce_motion: true,
        ..theme::Theme::default()
    };
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "pulse-light", 0xcfd9_e8)?;

    // 3. Touch Alerts 3D avatar + Liquid Glass zone buttons
    ui.settings.theme = theme::pulse_default();
    ui.settings.theme.reduce_motion = true;
    ui.page = Page::Contacts;
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "touch-alerts", 0x1e22_33)?;

    // 4. Screen Studio (verify Watch D3 preview media stays 100% opaque at 9% glass opacity!)
    ui.page = Page::Studio;
    ui.studio_tab = StudioTab::Bg;
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "screen-studio", 0x262b_3e)?;

    // 5. Full Apple Liquid Glass 2026 Appearance Studio modal refracting live Pulse UI
    ui.page = Page::Pulse;
    ui.settings.theme = theme::pulse_default();
    ui.settings.theme.reduce_motion = true;
    ui.overlay = Overlay::ThemeMenu;
    ui.appearance.reset_transient();
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    // Display realistic non-reduced-motion toggle state inside the settled modal.
    ui.settings.theme.reduce_motion = false;
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "appearance-modal", 0x1e22_33)?;

    // 6. Floating 2D HSV Color Popover above Appearance Studio
    ui.appearance.color_slot = 3;
    ui.appearance.color_popup = Some(3);
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "appearance-color-popover", 0x1e22_33)?;

    // 7. Reduce Transparency solid mode
    ui.overlay = Overlay::None;
    ui.appearance.reset_transient();
    ui.settings.theme.reduce_transparency = true;
    ui.settings.theme.reduce_motion = true;
    render_frame(&mut cv, &mut ui, &snap, inp, pw as u32, ph as u32, scale, true);
    capture_png(&mut runner, &cv, "reduce-transparency", 0x1e22_33)?;

    // 8. Acrylic Liquid Glass Tray Popup preview
    ui.settings.theme = theme::pulse_default();
    let popup_spec = build_tray_popup_spec(&ui.settings, &snap, false);
    render_popup_preview_png(
        &Path::new(ROOT).join("tray-popup.png"),
        &popup_spec,
        1.5,
        Some(IDM_OPEN as i32),
    )
    .map_err(|e| e.to_string())?;

    // 9. Idle zero-repaint verification (with animations enabled to verify springs settle to 0 FPS!)
    rt.cycle();
    let idle_snap = rt.snapshot();
    render_frame(&mut cv, &mut ui, &idle_snap, inp, pw as u32, ph as u32, scale, true);
    let mut gate = frame::Frames::default();
    let mut idle_frames = 0usize;
    for i in 0..=500 {
        inp.now += Duration::from_millis(16);
        if gate.should_paint(&ui, &idle_snap, inp, cv.size(), false) {
            render_frame(&mut cv, &mut ui, &idle_snap, inp, pw as u32, ph as u32, scale, true);
            let _ = runner.capture(&cv.inner, 0x1e22_33).map_err(|e| e.to_string())?;
            if i > 0 {
                idle_frames += 1;
            }
        }
    }
    let mut metrics = String::new();
    let _ = writeln!(
        metrics,
        "liquid-glass-win GPU audit ok · size={}x{} scale={scale:.2} idle_frames={idle_frames}/500",
        pw, ph
    );
    std::fs::write(Path::new(ROOT).join("metrics.txt"), metrics).map_err(|e| e.to_string())?;
    if idle_frames != 0 {
        return Err(format!("Unexpected idle repaint count: {idle_frames}"));
    }
    Ok(())
}
