//! Native profiler, confined to a cloaked, no-activate pair of test HWNDs.
//! No runtime, D3 access, desktop readback or OS input injection.
use super::*;
#[cfg(all(feature="rust-glass-ui",not(feature="study")))] mod studio_fixture;
#[cfg(all(feature="rust-glass-ui",not(feature="study")))] mod touch_fixture;
#[cfg(all(feature="rust-glass-ui",feature="arm-calibration",not(feature="study")))] mod arm_fixture;
#[cfg(all(feature="rust-glass-ui",feature="arm-calibration",not(feature="study")))] mod auto_fixture;
#[cfg(all(feature="rust-glass-ui",not(feature="study")))] mod history_fixture;
use crate::{runtime::AppSnapshot, ui::Page};
use std::fmt::Write as _;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> H;
    fn GetThreadTimes(
        h: H,
        created: *mut u64,
        exit: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetSystemMetrics(i: i32) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
}
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}
#[test]
fn desktop_material_accepts_the_native_contract_or_is_fully_opaque() -> Result<(), String> {
    let s = Surface::new(220, 108, &WorkArea::default(), true)?;
    assert_eq!(unsafe { GetWindowLongW(s.hwnd, -20) } & 0x80000, 0);
    println!("material={}", s.layered);
    assert_eq!(s.layered, s.scene.is_some());
    assert_eq!(
        unsafe { GetWindowLongW(s.hwnd, -20) } as u32 & NO_REDIRECTION != 0,
        s.layered
    );
    let mut dib = Dib::new(1, 1)?;
    dib.write(&[0x44ff7744], false)?;
    assert_eq!(dib.pixels()[0], 0xffff7744);
    Ok(())
}

