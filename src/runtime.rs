//! Single-process Runtime connecting Watch D3 RFCOMM worker, live HR/HRV stats,
//! `VRChat` OSC output, and the UI window directly (zero child-process IPC!).

use crate::config::{OscFlags, Settings};
use crate::contact::{ContactInput, ContactStatus};
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use crate::osc::{OscDiscovery, OscEngine, Telemetry};
use crate::watch::{self, WatchCmd, WatchControl, WatchEvent, WatchSnapshot};
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

mod view;
pub use view::*;

struct HrTracker {
    live: bool,
    bpm: u16,
    smoothed: f32,
    baseline_bpm: f32,
    spike_active: bool,
    min_bpm: u16,
    max_bpm: u16,
    rr_ring: VecDeque<f32>,
    hrv_ms: Option<f32>,
    avg_win: VecDeque<u16>,
    history: VecDeque<(u16, u16)>,
    last_beat: Option<Instant>,
    last_hist: Option<Instant>,
}

impl Default for HrTracker {
    fn default() -> Self {
        Self {
            live: false,
            bpm: 0,
            smoothed: 0.0,
            baseline_bpm: 0.0,
            spike_active: false,
            min_bpm: 0,
            max_bpm: 0,
            rr_ring: VecDeque::with_capacity(24),
            hrv_ms: None,
            avg_win: VecDeque::with_capacity(32),
            history: VecDeque::with_capacity(124),
            last_beat: None,
            last_hist: None,
        }
    }
}

impl HrTracker {
    fn avg(&self) -> u16 {
        if self.avg_win.is_empty() {
            return self.bpm;
        }
        let sum: u32 = self.avg_win.iter().map(|&v| u32::from(v)).sum();
        (sum / self.avg_win.len() as u32) as u16
    }

    fn ingest(&mut self, bpm: u16, rr_ms: u16, smooth_pct: u8) {
        if bpm == 0 {
            return;
        }
        self.live = true;
        self.bpm = bpm;
        self.last_beat = Some(Instant::now());
        let alpha = 1.0 - (f32::from(smooth_pct) / 100.0).clamp(0.0, 0.99);
        self.smoothed = if self.smoothed <= 1.0 {
            f32::from(bpm)
        } else {
            self.smoothed + (f32::from(bpm) - self.smoothed) * alpha
        };
        if self.baseline_bpm <= 1.0 {
            self.baseline_bpm = f32::from(bpm);
        } else {
            // Track personal baseline slowly; resist rapid upward pull during spikes so HeartSpike stays expressive.
            let delta = self.smoothed - self.baseline_bpm;
            let base_alpha = if delta > 8.0 { 0.004 } else { 0.015 };
            self.baseline_bpm += delta * base_alpha;
        }
        let spike_delta = (self.smoothed - self.baseline_bpm).max(0.0);
        if !self.spike_active && spike_delta >= 12.0 {
            self.spike_active = true;
        } else if self.spike_active && spike_delta < 8.0 {
            self.spike_active = false;
        }
        if self.min_bpm == 0 || bpm < self.min_bpm {
            self.min_bpm = bpm;
        }
        if bpm > self.max_bpm {
            self.max_bpm = bpm;
        }
        let now = Instant::now();
        if self.last_hist.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(850)) {
            self.last_hist = Some(now);
            self.avg_win.push_back(bpm);
            while self.avg_win.len() > 30 {
                self.avg_win.pop_front();
            }
            self.history.push_back((bpm, self.avg()));
            while self.history.len() > 120 {
                self.history.pop_front();
            }
        }
        let rr = f32::from(rr_ms);
        if (350.0..=1500.0).contains(&rr) {
            self.rr_ring.push_back(rr);
            while self.rr_ring.len() > 20 {
                self.rr_ring.pop_front();
            }
            if self.rr_ring.len() >= 4 {
                let mut sum_sq = 0.0f32;
                let mut prev = None;
                let mut cnt = 0u32;
                for &v in &self.rr_ring {
                    if let Some(p) = prev {
                        let d: f32 = v - p;
                        // Reject missed-PPG double-beat artifacts (> 250 ms jump) from RMSSD.
                        if d.abs() <= 250.0 {
                            sum_sq += d * d;
                            cnt += 1;
                        }
                    }
                    prev = Some(v);
                }
                if cnt >= 2 {
                    self.hrv_ms = Some((sum_sq / cnt as f32).sqrt());
                }
            }
        }
    }

    fn check_stale(&mut self) {
        if self.live && self.last_beat.is_some_and(|t| t.elapsed() >= Duration::from_secs(40)) {
            self.live = false;
            self.bpm = 0;
            self.smoothed = 0.0;
            self.spike_active = false;
        }
    }

    fn reset(&mut self) {
        self.min_bpm = if self.live { self.bpm } else { 0 };
        self.max_bpm = self.min_bpm;
        self.baseline_bpm = if self.live { f32::from(self.bpm) } else { 0.0 };
        self.spike_active = false;
        self.history.clear();
        self.avg_win.clear();
        self.rr_ring.clear();
        self.hrv_ms = None;
    }

    fn snapshot(&self, beat_pulse: bool) -> HrSnapshot {
        let spike_delta = if self.live && self.baseline_bpm > 1.0 {
            (self.smoothed - self.baseline_bpm).max(0.0)
        } else {
            0.0
        };
        let heart_spike = ((spike_delta - 4.0) / 14.0).clamp(0.0, 1.0);
        HrSnapshot {
            age_seconds: self.last_beat.map(|t| t.elapsed().as_secs().min(40) as u32),
            live: self.live,
            bpm: self.bpm,
            smoothed_bpm: self.smoothed,
            avg_bpm: self.avg(),
            min_bpm: self.min_bpm,
            max_bpm: self.max_bpm,
            baseline_bpm: self.baseline_bpm.round() as u16,
            heart_spike,
            heart_spike_active: self.live && self.spike_active,
            hrv_ms: self.hrv_ms,
            beat_pulse,
            history: self.history.iter().copied().collect(),
        }
    }
}

