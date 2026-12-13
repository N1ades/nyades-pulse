//! Synthetic hidden rendering. Never creates a Runtime.
use super::*;
use crate::{
    studio,
    watch::{ConnectedWatch, LinkState},
};

#[cfg(feature = "arm-calibration")]
#[test]
#[ignore = "Hidden synthetic calibration target, no watch or Runtime"]
fn arm_calibration_native_proof() -> Result<(), String> {
    use crate::watch::acc_api::Phase;
    let out = std::path::Path::new("target/arm-fixtures/proof");
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    config::AUDIT.store(true, Ordering::Relaxed);
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    ui.page = Page::Motion;
    let mut snap = AppSnapshot {
        watch: crate::watch::WatchSnapshot {
            link: LinkState::default(),
            account_linked: false,
            account_hint: String::new(),
        },
        hr: Default::default(),
        vrchat_running: false,
        legacy_error: false,
        feedback: Default::default(),
        pkt_per_sec: 0.,
        channels: vec![],
        notice_seq: 0,
        notice: String::new(),
    };
    let raw = crate::proto::Tlv::new()
        .str(0x0A, "Riva-B10")
        .str(0x07, "7.0.0.109(SP28C00M01)");
    let mut w = ConnectedWatch {
        layout_session: 91,
        motion_link: 51,
        info: crate::proto::ProductInfo::parse(&raw),
        name: "HUAWEI WATCH D3".into(),
        ..Default::default()
    };
    assert_eq!(w.info.model, "Riva-B10");
    w.contact_device = crate::watch::contact_gate::ContactDevice::authenticated(true, &w.info);

    w.motion.phase = Phase::Ready;
    snap.watch.link = LinkState::Connected(Box::new(w));
    ui.sync(&snap);
    let snap = std::cell::RefCell::new(snap);
    let fixture_now = std::cell::Cell::new(None);
    let render =
        |ui: &mut UiState, cv: &mut Canvas, x: f32, y: f32, pressed: bool, clicked: bool| {
            cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            ui.render_and_update(
                cv,
                &snap.borrow(),
                InputState {
                    mx: x,
                    my: y,
                    pressed,
                    down: pressed,
                    clicked,
                    wheel: 0.,
                    now: fixture_now.get().unwrap_or_else(Instant::now),
                },
            )
        };
    let mut image = |ui: &mut UiState, cv: &mut Canvas, key: &str| -> Result<(), String> {
        for _ in 0..2 {
            assert!(matches!(
                render(ui, cv, -90., -30., false, false),
                UiAction::None
            ));
        }
        let frame = win
            .scene
            .as_mut()
            .ok_or("GPU unavailable")?
            .frame(&cv.content, &cv, &cv.glass, true)
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(frame.len() * 4);
        let white = key.starts_with("white-");
        if white || key.starts_with("black-") {
            let at = |x: usize, y: usize| frame[1220 * y + x];
            let theme = ui.settings.theme;
            let alpha = |x, y| (at(x, y) >> 24) as u8;
            // Keep the window glass outside the wizard. Inside it, render each
            // card and each gap in ink so the host behind it cannot wash text out.
            for (x, y) in [(285, 214), (285, 155), (285, 583), (1100, 274), (463, 620)] {
                assert_eq!(alpha(x, y), 255, "{key} plate at {x},{y}");
            }
            assert!(
                alpha(245, 230)
                    .abs_diff((f32::from(theme.background_opacity) * 2.55).round() as u8)
                    <= 2,
                "{key}: outside the wizard alpha={}",
                alpha(245, 230)
            );
            assert_eq!(cv.glass[4], f32::from(theme.background_opacity) / 100.);
            let card = at(285, 155) & 0xffffff;
            let status = at(285, 505) & 0xffffff;
            for (x0, y0, x1, y1, bg) in [
                (295, 165, 880, 190, card),
                (320, 540, 805, 566, status),
                (300, 128, 600, 159, card),
            ] {
                let mut max = 0_f32;
                for y in y0..y1 {
                    for x in x0..x1 {
                        max = max.max(crate::theme::ratio(at(x, y) & 0xffffff, bg));
                    }
                }
                assert!(max >= 4.5, "{key} glyph at {x0},{y0}: {max}");
            }
        }
        for px in frame {
            let [b, g, r, a] = px.to_le_bytes();
            let bg = |tone: u32| ((u32::from(255 - a) * tone + 127) / 255) as u8;
            pixels.extend_from_slice(&[
                b.saturating_add(bg(if white {
                    255
                } else if key.starts_with("black-") {
                    0
                } else {
                    43
                })),
                g.saturating_add(bg(if white {
                    255
                } else if key.starts_with("black-") {
                    0
                } else {
                    32
                })),
                r.saturating_add(bg(if white {
                    255
                } else if key.starts_with("black-") {
                    0
                } else {
                    24
                })),
                255,
            ]);
        }
        std::fs::write(
            out.join(format!("wrist-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);

        Ok(())
    };
    let click = |ui: &mut UiState, cv: &mut Canvas, x: f32, y: f32| {
        assert!(matches!(render(ui, cv, x, y, true, false), UiAction::None));
        render(ui, cv, x, y, false, true)
    };
    image(&mut ui, &mut cv, "entry")?;
    let UiAction::Watch(crate::watch::WatchCmd::StartMotion(viewer)) =
        click(&mut ui, &mut cv, 809., 160.)
    else {
        panic!("single viewer")
    };
    let display = |phase: Phase| {
        let mut s = snap.borrow_mut();
        let w = s.watch.link.connected_mut().unwrap();
        w.motion = crate::watch::acc_api::View {
            phase,
            serial: viewer.serial,
            axes: (phase == Phase::Live).then_some([13, 49, 1020]),
            rate_tenths: (phase == Phase::Live).then_some(993),
            count: 730,
            note: "",
        };
    };
    display(Phase::Live);
    ui.sync(&snap.borrow());
    image(&mut ui, &mut cv, "receiving")?;
    assert!(matches!(
        click(&mut ui, &mut cv, 810., 624.),
        UiAction::None
    ));
    assert!(viewer.cancelled());
    display(Phase::Stopping);
    ui.sync(&snap.borrow());
    image(&mut ui, &mut cv, "handoff")?;
    display(Phase::Tail);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Viewer");
    viewer.finish();
    display(Phase::Stopped);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Ready to calibrate");
    image(&mut ui, &mut cv, "ready")?;
    let contrast =
        |ui: &mut UiState,
         cv: &mut Canvas,
         label: &str,
         image: &mut dyn FnMut(&mut UiState, &mut Canvas, &str) -> Result<(), String>|
         -> Result<(), String> {
            let saved = ui.settings.theme;
            for preset in [0, 1, 6] {
                for glass in [0, 20, 100] {
                    ui.settings.theme.index = preset;
                    ui.settings.theme.background_opacity = glass;
                    ui.settings.theme.background_blur = 0;
                    let before = ui.settings.theme;
                    let host = if preset == 1 { "black" } else { "white" };
                    image(ui, cv, &format!("{host}-{label}-{preset}-{glass}"))?;
                    assert_eq!(ui.settings.theme, before);
                }
            }
            ui.settings.theme = saved;
            Ok(())
        };
    contrast(&mut ui, &mut cv, "ready", &mut image)?;
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(91)
    ));
    let (reader, feed) = crate::watch::arm_api::fixture::start(91);
    ui.attach_arm(91, Ok(reader));
    let t = Instant::now();
    for i in 0..=246 {
        let v = crate::arm::demo(t, i, 0);
        let now = v[0].received;
        feed.push(v);
        ui.motion.wizard.tick(now, Some(91));
        if i == 1 {
            image(&mut ui, &mut cv, "set-up")?;
        }
        if i == 20 {
            assert_eq!(ui.arm_status(), "Ready to turn");
            image(&mut ui, &mut cv, "guide-ready")?;
        }
        if i == 61 {
            image(&mut ui, &mut cv, "settling")?;
        }
        if i == 125 {
            image(&mut ui, &mut cv, "step2-ready")?;
        }
        if i == 227 {
            image(&mut ui, &mut cv, "step3-ready")?;
        }
        if i == 233 {
            image(&mut ui, &mut cv, "step3-turn")?;
        }
        if i == 77 {
            image(&mut ui, &mut cv, "return")?;
        }
        if i == 180 {
            image(&mut ui, &mut cv, "control-ready")?;
        }
        if i == 135 {
            assert_eq!(ui.arm_status(), "Turn in one smooth arc");
            image(&mut ui, &mut cv, "turn")?;
        }
    }
    assert!(feed.cancelled());
    assert_eq!(ui.arm_status(), "Stopping both sensors");
    image(&mut ui, &mut cv, "stop")?;
    feed.finish(true);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Three turns checked");
    image(&mut ui, &mut cv, "passed")?;
    assert!(matches!(
        click(&mut ui, &mut cv, 673., 339.),
        UiAction::None
    ));
    assert!(matches!(
        click(&mut ui, &mut cv, 695., 411.),
        UiAction::None
    ));
    image(&mut ui, &mut cv, "mount")?;
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(91)
    ));
    let (api, feed) = crate::watch::arm_api::fixture::start(91);
    ui.attach_arm(91, Ok(api));
    let t = Instant::now();
    for i in 0..=3 {
        let mut rows = crate::arm::demo(t, i, 0);
        for r in &mut rows {
            r.tick *= 1000;
            r.gyro_tick *= 1000;
            if i == 3 {
                r.received += Duration::from_millis(142);
            }
        }
        let now = rows[0].received;
        feed.push(rows);
        ui.motion.wizard.tick(now, Some(91));
    }
    assert!(feed.cancelled());
    feed.finish(true);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Calibration incomplete");
    image(&mut ui, &mut cv, "timing")?;

    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(91)
    ));
    let (reader, feed) = crate::watch::arm_api::fixture::start(91);
    ui.attach_arm(91, Ok(reader));
    ui.window_blur();
    feed.missed_stop(false);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Stop not verified");
    image(&mut ui, &mut cv, "unverified")?;
    contrast(&mut ui, &mut cv, "unverified", &mut image)?;
    snap.borrow_mut()
        .watch
        .link
        .connected_mut()
        .unwrap()
        .layout_session = 92;
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Stop not verified");
    snap.borrow_mut()
        .watch
        .link
        .connected_mut()
        .unwrap()
        .motion_link = 52;
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Ready to calibrate");
    image(&mut ui, &mut cv, "fresh-connection")?;
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(92)
    ));
    let (reader, feed) = crate::watch::arm_api::fixture::start(92);
    ui.attach_arm(92, Ok(reader));
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::None
    ));
    feed.missed_stop(true);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Stop not verified");
    image(&mut ui, &mut cv, "unexpected-data")?;
    {
        let mut s = snap.borrow_mut();
        let w = s.watch.link.connected_mut().unwrap();
        w.layout_session = 93;
        w.motion_link = 53;
    }
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Ready to calibrate");
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(93)
    ));
    let (api, feed) = crate::watch::arm_api::fixture::start(93);
    ui.attach_arm(93, Ok(api));
    let t = Instant::now();

    for i in 0..120 {
        let v = match i {
            0..=29 => crate::arm::demo_tilt(t, i, 0, i as i64 - 10, 10, 93.04),
            30..=59 => crate::arm::demo_tilt(t, i, 1, i as i64 - 40, 10, 23.),
            60..=89 => crate::arm::demo_tilt(t, i, 1, i as i64 - 70, 10, 72.),
            _ => crate::arm::demo_tilt(t, i, 2, i as i64 - 100, 10, 81.),
        };
        let now = v[0].received;
        feed.push(v);
        ui.motion.wizard.tick(now, Some(93));
        match i {
            29 => image(&mut ui, &mut cv, "natural-93")?,
            59 => {
                assert_eq!(ui.arm_status(), "Paused partway");
                image(&mut ui, &mut cv, "natural-short")?;
                contrast(&mut ui, &mut cv, "paused", &mut image)?;
            }
            68 => {
                assert_eq!(ui.arm_status(), "Ready to turn");
                image(&mut ui, &mut cv, "natural-automatic")?;
            }
            89 => image(&mut ui, &mut cv, "natural-check")?,
            _ => {}
        }
        if feed.cancelled() {
            break;
        }
    }
    assert!(feed.cancelled());
    assert_eq!(ui.arm_status(), "Stopping both sensors");
    feed.finish(true);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Three turns checked");
    image(&mut ui, &mut cv, "natural-passed")?;
    // A real Start click and production capture, not a preloaded status.
    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(93)
    ));
    let (api, feed) = crate::watch::arm_api::fixture::start(93);
    ui.attach_arm(93, Ok(api));
    let t = Instant::now();
    let mut i = 0u64;
    'turns: for step in 0..3 {
        for k in -18..66 {
            let b = crate::arm::demo_sweep(t, i, k, step, 16., crate::arm::DemoStress::Sway);
            i += 1;
            let now = b[0].received;
            feed.push(b);
            ui.motion.wizard.tick(now, Some(93));
            if step == 0 && k == 60 {
                image(&mut ui, &mut cv, "noise-transition")?;
            }
            if feed.cancelled() {
                break 'turns;
            }
        }
    }
    assert!(feed.cancelled());
    assert_eq!(ui.arm_status(), "Stopping both sensors");
    feed.finish(true);
    ui.sync(&snap.borrow());
    assert!(matches!(
        ui.arm_status(),
        "Three turns checked" | "Sensor fit only"
    ));
    image(&mut ui, &mut cv, "noise-complete")?;

    assert!(matches!(
        click(&mut ui, &mut cv, 809., 548.),
        UiAction::CalibrateArm(93)
    ));
    let (api, feed) = crate::watch::arm_api::fixture::start(93);
    ui.attach_arm(93, Ok(api));
    let t = Instant::now();
    for i in 0..90 {
        let step = i / 30;
        let mut b = crate::arm::demo_tilt(
            t,
            i,
            step,
            (i % 30) as i64 - 10,
            10,
            [93.04, 69., 81.][step as usize],
        );
        if step == 2 {
            let (s, c) = 9_f64.to_radians().sin_cos();
            for p in &mut b {
                let [x, _, z] = p.acc.map(f64::from);
                p.acc[0] = (c * x - s * z).round() as i16;
                p.acc[2] = (s * x + c * z).round() as i16;
            }
        }
        let now = b[0].received;
        feed.push(b);
        ui.motion.wizard.tick(now, Some(93));
        if feed.cancelled() {
            break;
        }
    }
    assert!(feed.cancelled());
    feed.finish(true);
    ui.sync(&snap.borrow());
    assert_eq!(ui.arm_status(), "Sensor fit only");
    image(&mut ui, &mut cv, "natural-sensors")?;
    // Exercise the real Start / Stop buttons for every new generation.
    // The test stream goes into ArmRequest and the production Wizard.
    for (fault, code, late) in [
        (1, "H7", "R7"),
        (2, "H4", "R4"),
        (3, "H2", "H2"),
        (6, "H3", "R3"),
        (8, "H1", "H1"),
        (5, "H6", "H6"),
    ] {
        assert!(matches!(
            click(&mut ui, &mut cv, 809., 548.),
            UiAction::CalibrateArm(93)
        ));
        let (api, feed) = crate::watch::arm_api::fixture::start(93);
        ui.attach_arm(93, Ok(api));
        let t = Instant::now() + Duration::from_secs(2);
        for i in 0..90 {
            let v = crate::arm::demo_plateau(t, i, fault);
            let now = v[0].received;
            feed.push(v);
            ui.motion.wizard.tick(now, Some(93));
            let (id, angle, _, arrow) = ui.arm_feedback(now);
            if i == 36 {
                assert_eq!(id, code, "gate on fault={fault}");
                assert!(angle.is_some());
                assert_eq!(arrow, fault == 5);
                for theme in [0, 1] {
                    let before = ui.settings.theme;
                    ui.settings.theme.index = theme;
                    image(&mut ui, &mut cv, &format!("hold-{code}-{theme}"))?;
                    ui.settings.theme = before;
                }
            }
            if fault == 1 {
                match i {
                    13 | 20 | 26 => image(&mut ui, &mut cv, &format!("live-{i}"))?,
                    89 => image(&mut ui, &mut cv, "feedback-new-drift")?,
                    _ => (),
                }
            }
            if i == 89 {
                assert_eq!(id, late, "gate on fault={fault}");
                if late.starts_with('R') {
                    assert!(angle.is_none());
                }
                if fault == 1 {
                    assert_eq!(ui.arm_status(), "Sensor zero shifted");
                }
                if fault == 5 {
                    let stale = now + Duration::from_millis(201);
                    assert_eq!(ui.arm_feedback(stale).0, "D0");
                    assert_eq!(ui.arm_feedback(stale).1, None);
                    fixture_now.set(Some(stale));
                    image(&mut ui, &mut cv, "feedback-no-data")?;
                    ui.motion.wizard.tick(stale, Some(93));
                    assert_eq!(ui.arm_status(), "Stopping both sensors");
                    image(&mut ui, &mut cv, "feedback-expired")?;
                    fixture_now.set(None);
                }
            }
        }
        if fault != 5 {
            assert!(matches!(
                click(&mut ui, &mut cv, 809., 548.),
                UiAction::None
            ));
        }
        assert!(feed.cancelled());
        feed.finish(true);
        ui.sync(&snap.borrow());
    }
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);

    Ok(())
}
