//! Synthetic input only. Read back the application's own render texture, never the desktop.
use super::*;
use crate::{
    studio::{self, FrameKind},
    ui::StudioTab,
    win::CropSpec,
};
use std::path::Path;
fn save(p: &Path, b: &[u8]) -> Result<(), String> {
    std::fs::write(p, b).map_err(|e| e.to_string())
}

fn prepare(root: &Path, mode: &str, w: u32, h: u32) -> Result<(), String> {
    for frame in 0..4 {
        let mut pixels = vec![];
        for y in 0..h {
            for x in 0..w {
                let col = match 8 * y / h {
                    0 => [30, 80, 254, 255],
                    1 if x.abs_diff(w / 2) < 45 => [0, 0, 0, 0],
                    1 => [245, 185, 20, 255],
                    2 => [54, 218, 101, 255],
                    3 => [245, 245, 245, 255],
                    4 => [160, 160, 160, 255],
                    5 if ((x + frame * 2) / 3) % 2 == 0 => [248, 248, 248, 255],
                    5 => [10, 10, 10, 255],
                    6 if ((x + y + frame) / 4) % 2 == 0 => [221, 229, 251, 255],
                    6 => [47, 32, 28, 255],
                    _ => [78, 40, 245, 255],
                };
                pixels.extend_from_slice(&col);
            }
        }
        save(
            &root.join(format!("{mode}{frame}.png")),
            &studio::encode_png_bgra(w, h, &pixels),
        )?;
    }
    let mut args = vec!["-v", "error", "-nostdin", "-y", "-framerate", "10", "-i"];
    let pattern = format!("{mode}%d.png");
    let file = format!("fixture.{mode}");
    args.push(&pattern);
    if mode == "gif" {
        args.extend([
            "-filter_complex",
            "split[s0][s1];[s0]palettegen=reserve_transparent=1[p];[s1][p]paletteuse=dither=none",
        ]);
    } else {
        args.extend(["-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p"]);
    }
    args.push(&file);
    assert!(
        std::process::Command::new("ffmpeg")
            .current_dir(root)
            .args(args)
            .status()
            .map_err(|e| e.to_string())?
            .success()
    );
    Ok(())
}