pub struct Runtime {
    settings: RwLock<Settings>,
    hr: Mutex<HrTracker>,
    live_hr: Arc<watch::LiveHrGate>,
    watch_snap: Mutex<(WatchSnapshot, u64, String)>,
    app_snap: Mutex<AppSnapshot>,
    watch_ctrl: WatchControl,
    ble_hr: crate::ble_hr::BleHrControl,
    history: crate::history::Recorder,
    stopping: AtomicBool,
    contact_epoch: Arc<AtomicU64>,
    receiver:Mutex<ContactInput>,
    feedback:Mutex<Feedback>,
    gesture_osc_queue: Mutex<Vec<(String, crate::osc::OscVal, crate::osc::OscVal, Duration)>>,
    tracker: crate::vr_tracker::Service,
}

impl Runtime {
    pub fn start(initial: Settings, on_tip: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        let initial_flags = initial.watch.flags;
        let initial_city = initial.watch.weather_city.clone();
        let initial_tracker = initial.tracker;
        let initial_gesture = initial.gesture.clone();
        let hr = Mutex::new(HrTracker::default());
        let watch_snap = Mutex::new((WatchSnapshot::default(), 0u64, String::new()));

        let rt = Arc::new_cyclic(|weak: &std::sync::Weak<Self>| {
            let weak_cb = weak.clone();
            let emit = Arc::new(move |ev: WatchEvent| {
                if let Some(this) = weak_cb.upgrade()
                    && let Some((mac, session)) = this.on_watch_event(ev)
                {
                    this.spawn_audio_restore(mac, session);
                }
            });
            let live_hr = Arc::new(watch::LiveHrGate::new(initial.watch.live_hr));
            let history = crate::history::Recorder::start();
            let watch_ctrl = watch::spawn(Arc::clone(&live_hr), initial_flags, initial_city, emit);
            if initial.watch.device_mode == crate::config::DeviceMode::PhoneBridge {
                watch_ctrl.send(WatchCmd::SetBridgeTarget {
                    enabled: true,
                    host: initial.watch.bridge_host.clone(),
                    port: initial.watch.bridge_port,
                    pin: initial.watch.bridge_pin.clone(),
                });
            }
            let weak_ble = weak.clone();
            let ble_hr = crate::ble_hr::BleHrControl::spawn(Arc::new(move |sample| {
                if let Some(this) = weak_ble.upgrade() {
                    this.on_ble_hr_sample(sample);
                }
            }));
            let epoch=Arc::new(AtomicU64::new(0));
            let weak_sess = weak.clone();
            let weak_arm = weak.clone();
            let weak_gest = weak.clone();
            let tracker = crate::vr_tracker::Service::start(
                initial_tracker,
                initial_gesture,
                Arc::new(move || {
                    let this = weak_sess.upgrade()?;
                    let g = this.watch_snap.lock().ok()?;
                    g.0.link.connected().map(|w| w.layout_session)
                }),
                Arc::new(move |sess| {
                    let this = weak_arm.upgrade()?;
                    this.start_arm(sess).ok()
                }),
                Arc::new(move |kind, action| {
                    if let Some(this) = weak_gest.upgrade() {
                        this.on_wrist_gesture(kind, action);
                    }
                }),
            );
            Self {
                settings: RwLock::new(initial),
                hr,
                live_hr,
                watch_snap,
                app_snap: Mutex::new(AppSnapshot::default()),
                watch_ctrl,
                ble_hr,
                history,
                stopping: AtomicBool::new(false),
                receiver:Mutex::new(ContactInput::with_epoch(Arc::clone(&epoch))),
                feedback:Mutex::new(Feedback::default()),
                gesture_osc_queue: Mutex::new(Vec::new()),
                contact_epoch: epoch,
                tracker,
            }
        });

        let router=Arc::clone(&rt);
        if thread::Builder::new().name("touch-input".into()).spawn(move||router.router_loop()).is_err()
            && let Ok(mut f)=rt.feedback.lock() {
            f.status=ContactStatus::PortUnavailable;
        }
        let r2 = rt.clone();
        let _ = thread::Builder::new()
            .name("osc-loop".into())
            .spawn(move || r2.osc_loop(&on_tip));
        rt
    }

