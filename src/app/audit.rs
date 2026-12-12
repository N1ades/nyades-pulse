//! Same renderer and hidden no-activate Surface. No capture, application
//! runtime, user settings or real external services. Read only our GPU layer.
use super::*;
use crate::{
    runtime::AppSnapshot,
    ui::{Overlay, Page, StudioTab},
};
use std::fmt::Write as _;
use std::path::Path;
const ROOT: &str = "target/full-audit";
fn bgra(name: &str, data: &[u32]) -> Result<(), String> {
    let bytes = unsafe {
        std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data))
    };
    std::fs::write(Path::new(ROOT).join(format!("{name}.bgra")), bytes).map_err(|e| e.to_string())
}
fn snap(name: &str, cv: &mut Canvas, win: &mut native::Surface, raw: bool) -> Result<(), String> {
    let mut px = win.probe(cv, true)?;
    #[cfg(feature="rust-glass-study")]
    {
        let expected=(cv.glass[4]*255.).round() as u32;
        let mut bare=0;
        for (i,&v) in px.iter().enumerate() {
            let a=v>>24;
            if [v&255,v>>8&255,v>>16&255].iter().any(|&v|v>a){
                return Err(format!("{name}: not premultiplied at {i}"));
            }
            if a==expected || ((1..255).contains(&expected) && a.abs_diff(expected)==1) {bare+=1;}
            if (expected==255 && a!=255) || (expected==0 && cv.pixels()[i]>>24==0 && a==255){
                return Err(format!("{name}: opaque matte or invalid endpoint at {i}"));
            }
        }
        if bare < px.len()/4 {return Err(format!("{name}: unexpected matte {bare}/{} at alpha={expected}",px.len()));}
    }
    if raw {
        bgra(name, &px)?;
    }
    if !name.starts_with("uv-") {
        let bg = if cv.glass[3] > 0.5 {
            0x343546u32
        } else {
            0xdde7f5
        };
        for v in &mut px {
            let inv = 255 - (*v >> 24);
            let chan =
                |k: u32| (((*v >> k) & 255) + (((bg >> k) & 255) * inv + 127) / 255).min(255) << k;
            *v = chan(0) | chan(8) | chan(16) | 0xff000000;
        }
        cv.save_composite(&Path::new(ROOT).join(format!("{name}.bmp")), px)?;
    }
    Ok(())
}
fn render(
    cv: &mut Canvas,
    ui: &mut UiState,
    s: &AppSnapshot,
    input: InputState,
    scale: f32,
    focus: bool,
) {
    ui.sync(s);
    cv.begin(
        (LOGICAL_W * scale) as u32,
        (LOGICAL_H * scale) as u32,
        scale,
        ui.settings.theme.palette()[0],
    );
    cv.start_workspace(focus);
    let _ = ui.render_and_update(cv, s, input);
    #[cfg(feature = "rust-glass-study")]
    {
        cv.glass[17] = 1.;
    }
}
#[cfg(feature = "rust-glass-study")]
mod rust_glass;
#[cfg(feature="rust-glass-study")] mod matrix;
#[cfg(feature = "rust-glass-study")]
pub(super) fn run() -> Result<(), String> {
    match std::env::args().nth(2).as_deref() {
        Some("old-pairs")=>matrix::run(true),
        Some("final-matrix")=>matrix::run(false),
        None=>rust_glass::run(),
        _=>Err("Unknown appearance audit".into()),
    }
}
#[cfg(not(feature = "rust-glass-study"))]
pub(super) fn run() -> Result<(), String> {
    std::fs::create_dir_all(ROOT).map_err(|e| e.to_string())?;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(-4);
    }
    let rt = Runtime::start(study_settings(), Arc::new(|| {}));
    let s = rt.snapshot();
    let mut win = native::Surface::new(1830, 1050, &WorkArea::default(), true)?;
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(rt.settings(), false);
    let mut inp = InputState {
        mx: -312.,
        my: -22.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now: Instant::now(),
    };
    render(&mut cv, &mut ui, &s, inp, 1.5, true);
    snap("overview", &mut cv, &mut win, true)?;
    bgra("source", &cv.content)?;
    bgra("ink", cv.pixels())?;
    cv.glass[16] = 0.;
    snap("flat", &mut cv, &mut win, true)?;
    cv.glass[16] = 1.;
    for (i, name) in ["uv-r", "uv-g", "uv-b", "uv-unit"].iter().enumerate() {
        cv.glass[17] = (i.min(2) + 1) as f32;
        cv.glass[22] = if i == 3 { 1. } else { 0. };
        snap(name, &mut cv, &mut win, true)?;
    }
    cv.glass[17] = 0.;
    cv.glass[22] = 0.;
    cv.glass[18] = 1.;
    cv.content.fill(0xff808080);
    let gray = win.probe(&cv, true)?;
    let err = gray
        .into_iter()
        .map(|p| {
            [0, 8, 16]
                .iter()
                .map(|&k: &u32| (((p >> k) & 255) as i16 - 128).unsigned_abs())
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0);
    if err > 2 {
        return Err(format!("uniform gray error {err}"));
    }
    render(&mut cv, &mut ui, &s, inp, 1.5, false);
    snap("unfocused", &mut cv, &mut win, true)?;
    let selected = InputState {
        mx: 484.,
        my: 362.,
        ..inp
    };
    render(&mut cv, &mut ui, &s, selected, 1.5, true);
    snap("reader", &mut cv, &mut win, true)?;
    cv.glass[16] = 0.;
    snap("reader-flat", &mut cv, &mut win, true)?;
    ui.settings.theme.reduce_transparency = true;
    render(&mut cv, &mut ui, &s, inp, 1.5, true);
    snap("solid", &mut cv, &mut win, true)?;
    ui.settings.theme.reduce_transparency = false;
    for (i, key) in [(0, "dark"), (1, "light")] {
        ui.settings.theme.index = i;
        ui.settings.theme.background_opacity = 20;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(key, &mut cv, &mut win, true)?;
    }
    ui.settings.theme = study_settings().theme;
    let pages = [
        (Page::Pulse, "pulse"),
        (Page::Contacts, "touch"),
        (Page::Rules, "rules"),
        (Page::Output, "output"),
        (Page::Device, "device"),
        (Page::Alerts, "alerts"),
        (Page::Health, "health"),
        (Page::Studio, "studio"),
        (Page::Faces, "faces"),
        (Page::Media, "media"),
    ];
    for (page, name) in [
        (Page::Pulse, "pulse"),
        (Page::Contacts, "touch"),
        (Page::Rules, "rules"),
    ] {
        for id in 0..=1 {
            ui.page = page;
            ui.settings.theme.index = id;
            ui.settings.theme.reduce_motion = true;
            render(&mut cv, &mut ui, &s, inp, 1.5, true);
            snap(&format!("{name}-theme{id}"), &mut cv, &mut win, true)?;
        }
    }
    ui.settings.theme = study_settings().theme;
    let mut metrics = String::new();
    for scale in [1.0, 1.25, 1.5] {
        let mut times = Vec::new();
        for n in 0..60 {
            let (page, name) = pages[n % 10];
            ui.page = page;
            if n < 10 {
                ui.settings.theme.reduce_motion = true;
            } else {
                ui.settings.theme.reduce_motion = false;
            }
            inp.now += Duration::from_millis(32);
            let at = Instant::now();
            render(&mut cv, &mut ui, &s, inp, scale, true);
            if n < 10 {
                if scale == 1.5 {
                    snap(name, &mut cv, &mut win, false)?;
                } else if n == 0 {
                    snap(
                        &format!("pulse-{}", (scale * 100.) as u32),
                        &mut cv,
                        &mut win,
                        false,
                    )?;
                }
            } else {
                win.probe(&cv, false)?;
                times.push(at.elapsed().as_secs_f64() * 1000.);
            }
        }
        times.sort_by(f64::total_cmp);
        let _ = writeln!(
            metrics,
            "scale={scale} raster + submit n={} p50={:.3} p95={:.3} max={:.3} ms (no DWM timing)",
            times.len(),
            times[24],
            times[47],
            times[49]
        );
    }
    ui.settings.theme.reduce_motion = true;
    ui.page = Page::Studio;
    for (tab, name) in [
        (StudioTab::Clock, "clock"),
        (StudioTab::Widgets, "widgets"),
        (StudioTab::Layers, "layers"),
        (StudioTab::Wear, "wear"),
    ] {
        ui.studio_tab = tab;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(name, &mut cv, &mut win, false)?;
    }
    ui.page = Page::Pulse;
    for (over, name) in [
        (Overlay::ThemeMenu, "appearance"),
        (Overlay::Tools, "tools"),
    ] {
        ui.overlay = over;
        render(&mut cv, &mut ui, &s, inp, 1.5, true);
        snap(name, &mut cv, &mut win, false)?;
    }
    ui.overlay = Overlay::None;
    rt.cycle();
    let idle_snap = rt.snapshot();
    render(&mut cv, &mut ui, &idle_snap, inp, 1.5, true);
    snap("idle", &mut cv, &mut win, false)?;
    let mut gate = frame::Frames::default();
    let mut idle = 0;
    for i in 0..=500 {
        inp.now += Duration::from_millis(16);
        if gate.should_paint(&ui, &idle_snap, inp, cv.size(), false) {
            render(&mut cv, &mut ui, &idle_snap, inp, 1.5, true);
            win.probe(&cv, false)?;
            if i > 0 {
                idle += 1;
            }
        }
    }
    let (presents, bands) = win.stats();
    let _ = writeln!(
        metrics,
        "Hidden GPU only. Presents={presents}; native affine bands={bands}; idle={idle}/500; uniform error={err}"
    );
    std::fs::write(Path::new(ROOT).join("metrics.txt"), metrics).map_err(|e| e.to_string())?;
    if idle != 0 {
        return Err("Unexpected idle frame".into());
    }
    Ok(())
}
