//! Native synthetic proof of the Auto Elbow screen. No Runtime or device I/O.
use super::*;
use crate::{
    elbow::tests::{path, rows},
    studio,
    vr_source::Fault,
    watch::{ConnectedWatch, LinkState, acc_api::Phase, arm_api::fixture},
};

const W: usize = 1220;
const H: usize = 700;
const SESSION: u64 = 77;
const AUTO: (f32, f32) = (580., 625.);
const RIGHT: (f32, f32) = (648., 153.);
const START_STOP: (f32, f32) = (824., 153.);

struct Proof {
    window: Surface,
    canvas: Canvas,
    ui: UiState,
    snapshot: AppSnapshot,
}

impl Proof {
    fn new() -> Result<Self, String> {
        // Match the native arm fixture: per-monitor v2, a 100% logical frame,
        // not an injected input event or a screenshot of the real desktop.
        config::AUDIT.store(true, Ordering::Relaxed);
        let _ = unsafe { SetProcessDpiAwarenessContext(-4) };
        let window = Surface::new(W, H, &WorkArea::default(), true)?;
        assert_eq!(unsafe { IsWindowVisible(window.hwnd) }, 0);
        let raw = crate::proto::Tlv::new()
            .str(0x0A, "Riva-B10")
            .str(0x07, "7.0.0.109(SP28C00M01)");
        let mut watch = ConnectedWatch {
            layout_session: SESSION,
            motion_link: 51,
            info: crate::proto::ProductInfo::parse(&raw),
            name: "HUAWEI WATCH D3".into(),
            ..Default::default()
        };
        watch.contact_device =
            crate::watch::contact_gate::ContactDevice::authenticated(true, &watch.info);
        watch.motion.phase = Phase::Ready;
        let snapshot = AppSnapshot {
            watch: crate::watch::WatchSnapshot {
                link: LinkState::Connected(Box::new(watch)),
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
        let mut ui = UiState::new(Settings::default(), false);
        ui.page = Page::Motion;
        ui.sync(&snapshot);
        Ok(Self {
            window,
            canvas: Canvas::new()?,
            ui,
            snapshot,
        })
    }

    fn render(&mut self, now: Instant, pos: (f32, f32), pressed: bool, clicked: bool) -> UiAction {
        self.canvas
            .begin(W as u32, H as u32, 1., self.ui.settings.theme.palette()[0]);
        self.canvas.start_workspace(true);
        self.ui.render_and_update(
            &mut self.canvas,
            &self.snapshot,
            InputState {
                mx: pos.0,
                my: pos.1,
                pressed,
                down: pressed,
                clicked,
                wheel: 0.,
                now,
            },
        )
    }

    fn click(&mut self, now: Instant, pos: (f32, f32)) -> UiAction {
        assert!(matches!(self.render(now, pos, true, false), UiAction::None));
        self.render(now, pos, false, true)
    }

    fn idle(&mut self, now: Instant) -> UiAction {
        self.render(now, (-90., -30.), false, false)
    }

    fn image(&mut self, dir: &std::path::Path, state: &str) -> Result<(), String> {
        assert_eq!(unsafe { IsWindowVisible(self.window.hwnd) }, 0);
        let canvas = &self.canvas;
        let frame = self
            .window
            .scene
            .as_mut()
            .ok_or("GPU unavailable")?
            .frame(&canvas.content, canvas, &canvas.glass, true)
            .map_err(|e| e.to_string())?;
        assert_eq!(frame.len(), W * H);
        let mut pixels = Vec::with_capacity(W * H * 4);
        for px in frame {
            let [b, g, r, a] = px.to_le_bytes();
            let bg = |tone| ((u32::from(255 - a) * tone + 127) / 255) as u8;
            pixels.extend_from_slice(&[
                b.saturating_add(bg(43)),
                g.saturating_add(bg(32)),
                r.saturating_add(bg(24)),
                255,
            ]);
        }
        std::fs::write(
            dir.join(format!("auto-elbow-{state}.png")),
            studio::encode_png_bgra(W as u32, H as u32, &pixels),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(unsafe { IsWindowVisible(self.window.hwnd) }, 0);
        Ok(())
    }

    fn tracking(&self, value: Result<crate::vr_source::Pose, Fault>) {
        self.ui.motion.auto.sim.as_ref().unwrap().push(value);
    }
}

#[test]
#[ignore = "Hidden native GPU proof with simulated SteamVR and watch streams"]
fn auto_elbow_native_proof() -> Result<(), String> {
    let dir = std::path::Path::new("target/arm-fixtures/proof");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut p = Proof::new()?;
    let t = Instant::now();

    assert!(matches!(p.click(t, AUTO), UiAction::None));
    assert!(matches!(p.click(t, RIGHT), UiAction::None));
    assert!(matches!(p.click(t, START_STOP), UiAction::None));
    assert!(p.ui.authorize_auto(true));
    p.tracking(Err(Fault::Missing));
    assert!(matches!(p.idle(t), UiAction::None));
    assert!(p.ui.motion.auto.frame.is_none());
    p.image(dir, "waiting-steamvr")?;

    let (mut pose, _) = path(0);
    pose.at = t;
    p.tracking(Ok(pose));
    assert!(matches!(p.idle(t), UiAction::PreviewArm(SESSION)));
    let (r, feed) = fixture::start(SESSION);
    p.ui.connect_auto(SESSION, t, |_| Ok(r));

    let mut now = t;
    let mut saw_ik = false;
    for i in 0..49 {
        now = t + Duration::from_millis(i * 203 / 2);
        let (mut pose, gravity) = path(i);
        pose.at = now;
        p.tracking(Ok(pose));
        feed.push(rows(now, i, gravity, if i % 7 == 0 { 80 } else { 0 }));
        assert!(matches!(p.idle(now), UiAction::None));
        assert!(!feed.cancelled(), "synthetic path stopped at batch {i}");
        if !saw_ik
            && p.ui
                .motion
                .auto
                .frame
                .as_ref()
                .is_some_and(|f| f.hypotheses.is_none())
        {
            p.image(dir, "active-ik")?;
            saw_ik = true;
        }
    }
    assert!(
        saw_ik,
        "fresh poses must show IK before range evidence is ready"
    );
    assert!(
        p.ui.motion
            .auto
            .frame
            .as_ref()
            .unwrap()
            .hypotheses
            .is_some()
    );
    p.image(dir, "active-range")?;

    // No fresh publish: the mailbox must not keep showing the last live arc.
    now += Duration::from_millis(201);
    assert!(matches!(p.idle(now), UiAction::None));
    assert!(p.ui.motion.auto.frame.is_none());
    assert!(
        feed.cancelled(),
        "stale tracking must close the synthetic dual lease"
    );
    p.image(dir, "stale")?;

    // Confirm Stop through the synthetic worker, never by bypassing the UI.
    feed.finish(true);
    p.ui.sync(&p.snapshot);
    assert!(matches!(p.idle(now), UiAction::None));
    assert!(p.ui.motion.auto.frame.is_none());
    p.image(dir, "stopped")?;
    Ok(())
}

#[test]
#[ignore = "Hidden native GPU comparative proof, no real runtime or watch"]
fn auto_elbow_temporal_variants_proof() -> Result<(), String> {
    use crate::elbow::temporal::{ViewState, Waist};
    let dir = std::path::Path::new("target/temporal-fixtures/gpu");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let mut p = Proof::new()?;
    p.snapshot.watch.link = Default::default();
    let _ = p.click(t, AUTO);
    let _ = p.click(t, (105., 193.)); // Baseline
    let _ = p.click(t, RIGHT);
    let _ = p.click(t, START_STOP);
    assert!(p.ui.authorize_auto(true));
    let now = t + Duration::from_millis(10);
    let mut pose = crate::elbow::tests::pose(now, [0.30, 1.34, -0.43]);
    pose.at = now;
    p.tracking(Ok(pose));
    assert!(matches!(p.idle(now), UiAction::None));
    let base = p.ui.motion.auto.frame.ok_or("no optical-only frame")?;
    let d =
        p.ui.motion
            .auto
            .diagnostic()
            .ok_or("no baseline diagnostic")?;
    assert_eq!(d.views[0].state, ViewState::Inferred);
    assert_eq!(d.views[1].state, ViewState::NeedsWaist);
    assert_eq!(d.views[2].state, ViewState::NoD3);
    p.image(dir, "baseline-optical")?;

    assert!(matches!(p.click(now, (233., 193.)), UiAction::None));
    assert!(p.ui.motion.auto.frame.is_none());
    p.image(dir, "torso-needs-waist")?;

    let now = now + Duration::from_millis(15);
    pose.at = now;
    p.tracking(Ok(pose));
    let s = pose.head;
    p.ui.motion.auto.sim_waist = Some(Waist {
        at: now,
        epoch: pose.epoch,
        pos: [s[0] - 0.34, s[1] - 0.63, s[2] + 0.12],
    });
    assert!(matches!(p.idle(now), UiAction::None));
    let torso =
        p.ui.motion
            .auto
            .frame
            .ok_or("verified fixture waist did not render")?;
    assert_ne!(torso.estimate, base.estimate);
    assert_eq!(
        p.ui.motion.auto.diagnostic().unwrap().views[1].state,
        ViewState::Inferred
    );
    p.image(dir, "torso-soft")?;

    assert!(matches!(p.click(now, (361., 193.)), UiAction::None));
    assert!(p.ui.motion.auto.frame.unwrap().hypotheses.is_none());
    p.image(dir, "hybrid-no-watch")?;
    p.ui.window_blur();
    assert!(p.ui.motion.auto.frame.is_none() && !p.ui.motion.auto.dirty());
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
#[ignore = "Hidden native dashboard setting; no provider, device or SteamVR"]
fn dashboard_switch_visible_without_opening_a_device() -> Result<(), String> {
    use crate::vr_dashboard::{Status, with_status};
    let d = std::path::Path::new("target/dashboard-fixtures/gpu");
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let mut p = Proof::new()?;
    p.snapshot.watch.link = Default::default();
    let _ = p.click(t, AUTO);
    let _ = p.idle(t);
    p.image(d, "dashboard-off")?;
    with_status(Status::Enabled, || {
        assert!(matches!(p.idle(t), UiAction::None));
        assert!(matches!(
            p.click(t, (527., 193.)),
            UiAction::Dashboard(false)
        ));
        assert!(matches!(p.idle(t), UiAction::None));
        p.image(d, "dashboard-waiting")
    })?;
    p.ui.window_blur();
    assert!(p.ui.motion.auto.frame.is_none());
    assert!(!p.ui.motion.auto.dirty());
    Ok(())
}