#[test]
#[ignore = "Requires local FFmpeg and D3D11. Generated media only; no watch or runtime."]
fn media_stage() -> Result<(), String> {
    let id = std::env::var("PULSE_STUDIO_PROOF").unwrap_or("after".into());
    assert!(matches!(id.as_str(), "baseline" | "after" | "verify"));
    let root = Path::new("target/studio-fixtures")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let out = root.join(&id);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    config::AUDIT.store(true, Ordering::Relaxed);
    let snap = AppSnapshot {
        hr: Default::default(),
        watch: crate::watch::WatchSnapshot {
            link: Default::default(),
            account_linked: false,
            account_hint: String::new(),
        },
        tracker: Default::default(),
        vrchat_running: false,
        legacy_error: false,
        feedback: Default::default(),
        pkt_per_sec: 0.,
        channels: vec![],
        chatbox_preview: String::new(),
        notice_seq: 0,
        notice: String::new(),
    };
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    ui.page = Page::Studio;
    ui.studio_tab = StudioTab::Bg;
    ui.studio.frame_kind = FrameKind::None;
    ui.studio.text.text.clear();
    ui.studio.bg_dim = 0;
    let now = Instant::now();
    let inp = InputState {
        mx: -42.,
        my: -22.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now,
    };
    let mut failures = 0;
    let render = |ui: &mut UiState,
                  cv: &mut Canvas,
                  win: &mut Surface,
                  s: f32,
                  alpha: u8,
                  path: &str|
     -> Result<u32, String> {
        let width = (1220. * s).round() as u32;
        let height = (700. * s).round() as u32;
        ui.settings.theme.background_opacity = alpha;
        ui.settings.theme.reduce_transparency = false;
        ui.settings.theme.background_blur = 0;
        cv.begin(width, height, s, ui.settings.theme.palette()[0]);
        cv.start_workspace(true);
        assert!(matches!(
            ui.render_and_update(cv, &snap, inp),
            UiAction::None
        ));
        let scene = win.scene.as_mut().ok_or("GPU unavailable")?;
        let source = scene
            .frame(&cv.content, cv, &cv.glass, true)
            .map_err(|e| e.to_string())?;
        let idx =
            |x: f32, y: f32| (x * s).round() as usize + (y * s).round() as usize * width as usize;
        let sample = source[idx(425., 354.)];
        assert!((source[idx(597., 388.)] >> 24).abs_diff(u32::from(alpha) * 255 / 100) <= 1);
        let mut packed = Vec::with_capacity(source.len() * 4);
        for px in &source {
            packed.extend_from_slice(&px.to_le_bytes());
        }
        let filename = out.join(format!("{path}-{}-a{alpha}.bgra", (s * 100.) as i32));
        save(&filename, &packed)?;
        Ok(sample)
    };
    save(
        &out.join("presets.txt"),
        studio::serialize_presets(&studio::builtin_presets()).as_bytes(),
    )?;
    let legacy = &studio::builtin_presets()[1];
    let legacy_ov =
        studio::render_video_overlay_png(legacy, 408, 480).ok_or("Missing test overlay")?;
    save(&out.join("overlay.png"), &legacy_ov)?;
    save(
        &out.join("photo.bgra"),
        &studio::render_watch_photo_408x480(legacy, 408, 480)?,
    )?;
    for (mode, w, h) in [("gif", 960, 540), ("mp4", 480, 800)] {
        prepare(&root, mode, w, h)?;
        let file = root.join(format!("fixture.{mode}"));
        ui.set_studio_video(file.to_string_lossy().into_owned());
        for (pose, crop) in [
            ("center", CropSpec::default()),
            (
                "pan",
                CropSpec {
                    zoom: 1.75,
                    pan_x: 0.66,
                    pan_y: -0.36,
                },
            ),
        ] {
            ui.studio.crop = crop;
            // Keep presentation time frozen at the first frame while the background
            // worker starts. The user-facing path never blocks or sleeps here.
            let started = Instant::now();
            let t = inp.now;
            ui.studio_player.clear();
            loop {
                ui.studio_player.tick(&ui.studio, t);
                if ui.studio_player.ready() {
                    break;
                }
                assert!(
                    !ui.studio_player.failed && started.elapsed().as_secs() < 5,
                    "media decode"
                );
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            let clip = crate::win::transcode_watch_video(
                &file,
                408,
                480,
                crop,
                3,
                if pose == "center" {
                    None
                } else {
                    Some(&legacy_ov)
                },
            )?;
            save(&out.join(format!("export-{mode}-{pose}.mp4")), &clip)?;
            for s in [1., 1.25, 1.5] {
                for a in [0, 20, 70, 100] {
                    let px = render(&mut ui, &mut cv, &mut win, s, a, &format!("{mode}-{pose}"))?;
                    println!(
                        "{mode} {pose} @{s} fill={a} decoded={}x{} × {} preview={} sample={px:08x}",
                        408,
                        480,
                        ui.studio_player.serial,
                        ui.studio_preview.2.len()
                    );
                    failures += usize::from(px >> 24 != 255);
                }
            }
        }
    }
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    assert_eq!(
        failures, 0,
        "The editor must never apply window fill opacity to actual media."
    );
    if id == "verify" {
        comparisons(&root, &out)?;
        inspect_views(&mut ui, &mut cv, &mut win, snap, inp, &out)?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    }
    Ok(())
}

fn comparisons(root: &Path, out: &Path) -> Result<(), String> {
    let golden = root.join("baseline");
    if !golden.is_dir() {
        return Ok(());
    }
    for path in [
        "presets.txt",
        "overlay.png",
        "photo.bgra",
        "export-gif-center.mp4",
        "export-mp4-center.mp4",
        "export-gif-pan.mp4",
        "export-mp4-pan.mp4",
    ] {
        let old = std::fs::read(golden.join(path)).map_err(|e| e.to_string())?;
        let new = std::fs::read(out.join(path)).map_err(|e| e.to_string())?;
        assert!(old == new, "legacy export changed: {path}");
    }
    for name in ["gif-center", "mp4-center"] {
        let file = format!("{name}-150-a70.bgra");
        let mut pair = vec![0u8; 730 * 420 * 4];
        for px in pair.chunks_exact_mut(4) {
            px.copy_from_slice(&[21, 18, 18, 255]);
        }
        for (start, dir) in [(0, golden.as_path()), (373, out)] {
            let frame = std::fs::read(dir.join(&file)).map_err(|e| e.to_string())?;
            assert_eq!(frame.len(), 1830 * 1050 * 4);
            for y in 0..420 {
                for x in 0..357 {
                    let i = 4 * ((303 + y) * 1830 + 473 + x);
                    let j = 4 * (y * 730 + start + x);
                    // The premultiplied surface over black. No desktop reads.
                    pair[j..j + 3].copy_from_slice(&frame[i..i + 3]);
                }
            }
        }
        save(
            &out.join(format!("{name}-before-after.png")),
            &studio::encode_png_bgra(730, 420, &pair),
        )?;
    }
    Ok(())
}

fn inspect_views(
    ui: &mut UiState,
    cv: &mut Canvas,
    win: &mut Surface,
    mut snap: AppSnapshot,
    input: InputState,
    out: &Path,
) -> Result<(), String> {
    let mut grab = |ui: &mut UiState, snap: &AppSnapshot, key: &str| -> Result<(), String> {
        ui.settings.theme.background_opacity = 86;
        cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
        cv.start_workspace(true);
        assert!(matches!(
            ui.render_and_update(cv, snap, input),
            UiAction::None
        ));
        let frame = win
            .scene
            .as_mut()
            .ok_or("GPU unavailable")?
            .frame(&cv.content, cv, &cv.glass, true)
            .map_err(|e| e.to_string())?;
        let mut raw = Vec::with_capacity(frame.len() * 4);
        for px in frame {
            let [b, g, r, a] = px.to_le_bytes();
            let bg = |tone: u32| ((u32::from(255 - a) * tone + 127) / 255) as u8;
            raw.extend_from_slice(&[
                b.saturating_add(bg(43)),
                g.saturating_add(bg(32)),
                r.saturating_add(bg(24)),
                255,
            ]);
        }
        save(
            &out.join(format!("{key}.png")),
            &studio::encode_png_bgra(1220, 700, &raw),
        )
    };
    ui.studio.layout.font = 4;
    ui.studio.clock_back = studio::Backdrop {
        style: studio::BackStyle::Glass,
        opacity: 65,
        ..Default::default()
    };
    ui.studio.widgets_back = studio::Backdrop {
        style: studio::BackStyle::Shadow,
        opacity: 78,
        ..Default::default()
    };
    for (tab, name) in [
        (StudioTab::Bg, "background"),
        (StudioTab::Clock, "clock"),
        (StudioTab::Widgets, "widgets"),
    ] {
        ui.studio_tab = tab;
        grab(ui, &snap, name)?;
    }
    let overlay =
        studio::render_video_overlay_png(&ui.studio, 408, 480).ok_or("missing overlay")?;
    save(&out.join("styled-overlay.png"), &overlay)?;
    let movie = crate::win::transcode_watch_video_at_speed(
        Path::new(&ui.studio.bg_path),
        408,
        480,
        ui.studio.crop,
        3,
        Some(&overlay),
        100,
    )?;
    save(&out.join("styled-motion.mp4"), &movie)?;
    let mut photo = ui.studio.clone();
    photo.bg_kind = studio::BgKind::StudioGrid;
    photo.mode = studio::ScreenMode::Photo;
    let baked = studio::render_watch_photo_408x480(&photo, 408, 480)?;
    assert!(baked == studio::render_screen_bgra(&photo, None, None, 408, 480));
    let clear = studio::render_background_bgra(&photo, None, 408, 480);
    assert_ne!(
        &baked[408 * 4 * 95..408 * 4 * 110],
        &clear[408 * 4 * 95..408 * 4 * 110]
    );
    assert_eq!(
        &baked[408 * 4 * 185..408 * 4 * 290],
        &clear[408 * 4 * 185..408 * 4 * 290]
    );
    save(
        &out.join("styled-photo.png"),
        &studio::encode_png_bgra(408, 480, &baked),
    )?;
    let mut w = crate::watch::ConnectedWatch {
        mac_str: "synthetic".into(),
        layout_session: 900,
        video_max: 11,
        ..Default::default()
    };
    for (i, key) in ["export-gif-center.mp4", "export-mp4-pan.mp4", "unknown"]
        .into_iter()
        .enumerate()
    {
        let id = format!("2026020304050{i}.mp4");
        if i != 2 {
            let bytes = std::fs::read(out.join(key)).map_err(|e| e.to_string())?;
            ui.thumbs.synthetic(&w.mac_str, &id, Some(&bytes));
        } else {
            ui.thumbs.synthetic(&w.mac_str, &id, None);
        }
        w.gallery_videos.push(crate::proto::GalleryVideo {
            index: (i + 1) as u8,
            kind: 2,
            mp4: id,
            ..Default::default()
        });
    }
    snap.watch.link = crate::watch::LinkState::Connected(Box::new(w));
    ui.page = Page::Faces;
    ui.face_tab = crate::ui::FaceTab::Video;
    grab(ui, &snap, "video-slots")?;
    assert!(ui.thumbs.image("synthetic", "20260203040500.mp4").is_some());
    assert!(ui.thumbs.image("synthetic", "20260203040501.mp4").is_some());
    assert!(ui.thumbs.image("synthetic", "20260203040502.mp4").is_none());
    Ok(())
}

// Unit source with unique x marker every frame. No external files or application profiles.
fn make_ruler(root: &Path, fps: u32) -> Result<std::path::PathBuf, String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let file = root.join(format!("ruler-{fps}.mp4"));
    let mut ff = Command::new("ffmpeg")
        .current_dir(root)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgra",
            "-s",
            "408x480",
            "-framerate",
            &fps.to_string(),
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "10",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&file)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = ff.stdin.take().ok_or("stdin")?;
    let mut screen = vec![0u8; 408 * 480 * 4];
    for frame in 0..7 * fps {
        let at = 14 + (frame * 50 / fps) as usize;
        screen.fill(0);
        for row in screen.chunks_exact_mut(408 * 4) {
            row[4 * at..4 * (at + 8)].fill(255);
        }
        input.write_all(&screen).map_err(|e| e.to_string())?;
    }
    drop(input);
    assert!(ff.wait().map_err(|e| e.to_string())?.success());
    Ok(file)
}

