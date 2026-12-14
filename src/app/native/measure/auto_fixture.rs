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
    let UiAction::PreviewArm(ticket) = p.idle(t) else { panic!("no arm request") };
    assert_eq!(ticket.session, SESSION);
    let (r, feed) = fixture::start(SESSION);
    p.ui.connect_auto(ticket, t, |_| Ok(r));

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

#[cfg(feature = "vr-dashboard")]
#[test]
#[ignore = "Hidden native proof, scripted optical mailbox only"]
fn rc31_first_loss_clears_the_visible_preview_even_on_dashboard_release() -> Result<(), String> {
    let dir = std::path::Path::new("target/wrist-qa/desktop-rc31");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let mut p = Proof::new()?;
    p.snapshot.watch.link = Default::default();
    let _ = p.click(t, AUTO);
    let _ = p.click(t, RIGHT);
    let _ = p.click(t, (233., 193.));
    let _ = p.click(t, START_STOP);
    let _ = p.idle(t);
    assert!(!p.ui.motion.auto.dirty());
    p.image(dir, "waist-offline")?;
    let _ = p.click(t, (105., 193.));
    let _ = p.click(t, START_STOP);
    assert!(p.ui.authorize_auto(true));
    let mut pose = path(0).0;
    pose.at = t;
    p.tracking(Ok(pose));
    let _ = p.idle(t);
    assert!(p.ui.motion.auto.frame.is_some());
    p.image(dir, "before-loss")?;
    let _ = p.render(t, (530., 193.), true, false);
    p.tracking(Err(Fault::Hand));
    let lost = t + Duration::from_millis(1);
    assert!(matches!(p.render(lost, (530., 193.), false, true), UiAction::Dashboard(true)));
    assert!(p.ui.motion.auto.frame.is_none() && p.ui.motion.auto.diagnostic().is_none());
    p.image(dir, "loss-release")?;
    let _ = p.idle(t + Duration::from_secs(2));
    assert!(p.ui.motion.auto.frame.is_none() && p.ui.motion.auto.diagnostic().is_none());
    p.image(dir, "loss-2s")?;
    pose.at = t + Duration::from_millis(2010);
    p.tracking(Ok(pose));
    let _ = p.idle(pose.at);
    assert!(p.ui.motion.auto.frame.is_some());
    p.image(dir, "recovered")?;
    let _ = p.click(pose.at, (233., 193.));
    let _ = p.idle(pose.at);
    assert!(p.ui.motion.auto.frame.is_none());
    assert_eq!(p.ui.motion.auto.status(), "Waist input unavailable");
    p.image(dir, "waist-during-preview")?;
    p.ui.window_blur();
    Ok(())
}

#[cfg(feature = "vr-dashboard")]
#[test]
#[ignore = "Hidden native proof, scripted optical mailbox and real frame scheduler"]
fn rc32_first_loss_repaints_even_with_a_stationary_pointer_and_retires_stop() -> Result<(), String> {
    let dir = std::path::Path::new("target/wrist-qa/desktop-rc32");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for (index, fault) in [Fault::Stale, Fault::Changed, Fault::Failed].into_iter().enumerate() {
        let t = Instant::now();
        let mut p = Proof::new()?;
        p.snapshot.watch.link = Default::default();
        p.ui.sync(&p.snapshot);
        for button in [AUTO, RIGHT, (105., 193.), START_STOP] {
            let _ = p.click(t, button);
        }
        assert!(p.ui.authorize_auto(true));
        let mut gate = crate::app::frame::Frames::default();
        let mut settled = 0;
        for i in 0..50 {
            let now = t + Duration::from_millis(i * 80);
            if i < 20 {
                let mut pose = path(i).0;
                pose.at = now;
                p.tracking(Ok(pose));
            } else if i == 20 {
                p.tracking(Err(fault));
            }
            let input = InputState {
                mx: START_STOP.0, my: START_STOP.1, now, pressed: false,
                down: false, clicked: false, wheel: 0.,
            };
            let redraw = gate.should_paint(&p.ui, &p.snapshot, input, (W, H), false);
            if redraw {
                p.ui.sync(&p.snapshot);
                let _ = p.render(now, START_STOP, false, false);
                assert!(p.ui.authorize_auto(true));
            } else if i > 21 {
                settled += 1;
            }
            if i == 20 || i == 21 {
                assert!(redraw, "no terminal redraw for {fault:?}, frame {i}");
                assert!(!p.ui.motion.auto.dirty() && p.ui.motion.auto.diagnostic().is_none());
                assert!(p.ui.motion.auto.frame.is_none());
            }
            if matches!(i, 19 | 20 | 21 | 49) {
                p.image(dir, &format!("retire-{index}-{i}"))?;
            }
        }
        assert!(settled > 10, "terminal redraw cannot spin in idle");
        let later = t + Duration::from_millis(4010);
        let _ = p.click(later, START_STOP);
        assert!(p.ui.authorize_auto(true));
        assert!(!p.ui.motion.auto.dirty(), "a click on the previous Stop became Start");
        let _ = p.click(later, (200., 502.));
        assert!(p.ui.motion.auto.dirty() && p.ui.authorize_auto(true));
        p.ui.window_blur();
    }
    Ok(())
}