    fn on_watch_event(&self, ev: WatchEvent) -> Option<(String, u64)> {
        match ev {
            WatchEvent::State(snap) => {
                let mut connected_now: Option<(String, u64)> = None;
                if let Ok(mut g) = self.watch_snap.lock() {
                    let previous=g.0.link.connected();
                    let next=snap.link.connected();
                    if previous.map(|w| w.layout_session) != next.map(|w| w.layout_session) {
                        self.live_hr.cancel_periodic();
                        if let Some(w) = next {
                            connected_now = Some((w.mac_str.clone(), w.layout_session));
                        }
                    }
                    if g.0.link.contact_target().ok().map(|w|(&w.mac_str,w.layout_session))
                        != snap.link.contact_target().ok().map(|w|(&w.mac_str,w.layout_session))
                        && let Ok(mut input)=self.receiver.lock(){
                        input.invalidate_watch();
                    }
                    if previous.map(|w|&w.mac_str)!=next.map(|w|&w.mac_str)
                        || next.is_some_and(|w| w.off_wrist || w.live_wrist_paused)
                            && !previous.is_some_and(|w| w.off_wrist || w.live_wrist_paused) {
                        if let Ok(mut h)=self.hr.lock(){*h=HrTracker::default();}
                    }
                    g.0 = snap;
                }
                return connected_now;
            }
            WatchEvent::LiveBeat { bpm, intervals, ticket, readings } => {
                // Both consumers use the same guard. An Off commit drains
                // the admitted callback. Late reports cannot enter the DB.
                if let Ok(cfg) = self.settings.read()
                    && cfg.watch.live_hr && self.live_hr.accepts(ticket)
                    && !self.stopping.load(Ordering::Acquire)
                {
                    self.history.record(readings);
                    if let Some(bpm) = bpm && let Ok(mut h) = self.hr.lock() {
                        if intervals.is_empty() {
                            h.ingest(bpm, 0, cfg.osc.smooth_pct);
                        } else {
                            for rr in intervals { h.ingest(bpm, rr, cfg.osc.smooth_pct); }
                        }
                    }
                }
            }
            WatchEvent::Periodic { serial, readings } => {
                if let Ok(cfg) = self.settings.read() && !cfg.watch.live_hr
                    && !self.stopping.load(Ordering::Acquire) {
                    self.live_hr.admit_periodic(serial, || self.history.record(readings));
                }
            }
            WatchEvent::WithoutRequest { epoch, readings } => {
                if let Ok(cfg) = self.settings.read() && !cfg.watch.live_hr
                    && self.live_hr.accepts_unrequested(Some(epoch))
                    && !self.stopping.load(Ordering::Acquire) {
                    // History only. Do not wake the tracker or forward via OSC.
                    self.history.record(readings);
                }
            }
            WatchEvent::Readings(readings) => {
                if !self.stopping.load(Ordering::Acquire) { self.history.record(readings); }
            }
            WatchEvent::LiveWeather { city, temp_c, icon } => {
                if let Ok(mut g) = self.settings.write() {
                    g.watch.weather_city = city;
                    g.watch.weather_temp_c = temp_c;
                    g.watch.weather_cond = crate::config::WeatherCond::from_code(icon);
                }
            }
            WatchEvent::Notice(msg) => {
                if let Ok(mut g) = self.watch_snap.lock() {
                    g.1 = g.1.wrapping_add(1);
                    g.2 = msg;
                }
            }
        }
        None
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn update_settings(&self, next: Settings) {
        let wflags = next.watch.flags;
        let wcity = next.watch.weather_city.clone();
        let next_bridge = (
            next.watch.device_mode == crate::config::DeviceMode::PhoneBridge,
            next.watch.bridge_host.clone(),
            next.watch.bridge_port,
            next.watch.bridge_pin.clone(),
        );
        let Ok(mut g) = self.settings.write() else { return };
        let changed_watch = g.watch.flags != wflags || g.watch.weather_city != wcity;
        let prev_bridge = (
            g.watch.device_mode == crate::config::DeviceMode::PhoneBridge,
            g.watch.bridge_host.clone(),
            g.watch.bridge_port,
            g.watch.bridge_pin.clone(),
        );
        let changed_bridge = prev_bridge != next_bridge;
        if g.watch.live_hr != next.watch.live_hr {
            self.watch_ctrl.cancel_call(None);
            self.live_hr.set(next.watch.live_hr);
            if let Ok(mut h) = self.hr.lock() { *h = HrTracker::default(); }
            if let Ok(mut snap) = self.app_snap.lock() { snap.hr = HrSnapshot::default(); }
        }
        if g.contact != next.contact || g.osc.port != next.osc.port || g.osc.flags != next.osc.flags || g.osc.custom_routes != next.osc.custom_routes {
            self.contact_epoch.fetch_add(1, Ordering::AcqRel);
        }
        let next_tracker = next.tracker;
        let next_gesture = next.gesture.clone();
        let changed_tracker = g.tracker != next_tracker;
        let changed_gesture = g.gesture != next_gesture;
        *g = next;
        drop(g);
        if changed_tracker {
            self.tracker.update(next_tracker);
        }
        if changed_gesture {
            self.tracker.update_gesture(next_gesture);
        }
        if changed_watch {
            self.watch_ctrl.send(WatchCmd::SetWatchPrefs { flags: wflags, weather_city: wcity });
        }
        if changed_bridge {
            self.watch_ctrl.send(WatchCmd::SetBridgeTarget {
                enabled: next_bridge.0,
                host: next_bridge.1,
                port: next_bridge.2,
                pin: next_bridge.3,
            });
        }
    }

    fn on_wrist_gesture(&self, kind: crate::gesture::GestureKind, action: crate::gesture::GestureAction) {
        use crate::gesture::GestureAction as A;
        use crate::osc::OscVal;
        match action {
            A::None => return,
            A::MediaPlayPause | A::MediaNext => {
                crate::gesture::send_media_key(action);
            }
            A::RecalibrateTracker => {
                self.tracker.start_tpose();
            }
            A::VrchatMute => {
                if let Ok(mut q) = self.gesture_osc_queue.lock() {
                    q.push((
                        "/input/Voice".into(),
                        OscVal::Int(1),
                        OscVal::Int(0),
                        Duration::from_millis(120),
                    ));
                }
            }
            A::VrchatOscParam => {
                let addr = self
                    .settings
                    .read()
                    .ok()
                    .map(|s| s.gesture.osc_param.clone())
                    .unwrap_or_else(|| "/avatar/parameters/Nyades/GestureTwist".into());
                if let Ok(norm_addr) = crate::osc::custom_address(&addr, crate::config::OscParamType::Bool)
                    && let Ok(mut q) = self.gesture_osc_queue.lock()
                {
                    q.push((
                        norm_addr,
                        OscVal::Bool(true),
                        OscVal::Bool(false),
                        Duration::from_millis(450),
                    ));
                }
            }
        }
        let _ = self.on_watch_event(WatchEvent::Notice(format!(
            "Gesture: {} → {}",
            kind.label(),
            action.label()
        )));
    }

    pub fn zero_tracker_watch(&self) {
        self.tracker.zero_watch();
    }

    pub fn start_tracker_tpose(&self) {
        self.tracker.start_tpose();
    }

    pub fn install_vr_driver(&self) -> Result<String, String> {
        let res = crate::vr_tracker::install_driver();
        if res.is_ok() {
            self.tracker.refresh_driver_installed();
        }
        res
    }

    pub fn try_layout(&self, req:crate::studio::layout_auto::AutoRequest)->bool {
        let queued = self.watch_ctrl.try_layout(req);
        if !queued {
            diagnose(Subsystem::Studio, Operation::AutoLayout, Outcome::Rejected);
        }
        queued
    }

    /// Deliberate user action only. This feature has no startup, timer,
    /// preferences or network subscriber. Dropping the reader requests Stop.
    #[cfg(all(feature="arm-source",not(feature="study")))]
    pub(crate) fn start_arm(&self,session:u64)->Result<crate::watch::arm_api::ArmRequest,&'static str>{
        if self.stopping.load(Ordering::Acquire) {return Err("Pulse is closing.");}
        {
            let g=self.watch_snap.lock().map_err(|_|"Watch state is unavailable.")?;
            g.0.link.check_contact_session(session)?;
            if !g.0.link.connected().is_some_and(|w|w.motion.can_start()) {
                return Err("The sensors are unavailable or busy.");
            }
        }
        self.watch_ctrl.start_arm(session)
    }