#[test]
#[ignore = "Synthetic ruler; local FFmpeg only."]
fn speed_and_export() -> Result<(), String> {
    let root = Path::new("target/studio-fixtures")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let out = root.join(
        if std::env::var("PULSE_STUDIO_PROOF").as_deref() == Ok("verify") {
            "release-speed"
        } else {
            "speed"
        },
    );
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let file = make_ruler(&root, 30)?;
    make_ruler(&root, 24)?;
    for pct in [50, 100, 200] {
        let clip = crate::win::transcode_watch_video_at_speed(
            &file,
            408,
            480,
            CropSpec::default(),
            3,
            None,
            pct,
        )?;
        let path = out.join(format!("cap3-x{pct}.mp4"));
        save(&path, &clip)?;
        let raw = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args([
                "-vf",
                "crop=408:2:0:240",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        assert!(raw.status.success());
        assert_eq!(raw.stdout.len(), 90 * 408 * 2);
        for n in [0, 15, 30, 45, 60, 75, 89] {
            let at = raw.stdout[n * 816..(n + 1) * 816]
                .iter()
                .position(|v| *v > 180)
                .ok_or("missing marker")?;
            let expect = 14 + (n * 50 * pct as usize / 3000);
            println!("{pct}% sample frame {n}: observed mark {at}, expected {expect}");
            assert!(at.abs_diff(expect) <= 4);
        }
    }
    Ok(())
}

fn vfr_gif(root: &Path) -> Result<(), String> {
    let mut gif = std::fs::read(root.join("fixture.gif")).map_err(|e| e.to_string())?;
    let delays = [4u8, 12, 30, 8]; // hundredths of a second
    let mut n = 0;
    for i in 0..gif.len() - 8 {
        if gif[i..i + 3] == [0x21, 0xf9, 4] && gif[i + 7] == 0 {
            gif[i + 4] = delays[n];
            gif[i + 5] = 0;
            n += 1;
        }
    }
    assert_eq!(n, 4);
    save(&root.join("vfr.gif"), &gif)
}

fn percentile(times: &[u128], pct: usize) -> f64 {
    let mut times = times.to_vec();
    times.sort_unstable();
    times[(times.len() - 1) * pct / 100] as f64 / 1000.
}

#[test]
#[ignore = "Synthetic on-screen cadence using only our own hidden HWND and GPU texture."]
fn preview_timing() -> Result<(), String> {
    use std::{fmt::Write as _, time::Duration};
    let root = Path::new("target/studio-fixtures")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !root.join("fixture.gif").exists() {
        prepare(&root, "gif", 960, 540)?;
    }
    for fps in [24, 30] {
        if !root.join(format!("ruler-{fps}.mp4")).exists() {
            make_ruler(&root, fps)?;
        }
    }
    vfr_gif(&root)?;
    let out = root.join(
        if std::env::var("PULSE_STUDIO_PROOF").as_deref() == Ok("verify") {
            "release-pacing"
        } else {
            "pacing"
        },
    );
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    config::AUDIT.store(true, Ordering::Relaxed);
    let snap = AppSnapshot {
        hr: Default::default(),
        watch: crate::watch::WatchSnapshot {
            link: Default::default(),
            account_linked: false,
            account_hint: String::new(),
        },
        tracker: Default::default(),
        vrchat_running: false,
        legacy_error: false,
        feedback: Default::default(),
        pkt_per_sec: 0.,
        channels: vec![],
        chatbox_preview: String::new(),
        notice_seq: 0,
        notice: String::new(),
    };
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    ui.page = Page::Studio;
    ui.studio_tab = StudioTab::Bg;
    ui.studio.frame_kind = FrameKind::None;
    ui.studio.text.text.clear();
    ui.studio.bg_dim = 0;
    let now = Instant::now();
    let mut inp = InputState {
        mx: -42.,
        my: -22.,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.,
        now,
    };

    ui.settings.theme.background_opacity = 70;
    let mut log =
        "input,scale,speed,elapsed_us,source_pts_us,raster_us,present_us,marker_px\n".to_string();
    for (name, scale, speed, period) in [
        ("vfr.gif", 1f32, 100u16, 1660u64),
        ("ruler-24.mp4", 1., 100, 1250),
        ("ruler-30.mp4", 1.5, 50, 1250),
        ("ruler-30.mp4", 1.5, 100, 1250),
        ("ruler-30.mp4", 1.5, 200, 1250),
        ("vfr.gif", 1.5, 200, 860),
    ] {
        let w = (1220. * scale).round() as usize;
        let h = (700. * scale).round() as usize;
        let mut schedule = frame::Frames::default();
        let launch = Instant::now();
        ui.set_studio_video(root.join(name).to_string_lossy().into_owned());
        ui.studio.speed_pct = speed;
        ui.studio.clip_secs = 3;
        let mut start = None;
        let mut costs = Vec::new();
        let mut intervals = Vec::new();
        let mut prev = None;
        let mut last_pts = None;
        while launch.elapsed() < Duration::from_secs(8) {
            let t = Instant::now();
            inp.now = t;
            if start.is_some_and(|s| t.duration_since(s) >= Duration::from_millis(period)) {
                break;
            }
            if !schedule.should_paint(&ui, &snap, inp, (w, h), false) {
                std::thread::sleep(frame::Frames::wait_for(&ui).min(Duration::from_millis(6)));
                continue;
            }
            cv.begin(w as u32, h as u32, scale, ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            assert!(matches!(
                ui.render_and_update(&mut cv, &snap, inp),
                UiAction::None
            ));
            assert!(!ui.studio_player.failed);
            let raster = t.elapsed().as_micros();
            let source = win
                .scene
                .as_mut()
                .ok_or("GPU unavailable")?
                .frame(&cv.content, &cv, &cv.glass, true)
                .map_err(|e| e.to_string())?;
            let submitted = Instant::now();
            let pts = ui.studio_player.pts;
            if ui.studio_player.ready() && last_pts != Some(pts) {
                let elapsed = t.duration_since(*start.get_or_insert(t)).as_micros();
                let cost = submitted.duration_since(t).as_micros();
                costs.push(cost);
                if let Some(last) = prev {
                    intervals.push(submitted.duration_since(last).as_micros());
                }
                prev = Some(submitted);
                last_pts = Some(pts);
                let mut marker = -1;
                if name.ends_with("mp4") {
                    let left = (315. * scale).round() as usize;
                    let row = (354. * scale).round() as usize * w;
                    let right = (553. * scale).round() as usize;
                    let j = (left + 2..right - 2)
                        .find(|j| (source[row + *j] & 255) > 128)
                        .ok_or("missing marker")?;
                    marker = (((j - left) as f32 / (right - left) as f32) * 408.).round() as i32;
                    let expected = 14 + (pts * 50 * u64::from(speed) / 100_000_000) as i32;
                    assert!(
                        (marker - expected).abs() <= 3,
                        "frame {pts} us has x={marker}, expected {expected}"
                    );
                }
                writeln!(
                    log,
                    "{name},{scale},{speed},{elapsed},{pts},{raster},{cost},{marker}"
                )
                .map_err(|e| e.to_string())?;
            }
            std::thread::sleep(frame::Frames::wait_for(&ui).min(Duration::from_millis(6)));
        }
        assert!(costs.len() >= 8, "not enough samples");
        println!(
            "{name} @{scale} x{speed} presented={} p50={:.2}ms p95={:.2}ms interval p50={:.2}ms p95={:.2}ms",
            costs.len(),
            percentile(&costs, 50),
            percentile(&costs, 95),
            percentile(&intervals, 50),
            percentile(&intervals, 95)
        );
        save(&out.join("presentation.csv"), log.as_bytes())?;
    }
    let mut drag = vec![];
    let mut sched = frame::Frames::default();
    let w = 1830;
    let h = 1050;
    ui.studio.crop.zoom = 2.;
    ui.studio.speed_pct = 100;
    for i in 0..52 {
        let start = Instant::now();
        inp.mx = 152. + i as f32 * 1.6;
        inp.my = 354.;
        inp.pressed = i == 0;
        inp.down = i < 51;
        inp.clicked = false;
        inp.now = start;
        assert!(sched.should_paint(&ui, &snap, inp, (w, h), i == 51));
        cv.begin(w as u32, h as u32, 1.5, ui.settings.theme.palette()[0]);
        cv.start_workspace(true);
        assert!(matches!(
            ui.render_and_update(&mut cv, &snap, inp),
            UiAction::None
        ));
        let _ = win
            .scene
            .as_mut()
            .ok_or("GPU unavailable")?
            .frame(&cv.content, &cv, &cv.glass, true)
            .map_err(|e| e.to_string())?;
        drag.push(start.elapsed().as_micros());
    }
    println!(
        "drag n={} x={:.2} p50={:.2}ms p95={:.2}ms",
        drag.len(),
        ui.studio.crop.pan_x,
        percentile(&drag, 50),
        percentile(&drag, 95)
    );
    assert!(ui.studio.crop.pan_x < -0.5);
    ui.studio_tab = StudioTab::Wear;
    inp.now = Instant::now();
    cv.begin(w as u32, h as u32, 1.5, ui.settings.theme.palette()[0]);
    cv.start_workspace(true);
    let _ = ui.render_and_update(&mut cv, &snap, inp);
    assert_eq!(ui.studio_player.due, None);
    inp.mx = 120.;
    inp.my = 19.;
    let _ = sched.should_paint(&ui, &snap, inp, (w, h), true);
    for _ in 0..100 {
        inp.now += Duration::from_millis(20);
        assert!(!sched.should_paint(&ui, &snap, inp, (w, h), false));
    }
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    Ok(())
}
