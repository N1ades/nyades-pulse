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

#[test]
#[ignore = "Requires D3D11. Only the hidden test render target; no device."]
fn live_hr_release_native_proof() -> Result<(), String> {
    use crate::watch::LiveHrRelease::{Acknowledged, Idle, Stopping, Unverified};
    let out = std::path::Path::new("target/hr-fixtures/proof");
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    config::AUDIT.store(true, Ordering::Relaxed);
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(Settings::default(), false);
    ui.page = Page::Pulse;
    let mut snap = AppSnapshot {
        watch: crate::watch::WatchSnapshot {
            link: LinkState::default(),
            account_linked: false,
            account_hint: String::new(),
        },
        hr: Default::default(),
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
    for (key, release, outstanding) in [
        ("live", Idle, false),
        ("stopping", Stopping, true),
        ("ack", Acknowledged, false),
        ("unverified", Unverified, true),
        ("idle", Idle, false),
        ("wrist-off", Acknowledged, false),
        ("wrist-on", Acknowledged, false),
        ("wrist-unknown", Idle, false),
        ("wrist-interval", Acknowledged, false),
    ] {
        let enabled = key == "live" || matches!(key, "wrist-off" | "wrist-on" | "wrist-unknown");
        ui.settings.watch.live_hr = enabled;
        snap.hr = Default::default();
        if enabled {
            snap.hr.live = true;
            snap.hr.bpm = 73;
            snap.hr.history = vec![(72, 72), (73, 72)];
        }
        let mut current = w.clone();
        current.bg_hr_active = key == "live" || release == Stopping;
        if key.starts_with("wrist-") {
            current.contact_device = crate::watch::contact_gate::ContactDevice::authenticated(true,&current.info);
            current.live_wrist_paused = true;
            current.wrist_epoch = 1;
            current.off_wrist = matches!(key, "wrist-off" | "wrist-interval");
            current.wear = match key {
                "wrist-unknown" => crate::watch::WearState::Unknown,
                "wrist-on" => crate::watch::WearState::OnWrist,
                _ => crate::watch::WearState::OffWrist,
            };
            if key == "wrist-interval" {
                current.periodic_supported = true;
                current.periodic_hr = crate::watch::PeriodicHr::Sleeping;
                current.periodic_secs = 60;
            }
        }
        current.live_hr_release = release;
        current.live_hr_needs_reconnect = outstanding;
        snap.watch.link = LinkState::Connected(Box::new(current));
        for _ in 0..2 {
            ui.sync(&snap);
            cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            let input = InputState {
                mx: -600.,
                my: -600.,
                pressed: false,
                down: false,
                clicked: false,
                wheel: 0.,
                now: Instant::now(),
            };
            assert!(matches!(ui.render_and_update(&mut cv, &snap, input), UiAction::None));
        }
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
            out.join(format!("hr-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    }
    Ok(())
}

#[test]
#[ignore = "Requires D3D11. Only the hidden test render target; no device."]
fn pulse_call_native_proof() -> Result<(), String> {
    let out = std::path::Path::new("target/call-fixtures/proof");
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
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
    let raw = crate::proto::Tlv::new()
        .str(0x0A, "Riva-B10")
        .str(0x07, "7.0.0.109(SP28C00M01)");
    let mut w = ConnectedWatch {
        layout_session: 91,
        info: crate::proto::ProductInfo::parse(&raw),
        name: "HUAWEI WATCH D3".into(),
        ..Default::default()
    };
    assert_eq!(w.info.model, "Riva-B10");
    w.contact_device = crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
    for (key, active,status) in [
        ("open",false,""),
        ("idle",false,""),
        ("on",true,"Start acknowledged"),
        ("failed",true,"Start and Stop not verified."),
        ("details",true,"Stop not verified. Check your watch."),
        ("alerts",true,"Stop not verified. Check your watch."),
        ("ordered",false,"OK by order. No further pulses."),
        ("ack",false,"Stop acknowledged"),
    ] {
        ui.page=if key=="alerts"{Page::Alerts}else{Page::Contacts};
        ui.overlay=if key=="open"||key=="alerts"{crate::ui::Overlay::None}else{crate::ui::Overlay::CallTest};
        let mut current = w.clone();
        current.call_id = active.then_some(101);
        current.call_status = status;
        use crate::call::session_trace::{Observation,ResultKind::*,Trace};
        let obs=|result,ms|Some(Observation{result,ms});
        current.call_trace=match key{
            "failed"=>Trace{start:obs(Timeout,800),end:obs(UnlinkedOk,20),idle:obs(OtherStage,47),dismiss:obs(Sent,1)},
            "details"|"alerts"=>Trace{start:obs(Matched,92),end:obs(Refused,28),idle:obs(Timeout,525),dismiss:obs(Sent,1)},
            "ack"=>Trace{start:obs(Matched,27),end:obs(Matched,30),idle:obs(Matched,19),dismiss:obs(Sent,1)},
            "ordered"=>Trace{start:obs(Ordered,27),end:obs(Ordered,30),idle:obs(Ordered,19),dismiss:obs(Sent,1)},
            _=>Trace::default()
        };
        snap.watch.link = LinkState::Connected(Box::new(current));
        ui.settings.call=crate::call::Pattern::default();
        for _ in 0..2 {
            ui.sync(&snap);
            cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            let input = InputState {
                mx: -600.,
                my: -600.,
                pressed: false,
                down: false,
                clicked: false,
                wheel: 0.,
                now: Instant::now(),
            };
            assert!(matches!(ui.render_and_update(&mut cv, &snap, input), UiAction::None));
        }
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
            out.join(format!("call-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    }
    Ok(())
}

#[test]
#[ignore = "Requires D3D11. Only the hidden test render target; no device."]
fn motion_native_proof() -> Result<(), String> {
    use crate::watch::{WatchCmd,acc_api::{Phase,View}};
    let out = std::path::Path::new("target/acc-fixtures/proof");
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
    let raw = crate::proto::Tlv::new()
        .str(0x0A, "Riva-B10")
        .str(0x07, "7.0.0.109(SP28C00M01)");
    let mut w = ConnectedWatch {
        layout_session: 91,
        info: crate::proto::ProductInfo::parse(&raw),
        name: "HUAWEI WATCH D3".into(),
        ..Default::default()
    };
    assert_eq!(w.info.model, "Riva-B10");
    w.contact_device=crate::watch::contact_gate::ContactDevice::authenticated(true,&w.info);
    let mut lease:Option<crate::watch::acc_api::Request>=None;
    for (key,phase) in [("ready",Phase::Ready),("live",Phase::Live),("uncertain",Phase::Unverified)] {
        let v=View{
            phase, serial:lease.as_ref().map_or(0, |r|r.serial),
            count:if phase==Phase::Ready{0}else{170},
            axes:(phase==Phase::Live).then_some([-17,518,-959]),
            rate_tenths:(phase==Phase::Live).then_some(980),
            note:if phase==Phase::Unverified {"No matching Stop reply. Check your watch."} else {""},
        };
        if phase==Phase::Unverified {lease.as_ref().unwrap().finish();}
        w.motion=v;
        snap.watch.link=LinkState::Connected(Box::new(w.clone()));
        for _ in 0..2 {
            ui.sync(&snap);
            cv.begin(1220, 700, 1., ui.settings.theme.palette()[0]);
            cv.start_workspace(true);
            let input = InputState {
                mx: -600.,
                my: -600.,
                pressed: false,
                down: false,
                clicked: false,
                wheel: 0.,
                now: Instant::now(),
            };
            assert!(matches!(ui.render_and_update(&mut cv, &snap, input), UiAction::None));
        }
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
            out.join(format!("acc-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
        if phase==Phase::Ready {
            let press=InputState{mx:809.,my:160.,pressed:true,down:true,clicked:false,wheel:0.,now:Instant::now()};
            let _=ui.render_and_update(&mut cv,&snap,press);
            let act=ui.render_and_update(&mut cv,&snap,InputState{pressed:false,down:false,clicked:true,..press});
            let UiAction::Watch(WatchCmd::StartMotion(req))=act else{return Err("No foreground Start control".into())};
            // No Runtime or I/O. Feed only the synthetic state back.
            lease=Some(req);
        }
    }
    Ok(())
}
