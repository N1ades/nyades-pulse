//! This is the production painter, with an in-memory watch snapshot.
//! No application runtime, I/O to the watch, desktop capture or OSC socket.
use super::*;
use crate::{
    studio,
    watch::{ConnectedWatch, LinkState, TransferState},
};
#[test]
#[ignore = "Requires D3D11. Captures only the test-owned render target."]
fn touch_native_proof() -> Result<(), String> {
    let dir = std::env::var("PULSE_TOUCH_PROOF").unwrap_or("after".into());
    assert!(matches!(dir.as_str(), "before" | "after" | "final"));
    let out = std::path::Path::new("target/contact-fixtures").join(&dir);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    config::AUDIT.store(true, Ordering::Relaxed);
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    ui.page = Page::Contacts;
    assert!(!ui.settings.contact.active);
    assert!(ui.settings.contact.zones.iter().all(|z| !z.enabled));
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
    let w = ConnectedWatch {
        layout_session: 91,
        info: crate::proto::ProductInfo::parse(&raw),
        name: "HUAWEI WATCH D3".into(),
        ..Default::default()
    };
    assert_eq!(w.info.model, "Riva-B10");
    for key in [
        "idle", "busy", "offline", "wait", "conflict", "output", "studio", "layers", "slots",
    ] {
        let mut current = w.clone();
        if key == "busy" {
            current.transfer = TransferState::Running {
                label: "Fixture".into(),
                pct: 35,
            };
        }
        if key == "conflict" {
            current.info.model = "RIV-B10B".into();
        }
        if matches!(key, "output" | "studio" | "layers" | "slots") {
            ui.page = match key {
                "output" => Page::Output,
                "slots" => Page::Faces,
                _ => Page::Studio,
            };
            ui.face_tab = crate::ui::FaceTab::Video;
            ui.studio.mode = studio::ScreenMode::Video;
            ui.studio_tab = if key=="layers"{crate::ui::StudioTab::Layers}else{crate::ui::StudioTab::Clock};
            current.faces.push(crate::proto::InstalledFace {
                name: "studio".into(),
                version: "3".into(),
                face_type: 0x11,
                ..Default::default()
            });
            current.video_max = 11;
            current.gallery_videos = (1..=11)
                .map(|index| crate::proto::GalleryVideo {
                    index,
                    kind: if index <= 5 { 2 } else { 1 },
                    hidden: index > 5,
                    mp4: if index <= 5 {
                        format!("movie{index}.mp4")
                    } else {
                        format!("A100_{index}.mp4")
                    },
                    ..Default::default()
                })
                .collect();
        }
        current.contact_device = crate::watch::contact_gate::ContactDevice::authenticated(
            crate::win::is_watch_d3("HUAWEI WATCH D3-A1F"),
            &current.info,
        );
        snap.watch.link = if key == "offline" {
            LinkState::default()
        } else {
            LinkState::Connected(Box::new(current))
        };
        snap.feedback.cooldown_ms = if key == "wait" { 1200 } else { 0 };
        let now = Instant::now();
        let render = |ui: &mut UiState, cv: &mut Canvas, press: bool, click: bool| {
            ui.sync(&snap);
            cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            ui.render_and_update(
                cv,
                &snap,
                InputState {
                    mx: if press || click { 855. } else { -600. },
                    my: 292.,
                    pressed: press,
                    down: press,
                    clicked: click,
                    wheel: 0.,
                    now,
                },
            )
        };
        for _ in 0..2 {
            assert!(matches!(
                render(&mut ui, &mut cv, false, false),
                UiAction::None
            ));
        }
        let enabled = ui.has_d3_target();
        let frame = win
            .scene
            .as_mut()
            .ok_or("GPU unavailable")?
            .frame(&cv.content, &cv, &cv.glass, true)
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(frame.len() * 4);
        for px in frame {
            let [b, g, r, a] = px.to_le_bytes();
            let bg = |tone: u32| ((u32::from(255 - a) * tone + 127) / 255) as u8;
            pixels.extend_from_slice(&[
                b.saturating_add(bg(43)),
                g.saturating_add(bg(32)),
                r.saturating_add(bg(24)),
                255,
            ]);
        }
        std::fs::write(
            out.join(format!("touch-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        if ui.page != Page::Contacts {
            continue;
        }
        assert!(matches!(
            render(&mut ui, &mut cv, true, false),
            UiAction::None
        ));
        let sent = match render(&mut ui, &mut cv, false, true) {
            UiAction::TestTouch(0, 91) => true,
            UiAction::None => false,
            _ => panic!("unexpected action"),
        };
        println!(
            "{dir} {key} enabled={enabled} action={sent} gate={:?}",
            snap.watch.link.contact_target().err()
        );
        assert_eq!(enabled, sent);
        assert_eq!(enabled, key == "idle" && dir != "before");
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    }
    Ok(())
}