fn cpu_ms() -> f64 {
    let (mut a, mut b, mut c, mut d) = (0, 0, 0, 0);
    assert_ne!(
        unsafe { GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut c, &mut d) },
        0
    );
    (c + d) as f64 / 10000.
}
fn cloak(s: &mut Surface) {
    let h = s.hwnd;
    let on = 1u32;
    unsafe {
        let ex = GetWindowLongW(h, -20);
        let _ = SetWindowLongW(h, -20, (ex & !0x40000) | 0x08000080);
        // DWMWA_CLOAK is mandatory: the real DWM composes, but nobody sees a test overlay.
        assert_eq!(DwmSetWindowAttribute(h, 13, (&raw const on).cast(), 4), 0);
        let _ = ShowWindow(h, 4);
        let mut got = 0;
        assert_eq!(DwmGetWindowAttribute(h, 14, &mut got, 4), 0);
        assert_ne!(got, 0);
        assert_ne!(GetForegroundWindow(), h);
    }
    s.visible = true;
}
fn summary(name: &str, times: &mut [f64], out: &mut String) {
    times.sort_by(f64::total_cmp);
    let at = |q: usize| times[(q * times.len()).div_ceil(100).saturating_sub(1)];
    let _ = writeln!(
        out,
        "{name} n={} p50={:.3} p95={:.3} max={:.3}ms over_16.67={} over_33={}",
        times.len(),
        at(50),
        at(95),
        at(100),
        times.iter().filter(|x| **x > 16.667).count(),
        times.iter().filter(|x| **x > 33.).count()
    );
}
#[test]
#[ignore = "Explicit native compositor measurement, test-only, release mode"]
fn desktop_bench() -> Result<(), String> {
    config::AUDIT.store(true, Ordering::Relaxed);
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut comp = 0;
    assert_eq!(unsafe { DwmIsCompositionEnabled(&mut comp) }, 0);
    assert_ne!(comp, 0);
    let mut area = WorkArea::default();
    assert_ne!(
        unsafe { SystemParametersInfoW(0x0030, 0, &raw mut area, 0) },
        0
    );
    let dpi = unsafe { GetDpiForSystem() };
    let scale = fit_scale(dpi as f32, area.right - area.left, area.bottom - area.top);
    let w = (LOGICAL_W * scale).round() as usize;
    let h = (LOGICAL_H * scale).round() as usize;
    let mut back = Surface::new(w, h, &area, true)?;
    let mut s = Surface::new(w, h, &area, true)?;
    cloak(&mut back);
    cloak(&mut s);
    let mut bg = Canvas::new()?;
    bg.begin(w as u32, h as u32, scale, 0x353544);
    for i in 0..96 {
        bg.fill(
            crate::canvas::Rect::new(i as f32 * 11., 0., 5., 700.),
            if i < 64 { 0xff92cc } else { 0x4c90ee },
            255,
        );
    }
    back.present(&bg)?;
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    let mut snap = AppSnapshot::default();
    snap.watch.link = crate::watch::LinkState::Disconnected("BT auth mismatch (simulated)".into());
    let mut out = format!(
        "build={} desktop={}x{} dpi={} window_dpi={} scale={} client={}x{} dwm_enabled={} cloaked=true\n",
        env!("CARGO_PKG_VERSION"),
        unsafe { GetSystemMetrics(0) },
        unsafe { GetSystemMetrics(1) },
        dpi,
        unsafe { GetDpiForWindow(s.hwnd) },
        scale,
        w,
        h,
        comp
    );
    let mut inp = InputState {
        mx: -10.,
        my: -10.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now: Instant::now(),
    };
    let _ = writeln!(
        out,
        "Native host brush + DXGI swapchain accepted = {}",
        s.layered
    );
    let mut frame = |s: &mut Surface,
                     ui: &mut UiState,
                     mut input: InputState,
                     barrier: bool|
     -> Result<[f64; 3], String> {
        let a = Instant::now();
        input.now = a;
        ui.sync(&snap);
        cv.begin(w as u32, h as u32, scale, ui.settings.theme.palette()[0]);
        assert!(matches!(
            ui.render_and_update(&mut cv, &snap, input),
            UiAction::None
        ));
        let b = Instant::now();
        s.present(&cv)?;
        let c = Instant::now();
        if barrier {
            assert_eq!(unsafe { DwmFlush() }, 0);
        }
        Ok([
            (b - a).as_secs_f64() * 1000.,
            (c - a).as_secs_f64() * 1000.,
            a.elapsed().as_secs_f64() * 1000.,
        ])
    };
    let _ = writeln!(
        out,
        "first_frame [raster,through_submit,through_flush_ms]={:.3?}",
        frame(&mut s, &mut ui, inp, true)?
    );
    let mut warmed = Vec::new();
    let idle_start = Instant::now();
    let cpu0 = cpu_ms();
    let mut frames = frame::Frames::default();
    while idle_start.elapsed() < Duration::from_secs(2) {
        let Some((q, _)) = s.poll(&mut ui, scale) else {
            return Err("unexpected quit".into());
        };
        let q = InputState {
            mx: -10.,
            my: -10.,
            ..q
        };
        if frames.should_paint(&ui, &snap, q, (w, h), std::mem::take(&mut s.dirty)) {
            warmed.push(frame(&mut s, &mut ui, q, false)?[1]);
        }
        s.wait(frame::Frames::wait_for(&ui));
    }
    let idle = idle_start.elapsed().as_secs_f64();
    let _ = writeln!(
        out,
        "idle_offline {:.2}s UI thread {:.2}% of one core, {} frames submitted",
        idle,
        (cpu_ms() - cpu0) / 10. / idle,
        warmed.len()
    );
    summary("idle_work", &mut warmed, &mut out);
    for mode in [
        "hover",
        "Pulse-Touch",
        "hue",
        "clear-Pulse-Touch",
        "opaque-Pulse-Touch",
    ] {
        let mut timings = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        if mode.starts_with("clear") {
            ui.settings.theme.background_opacity = 20;
        }
        if mode.starts_with("opaque") {
            ui.settings.theme.reduce_transparency = true;
        }
        for step in 0..if mode == "hover" { 72 } else { 24 } {
            inp.mx = if step % 2 == 0 { 434. } else { 322. };
            inp.my = 40.;
            if mode == "hue" {
                ui.settings.theme.hue_shift = (step * 7) as i16;
            }
            if mode.ends_with("Touch") {
                ui.page = if step % 2 == 0 {
                    Page::Contacts
                } else {
                    Page::Pulse
                };
            }
            let values = frame(&mut s, &mut ui, inp, true)?;
            for i in 0..3 {
                timings[i].push(values[i]);
            }
            timings[3].push(values[1] - values[0]);
        }
        for (i, col) in [
            "raster",
            "through_submit",
            "through_DwmFlush",
            "submit_only",
        ]
        .iter()
        .enumerate()
        {
            summary(&format!("{mode}/{col}"), &mut timings[i], &mut out);
        }
    }
    assert_ne!(unsafe { GetForegroundWindow() }, s.hwnd);
    assert_ne!(unsafe { GetForegroundWindow() }, back.hwnd);
    println!("{out}");
    std::fs::create_dir_all("target/audit").map_err(|e| e.to_string())?;
    std::fs::write(
        format!("target/audit/bench-{}.txt", env!("CARGO_PKG_VERSION")),
        out,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
