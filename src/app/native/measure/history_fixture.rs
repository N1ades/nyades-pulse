use super::*;
use crate::{studio, watch::LinkState};
#[test]
#[ignore = "Creates a hidden D3D11 surface only, without starting the application."]
fn history_native_proof() -> Result<(), String> {
    let out = std::path::Path::new("target/history-fixtures/proof");
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    config::AUDIT.store(true, Ordering::Relaxed);
    let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
    let mut win = Surface::new(1220, 700, &WorkArea::default(), true)?;
    assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    let mut cv = Canvas::new()?;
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
    for key in [
        "rows", "picker", "error", "empty", "pulse", "interval", "sleeping", "paused", "chart",
    ] {
        snap.watch.link = LinkState::default();
        let mut ui = UiState::new(Settings::default(), false);
        ui.page = Page::History;
        ui.history.fixture(key);
        if key == "pulse" {
            ui.page = Page::Pulse;
            ui.settings.watch.live_hr = false;
            ui.timeline.fixture();
        }
        if matches!(key, "interval" | "sleeping" | "paused" | "chart") {
            use crate::watch::{ConnectedWatch, PeriodicHr, contact_gate::ContactDevice};
            ui.page = Page::Pulse;
            ui.settings.watch.live_hr = false;
            ui.timeline.fixture();
            if key != "chart" {
                ui.interval_fixture();
            }
            let w = ConnectedWatch {
                periodic_supported: true,
                layout_session: 91,
                contact_device: ContactDevice::CurrentD3,
                periodic_secs: 37,
                periodic_hr: match key {
                    "interval" => PeriodicHr::Off,
                    "paused" => PeriodicHr::Paused,
                    _ => PeriodicHr::Sleeping,
                },
                ..Default::default()
            };
            snap.watch.link = LinkState::Connected(Box::new(w));
        }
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
            assert!(matches!(
                ui.render_and_update(&mut cv, &snap, input),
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
            out.join(format!("history-{key}.png")),
            studio::encode_png_bgra(1220, 700, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(win.hwnd) }, 0);
    }
    Ok(())
}