    fn on_ble_hr_sample(&self, sample: crate::ble_hr::BleHrSample) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        let Ok(cfg) = self.settings.read() else { return };
        if !cfg.watch.live_hr || cfg.watch.device_mode != crate::config::DeviceMode::BleHeartRate {
            return;
        }
        if sample.contact_supported && !sample.contact_detected {
            return;
        }
        if sample.bpm == 0 {
            return;
        }
        let ble_dev = crate::ble_hr::snapshot().device_id;
        let mut batch = crate::history::Batch::new(if ble_dev.is_empty() { "ble-hr-0x180d" } else { &ble_dev });
        batch.push(crate::history::Metric::Bpm, i64::from(sample.bpm), crate::history::Source::Direct);
        for &rr in &sample.rr_ms {
            batch.push(crate::history::Metric::Rr, i64::from(rr), crate::history::Source::Interval);
        }
        self.history.record(batch);
        if let Ok(mut h) = self.hr.lock() {
            if sample.rr_ms.is_empty() {
                h.ingest(sample.bpm, 0, cfg.osc.smooth_pct);
            } else {
                for rr in sample.rr_ms {
                    h.ingest(sample.bpm, rr, cfg.osc.smooth_pct);
                }
            }
        }
    }

    pub fn ble_cmd(&self, cmd: crate::ble_hr::BleCmd) {
        self.ble_hr.send(cmd);
    }

    pub fn watch_cmd(&self, cmd: WatchCmd) {
        match cmd {
            WatchCmd::StartPeriodic { session, interval_secs } => {
                if let Ok(cfg) = self.settings.read() && !cfg.watch.live_hr
                    && !self.stopping.load(Ordering::Acquire)
                    && let Ok(snapshot) = self.watch_snap.lock()
                    && let Ok(watch) = snapshot.0.link.contact_target()
                    && self.live_hr.request_periodic(watch, session, interval_secs) {
                    return;
                }
                self.on_watch_event(WatchEvent::Notice(
                    "Interval unavailable. Check the connection and turn off Live HR first.".into()
                ));
                return;
            }
            WatchCmd::StopPeriodic { session } => {
                self.live_hr.stop_periodic(session);
                return;
            }
            WatchCmd::PairWatch | WatchCmd::RepairBluetooth | WatchCmd::Connect | WatchCmd::Disconnect | WatchCmd::ForgetSession => {
                self.live_hr.cancel_periodic();
            }
            _ => {}
        }
        self.watch_ctrl.send(cmd);
    }

    pub fn reset_stats(&self) {
        if let Ok(mut h) = self.hr.lock() {
            h.reset();
        }
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let mut snap=self.app_snap.lock().map(|g|g.clone()).unwrap_or_default();
        if let Ok(f)=self.feedback.lock(){snap.feedback=f.clone();}
        if let Ok(watch)=self.watch_snap.lock(){
            snap.watch=watch.0.clone();
            snap.notice_seq=watch.1;
            snap.notice.clone_from(&watch.2);
        }
        // A slow OSC discovery must not freeze the receipt age or keep a
        // stale BPM on screen. Read the PC input independently of that loop.
        let ble_connected = crate::ble_hr::snapshot().connected;
        let hr_allowed = ble_connected
            || (self.live_hr.ticket().is_some() && snap.watch.link.connected().is_some());
        if !hr_allowed {
            snap.hr = HrSnapshot::default();
        } else if let Ok(mut h) = self.hr.lock() {
            h.check_stale();
            snap.hr = h.snapshot(h.live && snap.hr.beat_pulse);
        }
        snap.tracker = self.tracker.snapshot();
        snap
    }

    // Manual alerts enter the very same gate as live touches. Hold the settings
    // and watch snapshots through admission so a link transition invalidates any
    // queued delivery before the worker gets a chance to write it.
    pub fn call_queued(&self)->bool { self.watch_ctrl.call_queued() }
    pub fn cancel_call(&self) { self.watch_ctrl.cancel_call(None); }
    pub fn start_call(&self,session:u64)->Result<(), &'static str> {
        if self.stopping.load(Ordering::Acquire) {return Err("Pulse is closing.");}
        let cfg=self.settings.read().map_err(|_|"Settings unavailable.")?;
        let watch=self.watch_snap.lock().map_err(|_|"Watch state unavailable.")?;
        watch.0.link.check_contact_session(session)?;
        let mut input=self.receiver.lock().map_err(|_|"Receiver unavailable.")?;
        // Reserve the shared single-flight permit; it is never sent as a touch.
        let permit=input.manual_test(&cfg.contact,0,Instant::now(),true)?;
        self.watch_ctrl.try_call(permit,session,cfg.call)
    }
    pub fn stop_call(&self,session:u64)->Result<(), &'static str> {
        if self.watch_ctrl.cancel_call(Some(session)) { return Ok(()); }
        let watch=self.watch_snap.lock().map_err(|_|"Watch state unavailable.")?;
        let Some(w)=watch.0.link.connected().filter(|w|session!=0&&w.layout_session==session)
            else {return Err("Watch connection changed. Stop not confirmed.")};
        if let Some(id)=w.call_id {
            self.watch_ctrl.retry_call_stop(crate::call::timer::CallKey{session,id})?;
        }
        Ok(())
    }
    pub fn test_touch(&self, zone:usize, session:u64)->Result<(), &'static str> {
        let admitted = (|| {
            if self.stopping.load(Ordering::Acquire) {return Err("Pulse is closing.");}
            let cfg=self.settings.read().map_err(|_|"Settings unavailable.")?;
            let watch=self.watch_snap.lock().map_err(|_|"Watch state unavailable.")?;
            watch.0.link.check_contact_session(session)?;
            let mut input=self.receiver.lock().map_err(|_|"Receiver unavailable.")?;
            let event=input.manual_test(&cfg.contact,zone,Instant::now(),true)?;
            self.watch_ctrl.try_touch(event,session)
        })();
        diagnose(Subsystem::Touch, Operation::Test,
            if admitted.is_ok() { Outcome::Pending } else { Outcome::Rejected });
        admitted
    }

    fn router_loop(&self) {
        while !self.stopping.load(Ordering::Acquire) {
            {
                let Ok(cfg)=self.settings.read() else { break };
                let Ok(watch)=self.watch_snap.lock() else { break };
                let Ok(mut input)=self.receiver.lock() else { break };
                if self.stopping.load(Ordering::Acquire){ break; }
                let now=Instant::now();
                let link=watch.0.link.connected();
                let ready=watch.0.link.contact_target().is_ok();
                let mut error=None;
                let status=input.route(&cfg,ready,now,|event|{
                    if let Some(current) = link {
                        let admitted = self.watch_ctrl.try_touch(event, current.layout_session);
                        diagnose(Subsystem::Touch, Operation::Send,
                            if admitted.is_ok() { Outcome::Pending } else { Outcome::Rejected });
                        error = admitted.err();
                    }
                });
                if let Ok(mut feedback)=self.feedback.lock() {
                    *feedback=Feedback {
                        status,
                        observed:input.observed,
                        cooldown_ms:input.cooldown_left(&cfg.contact,now),
                    };
                    if error.is_some() {feedback.status=ContactStatus::WatchOffline;}
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn shutdown(&self) {
        self.stopping.store(true, Ordering::Release);
        self.tracker.stop();
        // Wait for in-flight admissions to finish before invalidating their epoch.
        let _guard=self.settings.write().ok();
        self.contact_epoch.fetch_add(1, Ordering::AcqRel);
        self.live_hr.cancel_periodic();
        self.ble_hr.stop();
        self.watch_ctrl.stop();
        drop(_guard);
        let start=Instant::now();
        while (self.call_queued() && start.elapsed()<Duration::from_millis(2400))
            || (self.watch_ctrl.motion_pending() && start.elapsed()<Duration::from_secs(5)) {
            thread::sleep(Duration::from_millis(10));
        }
        self.history.shutdown();
        thread::sleep(Duration::from_millis(80));
    }

    fn osc_loop(&self, on_tip: &Arc<dyn Fn() + Send + Sync>) {
        let Ok(mut osc) = OscEngine::new() else { return };
        let mut disc = OscDiscovery::default();
        let mut beat_phase = 0.0f32;
        let mut beat_toggle = false;
        let mut last_tick = Instant::now();
        let mut last_tip = String::new();
        let mut applied=None;

        while !self.stopping.load(Ordering::Relaxed) {
            let now = Instant::now();
            let dt = (now - last_tick).as_secs_f32().clamp(0.001, 0.25);
            last_tick = now;

            let planned=self.settings().osc;
            // HTTP can block. Never hold the settings lock across discovery.
            disc.poll(planned.port,planned.flags.has(OscFlags::OSCQUERY));
            osc.prepare(&planned); // Any legacy hostname lookup stays outside the lock.
            let Ok(cfg)=self.settings.read() else {break};
            if self.stopping.load(Ordering::Acquire){break;}
            if cfg.osc!=planned {continue;}
            if applied.as_ref()!=Some(&cfg.osc){
                osc.reset_cache();
                applied=Some(cfg.osc.clone());
            }
            let (watch_snap, notice_seq, notice) = self
                .watch_snap
                .lock()
                .map(|g| (g.0.clone(), g.1, g.2.clone()))
                .unwrap_or_default();


            let hr_snap = if let Ok(mut h) = self.hr.lock() {
                h.check_stale();
                if h.live && h.bpm > 0 {
                    beat_phase += dt * (f32::from(h.bpm) / 60.0);
                    if beat_phase >= 1.0 {
                        beat_phase -= beat_phase.floor();
                        beat_toggle = !beat_toggle;
                    }
                } else {
                    beat_phase = 0.0;
                }
                h.snapshot(h.live && beat_phase < 0.22)
            } else {
                HrSnapshot::default()
            };

            let ble = crate::ble_hr::snapshot();
            let (bat, totals, off_wrist, spo2, now_playing) = watch_snap
                .link
                .connected()
                .map_or(
                    (
                        ble.battery,
                        crate::proto::FitnessTotals::default(),
                        ble.connected && ble.contact_lost,
                        None,
                        String::new(),
                    ),
                    |w| (w.battery, w.totals, w.off_wrist, w.spo2, w.now_playing.clone()),
                );

            if let Ok(mut q) = self.gesture_osc_queue.lock() {
                for (addr, on, off, hold) in q.drain(..) {
                    osc.queue_pulse(addr, on, off, hold);
                }
            }

            osc.tick_settings_with_extra(
                &cfg,
                &disc,
                Telemetry {
                    connected: hr_snap.live,
                    bpm: hr_snap.bpm,
                    smoothed_bpm: hr_snap.smoothed_bpm,
                    avg_bpm: hr_snap.avg_bpm,
                    baseline_bpm: hr_snap.baseline_bpm,
                    heart_spike: hr_snap.heart_spike,
                    heart_spike_active: hr_snap.heart_spike_active,
                    off_wrist,
                    spo2,
                    battery: bat,
                    hrv_ms: hr_snap.hrv_ms.filter(|_|hr_snap.live),
                    totals_valid: watch_snap.link.connected().is_some_and(|w| w.totals_valid),
                    steps: totals.steps,
                    calories: totals.calories,
                    beat_pulse: hr_snap.beat_pulse,
                    beat_toggle,
                },
                crate::osc::ChatboxExtra {
                    now_playing: &now_playing,
                },
            );

            let snap = AppSnapshot {
                hr: hr_snap,
                watch: watch_snap,
                tracker: self.tracker.snapshot(),
                vrchat_running: disc.vrchat_running,
                legacy_error:osc.output_error,
                feedback:Feedback::default(),
                pkt_per_sec: osc.pkt_per_sec,
                channels: osc.channels.clone(),
                chatbox_preview: osc.chatbox_preview.clone(),
                notice_seq,
                notice,
            };
            let tip = snap.tray_tooltip();
            if let Ok(mut g) = self.app_snap.lock() {
                *g = snap;
            }
            drop(cfg);
            if tip != last_tip {
                last_tip = tip;
                on_tip();
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn spawn_audio_restore(self: &Arc<Self>, mac: String, session: u64) {
        if self
            .settings
            .read()
            .ok()
            .is_some_and(|c| c.watch.device_mode != crate::config::DeviceMode::HuaweiWatch)
        {
            return;
        }
        let weak = Arc::downgrade(self);
        let start_gen = crate::audio::manual_toggle_gen();
        let _ = thread::Builder::new()
            .name("watch-audio-restore".into())
            .spawn(move || {
                for attempt in 0..6u8 {
                    if attempt > 0 {
                        for _ in 0..10 {
                            let Some(rt) = weak.upgrade() else { return };
                            if rt.stopping.load(Ordering::Acquire)
                                || crate::audio::manual_toggle_gen() != start_gen
                            {
                                return;
                            }
                            thread::sleep(Duration::from_millis(200));
                        }
                    }
                    let Some(rt) = weak.upgrade() else { return };
                    if rt.stopping.load(Ordering::Acquire)
                        || crate::audio::manual_toggle_gen() != start_gen
                    {
                        return;
                    }
                    let still_connected = rt.watch_snap.lock().is_ok_and(|g| {
                        g.0.link
                            .connected()
                            .is_some_and(|w| w.layout_session == session && w.mac_str == mac)
                    });
                    if !still_connected {
                        return;
                    }
                    let prefs = match rt.settings.read() {
                        Ok(cfg) => crate::audio::Prefs {
                            speaker: cfg.watch.audio_speaker,
                            mic: cfg.watch.audio_mic,
                        },
                        Err(_) => return,
                    };
                    if let Ok((routes, matched)) =
                        crate::audio::sync_for_connect(&mac, prefs, start_gen)
                    {
                        let adopted = crate::audio::adopt_disabled_prefs(&routes, prefs);
                        if adopted != prefs
                            && crate::audio::manual_toggle_gen() == start_gen
                            && let Ok(mut cfg) = rt.settings.write()
                        {
                            if cfg.watch.audio_speaker.is_none() {
                                cfg.watch.audio_speaker = adopted.speaker;
                            }
                            if cfg.watch.audio_mic.is_none() {
                                cfg.watch.audio_mic = adopted.mic;
                            }
                            let _ = crate::config::save_audio_prefs(
                                cfg.watch.audio_speaker,
                                cfg.watch.audio_mic,
                            );
                        }
                        let missing = matches!(
                            routes.get(crate::audio::Direction::Speaker),
                            crate::audio::Route::Missing
                        ) || matches!(
                            routes.get(crate::audio::Direction::Mic),
                            crate::audio::Route::Missing
                        );
                        if matched && !missing {
                            return;
                        }
                    }
                }
            });
    }
}

#[test]
fn live_hr_snapshot_distinguishes_waiting_recent_and_stale() {
    let mut h = HrTracker::default();
    assert_eq!(h.snapshot(false).age_seconds, None);
    h.ingest(74, 0, 15);
    let recent = h.snapshot(false);
    assert!(recent.live && recent.bpm == 74 && recent.age_seconds.is_some());
    h.last_beat = Instant::now().checked_sub(Duration::from_secs(41));
    h.check_stale();
    let stale = h.snapshot(false);
    assert_eq!(stale.age_seconds, Some(40));
    assert!(!stale.live && stale.bpm == 0 && stale.smoothed_bpm == 0.0);
    h.ingest(86, 0, 15);
    assert_eq!(h.snapshot(false).bpm, 86);
}
