//! Memory-only design study. No transport, account store, file or OS calls.
//! Construct snapshots explicitly so the sample never consults a real account.
use crate::{
    config::{OscFlags, Settings, WatchFlags, WeatherCond},
    contact::{BODY_ZONES, ContactStatus},
    osc::ChannelView,
    proto::{
        FitnessTotals, GalleryPhoto, GalleryVideo, InstalledFace, ProductInfo, WatchAlarm,
        WatchApp, WatchFaceLayout, WatchSong,
    },
    rules::Diagnostics,
    runtime::{AppSnapshot, Feedback, HrSnapshot},
    watch::{ConnectedWatch, LinkState, TransferState, WatchCmd, WatchSnapshot, WearState},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum Stage {
    Live,
    AwaitReading,
    Idle,
    Opening(Instant),
    Pairing(Instant),
    Waiting,
    Timeout,
    Unpaired,
}

enum Upload {
    Photo(WatchFaceLayout),
    Video(WatchFaceLayout),
    Face(bool),
    Music,
    App,
}

pub struct Study {
    cfg: Settings,
    device: ConnectedWatch,
    phase: Stage,
    linked: bool,
    hr: HrSnapshot,
    sample: u32,
    sampled: Instant,
    touch: Option<(usize, Instant)>,
    last_test: Option<Instant>,
    pending: Option<(Instant, Upload)>,
    serial: u16,
    notice: String,
    sequence: u64,
}

fn photo(index: u8, name: String, layout: &WatchFaceLayout) -> GalleryPhoto {
    GalleryPhoto {
        index,
        name,
        layout: layout.style,
        color: layout.color.clone(),
    }
}

fn video(index: u8, stem: &str, layout: &WatchFaceLayout) -> GalleryVideo {
    GalleryVideo {
        index,
        mp4: format!("{stem}.mp4"),
        kind: 2,
        png: format!("{stem}.png"),
        hidden: false,
        style: layout.style,
        pos: layout.pos,
        color: layout.color.clone(),
    }
}

fn face(title: &str, name: &str, face_type: u32) -> InstalledFace {
    InstalledFace {
        name: name.into(),
        version: "1.0".into(),
        face_type,
        expand_type: 0,
        title: title.into(),
    }
}

fn fixture(cfg: &Settings) -> ConnectedWatch {
    let layout = WatchFaceLayout::default();
    ConnectedWatch {
        name: "HUAWEI WATCH D3".into(),
        mac_str: "DEMO".into(),
        cipher: "Preview",
        info: ProductInfo {
            name: "HUAWEI WATCH D3".into(),
            model: "RIV-B10".into(),
            firmware: "7.0 · Demo".into(),
            serial: String::new(),
        },
        battery: Some(82),
        wear: WearState::OnWrist,
        bg_hr_active: cfg.watch.live_hr,
        live_hr_needs_reconnect: false,
        totals: FitnessTotals {
            steps: 7246,
            calories: 328,
            distance_m: 5120,
        },
        spo2: Some(98),
        rest_hr: Some(62),
        screen: (408, 480),
        app_os_info: "HarmonyOS · Demo".into(),
        music_free_mb: 1640,
        now_playing: "Midnight Line · Glasshouse".into(),
        last_win_notif: "Preview · Calendar".into(),
        last_weather: "Sample · 18 °C".into(),
        faces: vec![
            face("Afterglow", "demo-dial", 0),
            face("Gallery", "2183837673", 0x2A),
            face("Motion", "2183837713", 0x1B),
        ],
        gallery_max: 20,
        gallery_photos: vec![
            photo(0, "Dusk.png".into(), &layout),
            photo(1, "Coast.png".into(), &layout),
        ],
        video_max: 11,
        gallery_videos: vec![video(0, "Orbit", &layout), video(1, "Rain", &layout)],
        presets_visible: true,
        alarms: vec![
            WatchAlarm {
                index: 1,
                enabled: true,
                hour: 7,
                minute: 30,
                repeat: 31,
                name: "Morning".into(),
            },
            WatchAlarm {
                index: 2,
                enabled: false,
                hour: 18,
                minute: 15,
                repeat: 0,
                name: "Walk".into(),
            },
        ],
        songs: vec![
            WatchSong {
                id: 1,
                title: "Midnight Line".into(),
                artist: "Glasshouse".into(),
            },
            WatchSong {
                id: 2,
                title: "Light Leak".into(),
                artist: "Low Tide".into(),
            },
        ],
        apps: vec![
            WatchApp {
                package: "example.timer".into(),
                name: "Focus Timer".into(),
                version: "1.4".into(),
            },
            WatchApp {
                package: "example.weather".into(),
                name: "Sky".into(),
                version: "2.1".into(),
            },
        ],
        ..ConnectedWatch::default()
    }
}

fn shift<T>(items: &mut [T], up: bool, is_target: impl Fn(&T) -> bool) {
    if let Some(i) = items.iter().position(is_target) {
        let j = if up { i.saturating_sub(1) } else { i + 1 };
        if j < items.len() {
            items.swap(i, j);
        }
    }
}

impl Study {
    pub fn new(settings: Settings) -> Self {
        let now = Instant::now();
        let mut model = Self {
            device: fixture(&settings),
            cfg: settings,
            phase: Stage::Live,
            linked: true,
            hr: HrSnapshot::default(),
            sample: 0,
            sampled: now,
            touch: None,
            last_test: None,
            pending: None,
            serial: 10,
            notice: String::new(),
            sequence: 0,
        };
        for _ in 0..105 {
            model.measure();
        }
        model
    }

    pub fn settings(&self) -> Settings {
        self.cfg.clone()
    }

    pub fn update_settings(&mut self, settings: Settings) {
        if settings.watch.live_hr != self.cfg.watch.live_hr {
            self.hr = HrSnapshot::default();
            self.sampled = Instant::now();
        }
        self.device.bg_hr_active = settings.watch.live_hr;
        // A zone edit may clear this meter, but must never bypass the
        // cooldown shared by all zones and manual tests.
        if self.touch.is_some_and(|(zone, _)| {
            self.cfg.contact.port != settings.contact.port
                || self.cfg.contact.zones.get(zone) != settings.contact.zones.get(zone)
        }) {
            self.touch = None;
        }
        self.cfg = settings;
    }

    fn note(&mut self, text: &str) {
        self.sequence = self.sequence.wrapping_add(1);
        self.notice = format!("Preview · {text}");
    }

    fn set_phase(&mut self, stage: Stage, now: Instant) {
        self.phase = stage;
        self.sampled = now;
        self.touch = None;
        self.pending = None;
        self.device.transfer = TransferState::Idle;
        self.device.finding = false;
        self.device.call_id = None;
        self.notice.clear();
    }

    pub fn cycle(&mut self) {
        let stage = match self.phase {
            Stage::Live => Stage::Idle,
            Stage::Idle | Stage::Opening(_) | Stage::Unpaired => Stage::Waiting,
            Stage::Pairing(_) | Stage::Waiting => Stage::Timeout,
            Stage::Timeout => Stage::AwaitReading,
            Stage::AwaitReading => Stage::Live,
        };
        self.set_phase(stage, Instant::now());
    }

    pub fn reset_stats(&mut self) {
        self.hr.history.clear();
        self.hr.min_bpm = self.hr.bpm;
        self.hr.max_bpm = self.hr.bpm;
        self.hr.avg_bpm = self.hr.bpm;
        self.hr.hrv_ms = None;
        self.sampled = Instant::now();
    }

    // Stable irregular samples; no system clock, health data or generated heartbeats.
    fn measure(&mut self) {
        self.sample = self.sample.wrapping_add(1);
        let x = (self.sample % 2048) as f32;
        let noise = {
            let x = (self.sample ^ 77).wrapping_mul(1_668_091);
            let z = (x ^ (x >> 13)).wrapping_mul(2246822519);
            ((z >> 28) as f32 - 7.5) * 0.22
        };
        let bpm = (76.0 + 5.0 * (x * 0.17).sin() + 2.1 * (x * 0.48).cos() + noise).round() as u16;
        let hr = &mut self.hr;
        hr.live = true;
        hr.bpm = bpm;
        hr.smoothed_bpm = if hr.history.is_empty() {
            f32::from(bpm)
        } else {
            0.35 * hr.smoothed_bpm + 0.65 * f32::from(bpm)
        };
        hr.min_bpm = if hr.min_bpm == 0 {
            bpm
        } else {
            hr.min_bpm.min(bpm)
        };
        hr.max_bpm = hr.max_bpm.max(bpm);
        hr.hrv_ms = Some((48.0 + 5.0 * (x * 0.13).cos()).round());
        let points = hr.history.len().min(29);
        let sum = hr
            .history
            .iter()
            .rev()
            .take(points)
            .map(|p| p.0)
            .sum::<u16>()
            + bpm;
        hr.avg_bpm = sum / (points as u16 + 1);
        if hr.history.len() >= 120 {
            hr.history.remove(0);
        }
        hr.history.push((bpm, hr.avg_bpm));
    }

    fn tick(&mut self, now: Instant) {
        let ready = match self.phase {
            Stage::Opening(since) => now.saturating_duration_since(since) >= Duration::from_secs(1),
            Stage::Pairing(since) => now.saturating_duration_since(since) >= Duration::from_secs(6),
            _ => false,
        };
        if ready {
            self.set_phase(Stage::Live, now);
            self.note("Connected to the sample watch");
        }
        // A connected watch can finish transfers before its first heart sample.
        if self.cfg.watch.live_hr && matches!(self.phase, Stage::Live) {
            let n = now.saturating_duration_since(self.sampled).as_secs() / 4;
            for _ in 0..n.min(120) {
                self.measure();
            }
            self.sampled += Duration::from_secs(4 * n);
        }
        if let Some((since, _)) = &self.pending {
            let percent = (now.saturating_duration_since(*since).as_millis() / 40).min(100) as u8;
            if percent == 100 {
                if let Some((_, upload)) = self.pending.take() {
                    self.finish(upload);
                }
                self.device.transfer = TransferState::Idle;
            } else if let TransferState::Running { pct, .. } = &mut self.device.transfer {
                *pct = percent;
            }
        }
    }

    fn cooldown(&self, now: Instant) -> u16 {
        self.last_test.map_or(0, |last| {
            let elapsed = now.saturating_duration_since(last).as_millis().min(15_000) as u16;
            self.cfg
                .contact
                .cooldown_ms
                .clamp(1_000, 15_000)
                .saturating_sub(elapsed)
        })
    }

    pub fn test_touch(&mut self, zone: usize) -> Result<(), String> {
        let now = Instant::now();
        self.tick(now);
        let Some((label, _)) = BODY_ZONES.get(zone) else {
            return Err("Choose a touch zone first.".into());
        };
        if !matches!(self.phase, Stage::Live | Stage::AwaitReading) || self.pending.is_some() {
            return Err("Connect an idle preview watch first.".into());
        }
        if self.cooldown(now) > 0 {
            return Err("Wait for the watch cooldown, then try again.".into());
        }
        self.touch = Some((zone, now));
        self.last_test = Some(now);
        self.note(&format!("{label} touch · no vibration sent"));
        Ok(())
    }

    fn feedback(&self, now: Instant) -> Feedback {
        let c = &self.cfg.contact;
        let rules = &self.cfg.rules;
        let mut diagnostics = Diagnostics::default();
        let mut zone_input = false;
        if rules.invalid_file {
            diagnostics.problem = Some("Check the rule format.");
        } else if rules.live {
            for (i, r) in rules
                .rows
                .iter()
                .take(crate::rules::MAX_RULES)
                .enumerate()
                .filter(|(_, r)| r.enabled)
            {
                match r.check(&self.cfg, i, rules.port) {
                    Ok(()) => {
                        diagnostics.active += 1;
                        zone_input |= matches!(r.source, crate::rules::Source::Zone(_));
                    }
                    Err(e) => diagnostics.problem = Some(e),
                }
            }
        }
        let status = if !c.active && !zone_input {
            ContactStatus::Disabled
        } else if !c.zones.iter().any(|r| r.enabled) {
            ContactStatus::NoZones
        } else if c.port == 0 {
            ContactStatus::PortUnavailable
        } else if c.port == self.cfg.osc.port
            || c.zones
                .iter()
                .enumerate()
                .any(|(i, r)| r.enabled && c.ambiguous(i))
        {
            ContactStatus::Conflict
        } else if c.active
            && (!matches!(self.phase, Stage::Live | Stage::AwaitReading) || self.pending.is_some())
        {
            ContactStatus::WatchOffline
        } else {
            ContactStatus::Listening
        };
        Feedback {
            status,
            observed: self.touch.map(|(i, at)| (i, 1.0, at)),
            cooldown_ms: self.cooldown(now),
            diagnostics,
        }
    }

    fn channels(&self) -> Vec<ChannelView> {
        let cfg = &self.cfg.osc;
        let count = [
            (OscFlags::VRCOSC, 6),
            (OscFlags::NYADES, 1),
            (OscFlags::CLASSIC, 6),
            (OscFlags::DIGITS, 3),
        ]
        .into_iter()
        .filter(|(flag, _)| cfg.flags.has(*flag))
        .map(|(_, n)| n)
        .sum();
        let mut out = vec![ChannelView { active: true }; count];
        out.extend(
            cfg.custom_routes
                .iter()
                .filter(|r| !r.address.trim().is_empty())
                .map(|r| ChannelView { active: r.enabled }),
        );
        out
    }

    pub fn snapshot(&mut self) -> AppSnapshot {
        let now = Instant::now();
        self.tick(now);
        let link = match self.phase {
            Stage::Live | Stage::AwaitReading => {
                LinkState::Connected(Box::new(self.device.clone()))
            }
            Stage::Idle => LinkState::Disconnected("Preview paused".into()),
            Stage::Opening(_) => LinkState::Connecting("Opening preview…".into()),
            Stage::Pairing(t) if now.saturating_duration_since(t) < Duration::from_secs(2) => {
                LinkState::Pairing(crate::watch::AWAIT_WINDOWS.into())
            }
            Stage::Pairing(_) | Stage::Waiting => {
                LinkState::Pairing(crate::watch::AWAIT_WATCH.into())
            }
            Stage::Timeout => LinkState::Disconnected(crate::watch::WATCH_TIMEOUT.into()),
            Stage::Unpaired => LinkState::Disconnected(crate::watch::PAIR_REQUIRED.into()),
        };
        let live = self.cfg.watch.live_hr && matches!(self.phase, Stage::Live);
        let channels = self.channels();
        let mut hr = if live {
            self.hr.clone()
        } else {
            HrSnapshot::default()
        };
        hr.beat_pulse = live
            && self.sample > 105
            && now.saturating_duration_since(self.sampled) < Duration::from_millis(120);
        let watch = WatchSnapshot {
            link,
            account_linked: self.linked,
            account_hint: if self.linked {
                "Demo account".into()
            } else {
                String::new()
            },
        };
        AppSnapshot {
            hr,
            watch,
            vrchat_running: false,
            legacy_error: false,
            feedback: self.feedback(now),
            pkt_per_sec: 0.,
            channels,
            notice_seq: self.sequence,
            notice: self.notice.clone(),
        }
    }

    fn start(&mut self, upload: Upload, label: &str) {
        if self.pending.is_some() {
            self.note("A transfer is already in progress");
            return;
        }
        self.pending = Some((Instant::now(), upload));
        self.device.transfer = TransferState::Running {
            label: format!("Preview · {label}"),
            pct: 0,
        };
    }

    fn finish(&mut self, upload: Upload) {
        self.serial = self.serial.saturating_add(1);
        let id = self.serial;
        let w = &mut self.device;
        match upload {
            Upload::Photo(layout) => {
                if w.gallery_photos.len() >= usize::from(w.gallery_max) {
                    self.note("Gallery full");
                    return;
                }
                w.gallery_photos.push(photo(
                    w.gallery_photos.len() as u8,
                    format!("Study-{id}.png"),
                    &layout,
                ));
                w.gallery_layout = layout;
            }
            Upload::Video(layout) => {
                if w.gallery_videos.len() >= usize::from(w.video_max) {
                    self.note("Video gallery full");
                    return;
                }
                w.gallery_videos.push(video(
                    w.gallery_videos.len() as u8,
                    &format!("Study-{id}"),
                    &layout,
                ));
                w.video_layout = layout;
            }
            Upload::Face(replace) => {
                let mut replacing_active = false;
                if replace {
                    w.faces.retain(|f| {
                        let drop = f.name.starts_with("study-");
                        replacing_active |= drop && f.is_current();
                        !drop
                    });
                }
                w.faces.push(face(
                    &format!("Dial {id}"),
                    &format!("study-{id}"),
                    u32::from(replacing_active),
                ));
            }
            Upload::Music => {
                w.music_free_mb = w.music_free_mb.saturating_sub(5);
                w.songs.push(WatchSong {
                    id,
                    title: format!("Track {id}"),
                    artist: "Preview".into(),
                });
            }
            Upload::App => w.apps.push(WatchApp {
                package: format!("example.study{id}"),
                name: format!("App {id}"),
                version: "1.0".into(),
            }),
        }
        self.note("Transfer complete in memory");
    }

    pub fn watch_cmd(&mut self, cmd: WatchCmd) {
        use WatchCmd as C;
        let now = Instant::now();
        self.tick(now);
        // Never keep account IDs, paths, message payloads or source media.
        match cmd {
            C::Disconnect => self.set_phase(Stage::Idle, now),
            C::Connect => {
                if self.pending.is_some() {
                    self.note("Cancel the simulated transfer before reconnecting.");
                } else if !matches!(
                    self.phase,
                    Stage::Unpaired | Stage::Opening(_) | Stage::Pairing(_) | Stage::Waiting
                ) {
                    self.set_phase(Stage::Opening(now), now);
                }
            }
            C::PairWatch => self.set_phase(Stage::Pairing(now), now),
            C::ForgetSession => self.set_phase(Stage::Unpaired, now),
            C::SaveAccountId(id) => {
                self.linked = !id.trim().is_empty();
                self.note("Account status changed in memory");
            }
            C::ClearAccountId => {
                self.linked = false;
                self.note("Account cleared in memory");
            }
            C::CancelTransfer => {
                if self.pending.take().is_some() {
                    self.device.transfer = TransferState::Idle;
                    self.note("Transfer cancelled");
                }
            }
            C::SetWatchPrefs {
                flags,
                weather_city,
            } => {
                self.cfg.watch.flags = flags;
                self.cfg.watch.weather_city = weather_city;
                self.note("Preferences saved in memory");
            }
            _ if !matches!(self.phase, Stage::Live | Stage::AwaitReading) => {
                self.note("Connect the preview watch first")
            }
            C::RefreshAll
            | C::RefreshAlarms
            | C::RefreshFaces
            | C::RefreshMusic
            | C::RefreshApps => self.note("Sample data refreshed"),
            C::FindWatch(on) => {
                self.device.finding = on;
                self.note(if on {
                    "Find watch · simulated"
                } else {
                    "Find watch stopped"
                });
            }
            C::CallVibrate(on) => {
                self.device.call_id = on.then_some(1);
                self.note(if on {
                    "Call · simulated"
                } else {
                    "Call stopped"
                });
            }
            C::SyncTime => self.note("Clock sync simulated"),
            C::SetLanguage { locale, imperial } => {
                let w = &mut self.cfg.watch;
                w.locale = locale;
                if w.flags.has(WatchFlags::IMPERIAL) != imperial {
                    w.flags.toggle(WatchFlags::IMPERIAL);
                }
                self.note("Language saved in memory");
            }
            C::SendNotification { .. } => {
                self.device.last_win_notif = "Preview · Example alert".into();
                self.note("Sample alert · nothing sent");
            }
            C::VrchatTouch(event) => {
                if event.valid_at(now)
                    && let Some(i) = BODY_ZONES
                        .iter()
                        .position(|(label, _)| *label == event.label())
                    && let Err(reason) = self.test_touch(i)
                {
                    self.note(&reason);
                }
            }
            C::PushWeather { city, temp_c, icon } => {
                self.cfg.watch.weather_city = city;
                self.cfg.watch.weather_temp_c = temp_c;
                self.cfg.watch.weather_cond = WeatherCond::from_code(icon);
                self.device.last_weather = format!("Sample · {temp_c} °C");
                self.note("Weather updated locally");
            }
            C::FetchLiveWeather(_) => {
                self.device.last_weather = "Sample · 16 °C · Cloudy".into();
                self.note("Sample weather · no request sent");
            }
            C::SyncHealth => {
                let t = &mut self.device.totals;
                t.steps = t.steps.saturating_add(32);
                t.calories = t.calories.saturating_add(2);
                t.distance_m = t.distance_m.saturating_add(24);
                self.note("Sample activity refreshed");
            }
            C::ApplySensors {
                flags,
                high_hr,
                low_hr,
                step_goal,
            } => {
                let w = &mut self.cfg.watch;
                w.flags = flags;
                w.high_hr_bpm = high_hr;
                w.low_hr_bpm = low_hr;
                w.step_goal = step_goal;
                self.note("Sensor preferences saved in memory");
            }
            C::SaveAlarms(alarms) => {
                self.device.alarms = alarms;
                self.note("Alarms saved in memory");
            }
            C::ActivateFace { name, version } => {
                let faces = &mut self.device.faces;
                if let Some(i) = faces
                    .iter()
                    .position(|f| f.name == name && f.version == version)
                {
                    for (n, f) in faces.iter_mut().enumerate() {
                        f.face_type = (f.face_type & !1) | u32::from(n == i);
                    }
                    self.note("Watch face selected");
                }
            }
            C::DeleteFace { name, version } => {
                let faces = &mut self.device.faces;
                if let Some(i) = faces
                    .iter()
                    .position(|f| f.name == name && f.version == version)
                {
                    if faces[i].is_factory() || faces[i].is_current() {
                        self.note("The demo keeps built-in faces and the active face.");
                    } else {
                        faces.remove(i);
                        self.note("Removed from the demo watch");
                    }
                }
            }
            C::PushStudioPhoto(design) => self.start(Upload::Photo(design.layout), "Photo"),
            C::PushStudioVideo(design) => self.start(Upload::Video(design.layout), "Video"),
            C::ApplyStudioLayout { is_video, layout } => {
                if is_video {
                    self.device.video_layout = *layout;
                } else {
                    self.device.gallery_layout = *layout;
                }
                self.note("Layout saved in memory");
            }
            C::DeleteGalleryPhoto(name) => self.device.gallery_photos.retain(|p| p.name != name),
            C::ReorderGalleryPhoto { name, up } => {
                shift(&mut self.device.gallery_photos, up, |p| p.name == name)
            }
            C::DeleteGalleryVideo(name) => self
                .device
                .gallery_videos
                .retain(|v| v.mp4 != name || v.kind == 1),
            C::ReorderGalleryVideo { mp4, up } => {
                shift(&mut self.device.gallery_videos, up, |v| v.mp4 == mp4)
            }
            C::TogglePresetVideos(show) => {
                self.device.presets_visible = show;
                for v in &mut self.device.gallery_videos {
                    if v.kind == 1 {
                        v.hidden = !show;
                    }
                }
            }
            C::InstallHwt { replace, .. } => self.start(Upload::Face(replace), "Face"),
            C::UploadMusic(_) => self.start(Upload::Music, "Music"),
            C::DeleteMusic(id) => {
                let w = &mut self.device;
                let before = w.songs.len();
                w.songs.retain(|s| s.id != id);
                if w.songs.len() < before {
                    w.music_free_mb = w.music_free_mb.saturating_add(5);
                }
            }
            C::InstallApp(_) => self.start(Upload::App, "App"),
            C::DeleteApp(package) => self.device.apps.retain(|a| a.package != package),
        }
        for (i, p) in self.device.gallery_photos.iter_mut().enumerate() {
            p.index = i as u8;
        }
        for (i, v) in self.device.gallery_videos.iter_mut().enumerate() {
            v.index = i as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::WatchPrompt;

    #[test]
    fn selecting_face_preserves_order_types_and_identity() {
        let mut d = Study::new(Settings::default());
        let target = d.device.faces[1].clone();
        assert_eq!(target.title, "Gallery");
        assert!(target.is_photo() && !target.is_video());
        assert!(d.device.faces[2].is_video());
        let origin = d
            .device
            .faces
            .iter()
            .map(|f| f.name.clone())
            .collect::<Vec<_>>();
        for i in [1, 0, 2, 2] {
            let face = d.device.faces[i].clone();
            d.watch_cmd(WatchCmd::ActivateFace {
                name: face.name.clone(),
                version: face.version.clone(),
            });
            assert!(d.device.faces[i].is_current());
            assert_eq!(d.device.faces.iter().filter(|f| f.is_current()).count(), 1);
            assert_eq!(
                d.device
                    .faces
                    .iter()
                    .map(|f| f.name.clone())
                    .collect::<Vec<_>>(),
                origin
            );
        }
    }
    #[test]
    fn connected_without_a_reading_is_a_separate_demo_state() {
        let mut d = Study::new(Settings::default());
        let mut found = false;
        for _ in 0..6 {
            d.cycle();
            let snap = d.snapshot();
            if snap.watch.link.connected().is_some() && !snap.hr.live {
                assert!(snap.hr.history.is_empty());
                assert_eq!(snap.hr.bpm, 0);
                found = true;
            }
        }
        assert!(found);
    }
    #[test]
    fn live_reconnect_shows_progress_without_pairing_or_a_new_identity() {
        let mut demo = Study::new(Settings::default());
        let initial = demo.snapshot();
        demo.watch_cmd(WatchCmd::Connect);
        let opening = demo.snapshot();
        assert!(matches!(opening.watch.link, LinkState::Connecting(_)));
        assert!(opening.watch.link.prompt().is_none());
        assert_eq!(opening.watch.account_linked, initial.watch.account_linked);
        demo.tick(Instant::now() + Duration::from_secs(2));
        let next = demo.snapshot();
        assert_eq!(
            next.watch.link.connected().map(|w| &w.mac_str),
            initial.watch.link.connected().map(|w| &w.mac_str)
        );
        demo.watch_cmd(WatchCmd::Connect);
        demo.watch_cmd(WatchCmd::Disconnect);
        demo.tick(Instant::now() + Duration::from_secs(2));
        assert!(matches!(
            demo.snapshot().watch.link,
            LinkState::Disconnected(_)
        ));
    }
    #[test]
    fn sample_history_and_discrete_steps_are_reproducible() {
        let mut demo = Study::new(Settings::default());
        let initial = demo.snapshot();
        assert!(initial.hr.live && initial.hr.history.len() >= 90);
        assert!(initial.hr.min_bpm < initial.hr.avg_bpm && initial.hr.avg_bpm < initial.hr.max_bpm);
        assert_eq!(
            initial.hr.history.last().copied(),
            Some((initial.hr.bpm, initial.hr.avg_bpm))
        );
        assert!(initial.channels.iter().any(|c| c.active));
        assert!(
            initial
                .watch
                .link
                .connected()
                .is_some_and(|w| !w.faces.is_empty() && !w.apps.is_empty())
        );
        demo.reset_stats();
        assert!(demo.snapshot().hr.history.is_empty());
        demo.tick(Instant::now() + Duration::from_secs(8));
        assert_eq!(demo.hr.history.len(), 2);
    }

    #[test]
    fn preview_cannot_claim_a_real_udp_rate_or_vrchat_connection() {
        let s = Study::new(Settings::default()).snapshot();
        assert_eq!(s.pkt_per_sec, 0.);
        assert!(!s.vrchat_running);
    }

    #[test]
    fn preview_link_and_pairing_are_cancellable_and_do_not_reveal_ids() {
        let mut demo = Study::new(Settings::default());
        demo.cycle();
        assert!(!demo.snapshot().hr.live);
        demo.cycle();
        assert_eq!(
            demo.snapshot().watch.link.prompt(),
            Some(WatchPrompt::AwaitConfirmation)
        );
        demo.cycle();
        assert_eq!(
            demo.snapshot().watch.link.prompt(),
            Some(WatchPrompt::ConfirmationTimeout)
        );
        demo.cycle();
        let waiting = demo.snapshot();
        assert!(waiting.watch.link.connected().is_some() && !waiting.hr.live);
        demo.cycle();
        assert!(demo.snapshot().hr.live);
        demo.watch_cmd(WatchCmd::PairWatch);
        assert_eq!(
            demo.snapshot().watch.link.prompt(),
            Some(WatchPrompt::AwaitWindowsPair)
        );
        demo.watch_cmd(WatchCmd::Disconnect);
        demo.tick(Instant::now() + Duration::from_secs(15));
        assert!(!demo.snapshot().hr.live && demo.test_touch(2).is_err());
        demo.watch_cmd(WatchCmd::SaveAccountId("not-a-real-account".into()));
        let snapshot = demo.snapshot();
        assert!(
            snapshot.watch.account_linked
                && !format!("{snapshot:?}").contains("not-a-real-account")
        );
        demo.watch_cmd(WatchCmd::ClearAccountId);
        assert!(!demo.snapshot().watch.account_linked);
    }

    #[test]
    fn synthetic_touch_obeys_busy_offline_bounds_and_cooldown() {
        let mut demo = Study::new(Settings::default());
        assert!(demo.test_touch(BODY_ZONES.len()).is_err());
        assert!(demo.test_touch(1).is_ok());
        assert!(demo.test_touch(2).is_err());
        let snapshot = demo.snapshot();
        assert!(snapshot.feedback.cooldown_ms > 0);
        assert_eq!(snapshot.feedback.observed.map(|v| v.0), Some(1));
        demo.watch_cmd(WatchCmd::UploadMusic("not-a-file".into()));
        assert!(demo.test_touch(0).is_err());
    }

    #[test]
    fn media_is_applied_only_on_completion_and_cancellation_rolls_it_back() {
        let mut demo = Study::new(Settings::default());
        let count = demo.device.songs.len();
        demo.watch_cmd(WatchCmd::UploadMusic("fictional-input".into()));
        let later = Instant::now() + Duration::from_secs(1);
        demo.tick(later);
        assert!(matches!(
            demo.device.transfer,
            TransferState::Running { pct: 1..=99, .. }
        ));
        demo.watch_cmd(WatchCmd::CancelTransfer);
        demo.tick(later + Duration::from_secs(20));
        assert_eq!(demo.device.songs.len(), count);
        assert_eq!(demo.device.transfer, TransferState::Idle);
        demo.watch_cmd(WatchCmd::UploadMusic("not-a-read".into()));
        demo.tick(later + Duration::from_secs(25));
        assert_eq!(demo.device.songs.len(), count + 1);
        assert!(!format!("{:?}", demo.device.songs).contains("not-a-read"));
        demo.watch_cmd(WatchCmd::SaveAlarms(Vec::new()));
        demo.watch_cmd(WatchCmd::Disconnect);
        demo.watch_cmd(WatchCmd::Connect);
        demo.tick(Instant::now() + Duration::from_secs(8));
        assert!(
            demo.snapshot()
                .watch
                .link
                .connected()
                .is_some_and(|w| w.alarms.is_empty())
        );
    }

    #[test]
    fn transport_is_not_blocked_by_an_absent_sample() {
        let mut d = Study::new(Settings::default());
        for _ in 0..4 {
            d.cycle();
        }
        assert!(!d.snapshot().hr.live);
        let count = d.device.songs.len();
        d.watch_cmd(WatchCmd::UploadMusic("not-a-read".into()));
        d.tick(Instant::now() + Duration::from_secs(5));
        assert_eq!(d.device.transfer, TransferState::Idle);
        assert_eq!(d.device.songs.len(), count + 1);
        assert!(!d.snapshot().hr.live);
    }
    #[test]
    fn touch_rule_listens_in_the_model_without_requiring_alerts_or_watch() {
        let mut cfg = Settings::default();
        cfg.contact.active = false;
        cfg.contact.zones[0].enabled = true;
        cfg.rules.live = true;
        let mut r = crate::rules::Rule::example(0);
        r.enabled = true;
        cfg.rules.rows.push(r);
        let mut demo = Study::new(cfg.clone());
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::Listening);
        demo.cycle();
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::Listening);
        cfg.rules.rows[0].source = crate::rules::Source::Bpm;
        demo.update_settings(cfg);
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::Disabled);
    }

    #[test]
    fn pending_cooldown_survives_zone_changes_but_stale_meter_clears() {
        let mut demo = Study::new(Settings::default());
        assert!(demo.test_touch(0).is_ok());
        let mut cfg = demo.settings();
        cfg.contact.zones[1].enabled = !cfg.contact.zones[1].enabled;
        demo.update_settings(cfg.clone());
        assert!(demo.test_touch(1).is_err());
        assert!(demo.snapshot().feedback.observed.is_some());
        cfg.contact.zones[0].address = "/avatar/parameters/TestOther".into();
        demo.update_settings(cfg);
        assert!(demo.snapshot().feedback.observed.is_none());
        assert!(demo.test_touch(0).is_err());
    }

    #[test]
    fn face_slot_replacement_preserves_active_identity() {
        let mut d = Study::new(Settings::default());
        d.finish(Upload::Face(false));
        let current = d.device.faces.last().unwrap().clone();
        d.watch_cmd(WatchCmd::ActivateFace {
            name: current.name,
            version: current.version,
        });
        d.finish(Upload::Face(true));
        assert_eq!(d.device.faces.iter().filter(|f| f.is_current()).count(), 1);
        assert!(d.device.faces.last().unwrap().is_current());
        let other = d.device.faces[1].clone();
        d.watch_cmd(WatchCmd::ActivateFace {
            name: other.name,
            version: other.version,
        });
        d.finish(Upload::Face(true));
        assert!(d.device.faces[1].is_current());
        assert!(!d.device.faces.last().unwrap().is_current());
    }
    #[test]
    fn settings_are_in_memory_and_legacy_routes_follow_flags() {
        let mut demo = Study::new(Settings::default());
        let mut settings = demo.settings();
        settings.osc.flags = OscFlags(0);
        settings.contact.active = true;
        demo.update_settings(settings.clone());
        assert_eq!(demo.settings(), settings);
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::NoZones);
        assert!(demo.snapshot().channels.is_empty());
        if let Some(route) = settings.contact.zones.first_mut() {
            route.enabled = true;
        }
        demo.update_settings(settings);
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::Listening);
        demo.cycle();
        assert_eq!(demo.snapshot().feedback.status, ContactStatus::WatchOffline);
    }
}