#[cfg(all(feature = "vr-dashboard",dashboard_native))]
#[test]
#[ignore = "Offline click proof; requires the reviewed native demo archive, no real runtime or watch"]
fn wrist_desktop_example_without_any_device() -> Result<(), String> {
    let dir = std::path::Path::new("target/wrist-qa/desktop");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let mut p = Proof::new()?;
    p.snapshot.watch.link = Default::default();
    let _ = p.click(t, AUTO);
    let _ = p.idle(t);
    p.image(dir, "idle")?;
    let snapshot = |p:&Proof| {
        let c=&p.canvas;
        c.content.iter().chain(&c.pixels).copied().collect::<Vec<_>>()
    };
    let entry = snapshot(&p);
    let example = (821., 614.);
    assert!(matches!(p.click(t, example), UiAction::None));
    let _ = p.idle(t);
    let first = snapshot(&p);
    let changed = |a: &[u32], b: &[u32]| a.iter().zip(b).filter(|(x,y)| x != y).count();
    p.image(dir, "3d-angle")?;
    assert!(changed(&first, &entry) > 40000, "no visible local 3D view: {} pixels", changed(&first, &entry));
    for (idx, position) in [(527., 612.), (648., 612.), (398., 612.)].into_iter().enumerate() {
        let prior = snapshot(&p);
        assert!(matches!(p.click(t,position), UiAction::None));
        let _ = p.idle(t);
        assert!(changed(&snapshot(&p), &prior) > 2500, "angle did not change");
        assert!(!p.ui.motion.auto.dirty() && p.ui.motion.auto.diagnostic().is_none());
        p.image(dir, &format!("3d-view-{idx}"))?;
    }
    let later=t+Duration::from_millis(560);
    let _=p.idle(later);
    assert!(changed(&snapshot(&p),&first)>900,"no motion in the example");
    assert!(matches!(p.click(later,START_STOP),UiAction::None));
    let _=p.idle(later);
    let paused=snapshot(&p);
    p.image(dir,"paused")?;
    let _=p.idle(later+Duration::from_secs(2));
    assert!(changed(&snapshot(&p),&paused)<30,"pause did not freeze");
    assert!(matches!(p.click(later,(534.,153.)),UiAction::None));
    let _=p.idle(later);
    assert!(changed(&snapshot(&p),&paused)>2500,"example hand did not mirror");
    p.image(dir,"mirror")?;
    assert!(matches!(p.click(later,(350.,192.)),UiAction::None));
    let _=p.idle(later);
    assert!(changed(&snapshot(&p),&entry)>40000,"active example leaked a hit to live controls");
    assert!(matches!(p.click(t, example), UiAction::None));
    let _ = p.idle(t);
    assert!(!p.ui.motion.auto.dirty() && p.ui.motion.auto.diagnostic().is_none());
    assert!(changed(&snapshot(&p), &entry) < 1500, "example leaked after close");
    let _=p.click(t,RIGHT);
    let _=p.idle(t);
    let live_right=snapshot(&p);
    let _=p.click(t,example);
    let _=p.click(t,(534.,153.));
    let _=p.idle(t);
    assert!(matches!(p.ui.on_key(crate::ui::Key::Escape,None),UiAction::None));
    let _=p.idle(t);
    assert!(changed(&snapshot(&p),&live_right)<1500,"Esc did not return to live right");
    assert!(!p.ui.motion.auto.dirty() && p.ui.motion.auto.diagnostic().is_none());
    let mut entrypoint=Proof::new()?;
    entrypoint.snapshot.watch.link=Default::default();
    let _=entrypoint.idle(t);
    entrypoint.image(dir,"first")?;
    assert!(matches!(entrypoint.click(t,(763.,335.)),UiAction::None));
    let _=entrypoint.idle(t);
    entrypoint.image(dir,"direct")?;
    assert!(entrypoint.ui.motion.auto.open && !entrypoint.ui.motion.auto.dirty());
    assert!(changed(&snapshot(&entrypoint),&first)<1500,"direct link opens a different screen");

    Ok(())
}
