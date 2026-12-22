//! Home is for checking your watch. Configuration and diagnostics belong
//! behind named destinations, not between an offline user and Connect.
use super::*;

pub(super) fn navigation(w: f32) -> Rect {
    Rect::new((w - 456.) / 2., 16., 456., 48.)
}
fn center(cv: &mut Canvas, font: Font, size: f32, y: f32, color: u32, s: &str) {
    let x = (cv.logical_size().0 - cv.measure(font, size, s)) * 0.5;
    cv.text(font, size, x.round(), y, color, s);
}
fn text_action(cv: &mut Canvas, p: Paint, r: Rect, label: &str, inp: InputState) -> bool {
    let over = r.contains(inp.mx, inp.my);
    cv.register(r);
    if over {
        cv.rounded(r, r.h * 0.5, p.fg, if inp.down { 36 } else { 19 });
    }
    let ink = if theme::is_dark(p.bg) {
        0xf7f7fa
    } else {
        0x18181b
    };
    cv.text_clip(Font::Semibold, 14., r, ink, label, true);
    over && inp.clicked
}
fn is_watch_status(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "no paired huawei",
        "watch idle",
        "pair failed",
        "windows pairing",
        "bt auth",
        "rfcomm",
        "wsa ",
        "connecting to",
        "watch d3 did not",
        "pair watch to",
        "waiting for paired",
        "windows connected.",
        "bluetooth:",
    ]
    .iter()
    .any(|term| lower.contains(term))
}

// A compact illustration made of the actual watch's recognisable elements:
// tall rounded case, band, side crown and one signal. No invented measurements.
fn watch_mark(cv: &mut Canvas, p: Paint, x: f32, y: f32) {
    let metal = theme::blend(p.panel, p.fg, 0.42);
    let band = theme::blend(p.panel, p.accent, 0.23);
    let shell = Rect::new(x - 43., y - 52., 86., 104.);
    cv.rounded(Rect::new(x - 29., y - 75., 58., 150.), 16., band, 255);
    cv.ring(
        Rect::new(x - 29., y - 75., 58., 150.),
        16.,
        1.,
        theme::blend(band, p.fg, 0.12),
    );
    for n in [-1., 1.] {
        let cy = y + n * 53.;
        cv.rounded(Rect::new(x - 29., cy - 3., 58., 6.), 2., 0, 62);
    }
    cv.rounded(Rect::new(x + 40., y - 27., 8., 19.), 3.8, metal, 255);
    cv.rounded(Rect::new(x + 41., y + 11., 5., 21.), 2.5, metal, 255);
    cv.rounded(shell, 25., metal, 255);
    cv.ring(shell, 25., 1.1, theme::blend(metal, 0xffffff, 0.38));
    cv.rounded(shell.inflate(-3.), 22., 0x09090b, 255);
    cv.ring(shell.inflate(-4.), 21., 1., 0x242428);
    let accent = theme::legible(p.accent, &[0x09090b]);
    cv.polyline(
        &[
            (x - 28., y + 1.),
            (x - 18., y + 1.),
            (x - 13., y - 8.),
            (x - 6., y + 16.),
            (x + 2., y - 20.),
            (x + 9., y + 8.),
            (x + 14., y + 1.),
            (x + 25., y + 1.),
        ],
        3.1,
        accent,
        false,
    );
    cv.dot(x + 25., y + 1., 2.8, accent);
}

impl UiState {
    pub(super) fn go(&mut self, page: Page) {
        if self.page==Page::History && page!=Page::History {self.history.leave();}
        if self.page==Page::Pulse && page!=Page::Pulse {self.timeline.leave();self.interval.leave();}
        self.page = page;
        self.custom_picker = None;
        self.rail_folded=shell::expand(page,self.rail_folded);
        self.overlay = Overlay::None;
        self.confirm = None;
        self.test_capture = None;
        self.pin_index = None;
        self.read_index = None;
        self.notice = Notice::Idle;
        self.focus.cancel();
    }
    pub(super) fn message<'a>(&'a self, p: Paint, snap: &AppSnapshot) -> Option<(&'a str, u32)> {
        let (msg, color) = match &self.notice {
            Notice::Idle => return None,
            Notice::Info(x) => (x, p.fg),
            Notice::Err(x) => (x, p.err),
            Notice::Ok(x) => (x, p.ok),
        };
        // Transport error strings belong in Watch connection. Don't hide
        // live feedback on other pages or messages the user explicitly triggered.
        if self.page == Page::Pulse
            && snap.watch.link.connected().is_none()
            && (is_watch_status(msg) || msg == snap.watch.link.status_text())
        {
            return None;
        }
        Some((msg.as_str(), color))
    }
    pub(super) fn promote_actions(&self, cv: &mut Canvas) {
        // Keep navigation first. Shorten keyboard journeys to the simulation
        // and real test without changing pointer eligibility or hit areas.
        if cv.controls.len() <= 4 {
            return;
        }
        if self.page == Page::Contacts {
            cv.controls[4..].sort_by_key(|r| *r != touch::SIM && *r != touch::TEST);
        }
    }

    pub(super) fn draw_header(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: f32,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> (UiAction, Rect) {
        let dark = theme::is_dark(p.bg);
        let ink = if dark { 0xf6f6f9 } else { 0x18181b };
        let nav = navigation(w);
        cv.polyline(
            &[
                (26., 41.),
                (31., 41.),
                (35., 34.),
                (39., 47.),
                (44., 30.),
                (48., 41.),
                (54., 41.),
            ],
            2.2,
            p.accent,
            false,
        );
        cv.text(Font::Semibold, 17., 65., 31., ink, "Nyades Pulse");
        let theme_r = Rect::new(w - 232., 22., 122., 36.);
        let connected = snap.watch.link.connected().is_some();
        let speaker_r = Rect::new(w - 322., 22., 40., 36.);
        let mic_r = Rect::new(w - 281., 22., 40., 36.);
        cv.rounded(Rect::new(w - 323., 21., 83., 38.), 19., p.panel, 255);
        cv.fill(Rect::new(w - 282., 30., 1., 20.), ink, 39);
        self.draw_header_audio(cv, p, ink, speaker_r, mic_r, connected, inp);
        let appearance = text_action(cv, p, theme_r, "Appearance", inp);
        let close = Rect::new(w - 53., 22., 36., 36.);
        let min = Rect::new(w - 94., 22., 36., 36.);
        for r in [min, close] {
            cv.register(r);
            let hover = r.contains(inp.mx, inp.my);
            let x = r.x + 18.;
            let on_close = r == close;
            if hover {
                cv.rounded(
                    r,
                    18.,
                    if on_close { p.err } else { ink },
                    if on_close { 230 } else { 28 },
                );
            }
            if on_close {
                let col = if hover { theme::ink(p.err) } else { ink };
                cv.line(x - 5., 35., x + 5., 45., 1.5, col);
                cv.line(x + 5., 35., x - 5., 45., 1.5, col);
            } else {
                cv.line(x - 5., 40., x + 5., 40., 1.5, ink);
            }
        }
        let act = if inp.clicked && close.contains(inp.mx, inp.my) {
            UiAction::Hide
        } else if inp.clicked && min.contains(inp.mx, inp.my) {
            UiAction::Minimize
        } else if appearance {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::ThemeMenu;
            }
            UiAction::None
        } else if inp.pressed
            && inp.my >= 0.
            && inp.my < 76.
            && ![nav, speaker_r, mic_r, theme_r, close, min]
                .iter()
                .any(|r| r.contains(inp.mx, inp.my))
        {
            UiAction::DragWindow
        } else {
            UiAction::None
        };
        (act, theme_r)
    }
    pub(super) fn page_context(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        inp: InputState,
        snap: &AppSnapshot,
    ) {
        let lang = self.settings.language;
        let (label, next) = match self.page {
            Page::Output => ("OSC output", None),
            Page::History => ("History", None),
            Page::Motion => ("Elbow tracker", None),
            Page::Device => ("Watch connection", None),
            Page::Alerts => ("Alerts & notifications", None),
            Page::Health => ("Health & alarms", None),
            Page::Studio => ("Screen Studio", None),
            Page::Faces => ("Watch faces", None),
            Page::Media => ("Audio & apps", None),
            Page::Pulse => return,
            Page::Contacts => ("Watch connection", Some(Page::Device)),
        };
        let label = crate::i18n::tr(lang, label);
        let ink = if theme::is_dark(p.bg) {
            0xf5f5f7
        } else {
            0x171719
        };
        if let Some(page) = next {
            if !self.expanded && self.page==Page::Contacts{
                let link=if self.page==Page::Contacts{Rect::new(649.,77.,171.,32.)}else{Rect::new(529.,77.,227.,32.)};
                if text_action(cv,p,link,label,inp){
                    self.commit_edit();
                    if self.active_edit.is_none(){self.go(page);}
                }
                return;
            }
            if text_action(cv, p, Rect::new(724., 77., 226., 32.), label, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    self.go(page);
                }
            }
            cv.polyline(&[(932., 89.), (936., 93.), (932., 97.)], 1.6, ink, false);
            if self.page == Page::Contacts {
                let online = snap.watch.link.connected().is_some();
                cv.dot(38., 93., 3.5, if online { p.ok } else { ink });
                cv.text(
                    Font::Regular,
                    14.,
                    50.,
                    85.,
                    ink,
                    if online {
                        if cfg!(feature = "study") {
                            "Demo D3 connected"
                        } else {
                            "D3 connected"
                        }
                    } else {
                        "D3 offline"
                    },
                );
            }
        } else {
            cv.text(Font::Semibold, 18., 31., 81., ink, label);
        }
    }

    pub(super) fn page_pulse(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let mid = w.x + w.w / 2.;
        // The switch belongs to the PC subscription. It must also be reachable
        // before the first connection and before the first reading.
        let control = if self.expanded {
            Rect::new(704., 78., 224., 38.)
        } else {
            Rect::new(472., 124., 224., 38.)
        };
        let enabled = self.settings.watch.live_hr;
        if self.expanded {
            if let Some(action)=self.interval_toolbar(cv,p,snap,inp,control){return action;}
        } else if self.live_switch(cv,p,snap,inp,control) {
            self.settings.watch.live_hr = !enabled;
            self.pin_index = None;
            self.read_index = None;
            self.inspected.clear();
            return UiAction::None;
        }
        if self.archive_plot(snap) {return self.history_plot(cv,p,snap,inp);}
        let wrist_pause = enabled && snap.watch.link.connected().is_some_and(|w| w.live_wrist_paused);
        let ble_live = self.settings.watch.device_mode == crate::config::DeviceMode::BleHeartRate
            && crate::ble_hr::snapshot().connected;
        let live = enabled && !wrist_pause && snap.hr.live && snap.hr.bpm > 0;
        if self.expanded && live && (snap.watch.link.connected().is_some() || ble_live)
        {
            return self.overview(cv, p, snap, inp);
        }
        if !p.solid && !self.expanded {
            if live && snap.watch.link.connected().is_some() {
                cv.protect(Rect::new(57., 124., 853., 472.));
            } else {
                let half = if self.connection.phase.busy()
                    || self.connection.phase != connection::Phase::Idle
                {
                    320.
                } else {
                    184.
                };
                cv.protect(Rect::new(
                    mid - half,
                    350.,
                    half * 2.,
                    if self.connection.help {
                        228.
                    } else if self.connection.phase != connection::Phase::Idle {
                        187.
                    } else {
                        124.
                    },
                ));
            }
        }
        let dark = theme::is_dark(p.bg);
        let title = if dark { 0xffffff } else { 0x161618 };
        let detail = if dark { 0xe0e0e5 } else { 0x303036 };
        if snap.watch.link.connected().is_none() {
            let lang = self.settings.language;
            let phase = self.connection.phase;
            watch_mark(cv, p, mid, 264.);
            if self.connection.cancelling {
                center(cv, Font::Semibold, 32., 357., title, crate::i18n::tr(lang, "Cancelling…"));
                center(
                    cv,
                    Font::Regular,
                    16.,
                    406.,
                    detail,
                    "Pulse is stopping this attempt. Your saved pairing won’t be removed.",
                );
                return UiAction::None;
            }
            center(cv, Font::Semibold, 32., 357., title, crate::i18n::tr(lang, phase.screen_title()));
            center(cv, Font::Regular, 16., 406., detail, crate::i18n::tr(lang, phase.screen_tip()));
            if draw_btn(
                cv,
                p,
                Rect::new(mid - 100., 446., 200., 46.),
                crate::i18n::tr(lang, phase.primary()),
                !phase.busy(),
                false,
                inp,
            ) {
                return self.connection_primary();
            }
            if phase.busy() {
                let label = if self.connection.help {
                    "Hide help"
                } else {
                    if cfg!(feature = "study") {
                        "How does this demo work?"
                    } else {
                        crate::i18n::tr(lang, "No prompt on your watch?")
                    }
                };
                if text_action(cv, p, Rect::new(mid - 126., 499., 252., 37.), label, inp) {
                    self.connection.help = !self.connection.help;
                }
                if self.connection.help {
                    center(cv, Font::Regular, 15., 551., detail, phase.screen_help());
                }
            } else if phase == connection::Phase::Missing {
                if text_action(
                    cv,
                    p,
                    Rect::new(mid - 111., 499., 222., 37.),
                    crate::i18n::tr(lang, "I added my watch"),
                    inp,
                ) {
                    return UiAction::Watch(WatchCmd::Connect);
                }
            } else if phase == connection::Phase::RadioError && !cfg!(feature = "study") {
                if text_action(
                    cv,
                    p,
                    Rect::new(mid - 190., 499., 180., 37.),
                    crate::i18n::tr(lang, "Repair Bluetooth"),
                    inp,
                ) {
                    return UiAction::Watch(WatchCmd::RepairBluetooth);
                }
                if text_action(
                    cv,
                    p,
                    Rect::new(mid + 10., 499., 180., 37.),
                    crate::i18n::tr(lang, "Connection details"),
                    inp,
                ) {
                    self.go(Page::Device);
                }
            } else if phase != connection::Phase::Idle
                && text_action(
                    cv,
                    p,
                    Rect::new(mid - 114., 499., 228., 37.),
                    crate::i18n::tr(lang, "Connection details"),
                    inp,
                )
            {
                self.go(Page::Device);
            }
            return UiAction::None;
        }
        let Some(cw) = snap.watch.link.connected() else {
            return UiAction::None;
        };
        if wrist_pause {
            let (headline, body) = super::pulse_intervals::pause_copy(cw);
            watch_mark(cv, p, mid, 264.);
            center(cv, Font::Semibold, 31., 357., title, headline);
            center(cv, Font::Regular, 16., 406., detail, body);
            let area = Rect::new(mid - 135., 446., 270., 44.);
            if cw.live_hr_needs_reconnect && matches!(cw.transfer, TransferState::Idle) {
                if draw_btn(cv, p, area, "Reconnect", true, false, inp) {
                    return UiAction::Watch(WatchCmd::Connect);
                }
                return UiAction::None;
            }
            return self.resume_button(cv,p,snap,inp,area);
        }
        if !enabled {
            watch_mark(cv, p, mid, 264.);
            use crate::watch::LiveHrRelease;
            let busy = !matches!(cw.transfer, TransferState::Idle);
            let reconnect = match cw.live_hr_release {
                LiveHrRelease::Stopping | LiveHrRelease::Acknowledged => false,
                LiveHrRelease::Unverified => true,
                LiveHrRelease::Idle => cw.live_hr_needs_reconnect,
            };
            let detail_text = match cw.live_hr_release {
                LiveHrRelease::Stopping => "Asking the watch to end Pulse's live stream.",
                LiveHrRelease::Acknowledged => "The watch acknowledged the stop request. Other features can still use the sensor.",
                _ if reconnect && busy => "Stream status unknown. You can reconnect after the transfer.",
                _ if reconnect => "Stream status unknown. You can reconnect without requesting live HR.",
                _ if cw.bg_hr_active => "Waiting to end Pulse's live stream.",
                _ => "Pulse won't request live readings. Other watch features can still use the sensor.",
            };
            center(cv, Font::Semibold, 31., 357., title, "Live HR is off on this PC");
            center(cv, Font::Regular, 16., 406., detail, detail_text);
            if reconnect && !busy {
                if draw_btn(cv, p, Rect::new(mid - 135., 446., 270., 44.),
                            "Reconnect without live HR", true, false, inp) {
                    return UiAction::Watch(WatchCmd::Connect);
                }
            } else if text_action(cv, p, Rect::new(mid - 104., 446., 208., 43.),
                                  "View watch details", inp) {
                self.go(Page::Device);
            }
            return UiAction::None;
        }
        if !live {
            watch_mark(cv, p, mid, 264.);
            center(
                cv,
                Font::Semibold,
                31.,
                357.,
                title,
                if cfg!(feature = "study") {
                    "Demo watch is connected"
                } else {
                    "Watch D3 is connected"
                },
            );
            center(
                cv,
                Font::Regular,
                16.,
                406.,
                detail,
                if cfg!(feature = "study") {
                    "No sample yet. Change the demo state in the sidebar to show readings."
                } else {
                    if snap.hr.age_seconds.is_some() {
                        "No recent reading. Waiting for new data from your watch."
                    } else {
                        "Waiting for a heart rate reading."
                    }
                },
            );
            if text_action(
                cv,
                p,
                Rect::new(mid - 104., 446., 208., 43.),
                crate::i18n::tr(self.settings.language, "View watch details"),
                inp,
            ) {
                self.go(Page::Device);
            }
            return UiAction::None;
        }
        let lang = self.settings.language;
        let x = 72.;
        if let Some(age) = snap.hr.age_seconds {
            cv.text(Font::Regular, 13., 298., 133., p.muted, &crate::i18n::received_ago(lang, age));
        }
        let subtitle = cw.battery.map_or_else(
            || "Watch D3".to_owned(),
            |b| format!("Watch D3   ·   {b}% battery"),
        );
        cv.dot(x + 4., 140., 4., p.ok);
        cv.text(Font::Semibold, 15., x + 18., 132., detail, &subtitle);
        let value = snap.hr.bpm.to_string();
        cv.text(Font::Semibold, 73., x, 164., title, &value);
        let unit = x + cv.measure(Font::Semibold, 73., &value) + 13.;
        cv.text(
            Font::Semibold,
            19.,
            unit,
            208.,
            if snap.hr.beat_pulse && !p.still {
                p.accent
            } else {
                detail
            },
            "BPM",
        );
        if text_action(
            cv,
            p,
            Rect::new(746., 124., 177., 38.),
            crate::i18n::tr(lang, "Watch details"),
            inp,
        ) {
            self.go(Page::Device);
        }
        if snap.hr.history.len() > 1 {
            let area = Rect::new(62., 274., 856., 216.);
            draw_chart(cv, p, area, &snap.hr.history);
        } else {
            center(
                cv,
                Font::Regular,
                16.,
                349.,
                detail,
                crate::i18n::tr(lang, "The graph starts with the next reading."),
            );
        }
        let stats = [
            (
                crate::i18n::tr(lang, "30 s average"),
                (snap.hr.avg_bpm > 0).then(|| format!("{} bpm", snap.hr.avg_bpm)),
            ),
            (
                crate::i18n::tr(lang, "Range"),
                (snap.hr.min_bpm > 0)
                    .then(|| format!("{}–{} bpm", snap.hr.min_bpm, snap.hr.max_bpm)),
            ),
            ("HRV", snap.hr.hrv_ms.map(|v| format!("{v:.0} ms"))),
            (crate::i18n::tr(lang, "Blood oxygen"), cw.spo2.map(|v| format!("{v}%"))),
        ];
        let count = stats.iter().filter(|(_, v)| v.is_some()).count().max(1);
        for (i, (k, v)) in stats
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k, v)))
            .enumerate()
        {
            let tx = x + 830. * i as f32 / count as f32;
            cv.text(Font::Regular, 14., tx, 537., detail, k);
            cv.text(Font::Semibold, 22., tx, 566., title, &v);
        }
        UiAction::None
    }

    pub(super) fn output(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let top=if self.expanded{76.}else{w.y};
        let act=self.draw_pulse_osc(cv,p,Rect::new(34.,top,916.,160.),snap,inp);
        let list=self.custom_output(cv,p,Rect::new(34.,top+173.,916.,410.),inp);
        if matches!(act,UiAction::None){list}else{act}
    }

    #[allow(clippy::too_many_lines)]
    fn device_ble_panel(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        x: f32,
        inner_w: f32,
        inp: InputState,
    ) -> UiAction {
        use crate::ble_hr::{self, BleCmd};
        use crate::i18n::tr;
        let lang = self.settings.language;
        let ble = ble_hr::snapshot();
        let mut action = UiAction::None;

        let hy = w.y + 18.;
        let status_col = if ble.connected {
            p.ok
        } else if ble.scanning {
            p.accent
        } else {
            p.muted
        };
        cv.dot(x + 7., hy + 15., 5.2, status_col);
        cv.text_clip(
            Font::Semibold,
            23.,
            Rect::new(x + 22., hy, inner_w - 430., 30.),
            p.fg,
            tr(lang, "BLE Heart Rate (0x180D)"),
            false,
        );
        let sub = if ble.status.is_empty() {
            tr(lang, "Pair Polar, Coospo, Garmin, or Xiaomi BLE HR monitors in Windows Bluetooth first.")
        } else {
            ble.status.as_str()
        };
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x + 22., hy + 30., inner_w - 22., 22.),
            p.muted,
            sub,
            false,
        );

        let badge_w = 176.;
        let mode_x = x + inner_w - badge_w - 224.;
        if liquid::selection(cv, p, Rect::new(mode_x, hy + 2., 68., 28.), "Huawei", false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::HuaweiWatch;
            return UiAction::Ble(BleCmd::Disconnect);
        }
        if liquid::selection(cv, p, Rect::new(mode_x + 72., hy + 2., 68., 28.), tr(lang, "Phone"), false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::PhoneBridge;
            crate::phone_bridge::ensure_discovery_listener();
            return UiAction::Ble(BleCmd::Disconnect);
        }
        let _ = liquid::selection(cv, p, Rect::new(mode_x + 144., hy + 2., 68., 28.), "BLE", true, inp);

        let badge_r = Rect::new(x + inner_w - badge_w, hy + 2., badge_w, 28.);
        let badge_txt = if ble.connected {
            match (ble.last_bpm > 0, ble.battery) {
                (true, Some(b)) => format!("{} BPM · {b}%", ble.last_bpm),
                (true, None) => format!("{} BPM", ble.last_bpm),
                (false, Some(b)) => format!("{} · {b}%", tr(lang, "Connected")),
                (false, None) => tr(lang, "Connected").to_owned(),
            }
        } else if ble.scanning {
            tr(lang, "Scanning…").to_owned()
        } else {
            tr(lang, "Offline").to_owned()
        };
        cv.rounded(badge_r, 14., theme::blend(p.raised, status_col, 0.14), 255);
        cv.ring(badge_r, 14., 1.1, status_col);
        cv.text_clip(Font::Semibold, 12.5, badge_r, status_col, &badge_txt, true);

        cv.fill(Rect::new(x, w.y + 76., inner_w, 2.4), if ble.connected { p.ok } else { p.line }, 255);

        // Paired BLE 0x180D devices list
        let list_y = w.y + 92.;
        cv.text(Font::Semibold, 13.5, x, list_y, p.fg, tr(lang, "Paired BLE Heart Rate monitors (0x180D)"));
        let box_r = Rect::new(x, list_y + 24., inner_w, 224.);
        cv.rounded(box_r, 14., p.raised, 255);
        cv.ring(box_r, 14., 1.0, p.line);

        if ble.devices.is_empty() {
            cv.text_clip(
                Font::Regular,
                13.5,
                Rect::new(box_r.x + 18., box_r.y + 20., box_r.w - 36., 24.),
                p.fg,
                tr(lang, "No paired BLE Heart Rate monitors scanned yet."),
                false,
            );
            cv.text_clip(
                Font::Regular,
                12.5,
                Rect::new(box_r.x + 18., box_r.y + 48., box_r.w - 36., 42.),
                p.muted,
                tr(lang, "1. Pair your chest strap or BLE smartwatch in Windows Settings → Bluetooth.  2. Click Scan & Connect below."),
                false,
            );
            cv.text_clip(
                Font::Regular,
                12.5,
                Rect::new(box_r.x + 18., box_r.y + 100., box_r.w - 36., 36.),
                p.muted,
                tr(lang, "Streams live BPM, RR-interval HRV, off-wrist status, and battery directly into VRChat OSC, HeartSpike, Chatbox 2.0, History, and Mini-Widget."),
                false,
            );
        } else {
            for (i, dev) in ble.devices.iter().take(4).enumerate() {
                let rr = Rect::new(box_r.x + 12., box_r.y + 12. + (i as f32) * 50., box_r.w - 24., 42.);
                let sel = self.ble_selected == i;
                let is_live = ble.connected && ble.device_id == dev.id;
                cv.register(rr);
                let hov = rr.contains(inp.mx, inp.my);
                if sel || hov {
                    cv.rounded(rr, 10., theme::blend(p.panel, p.accent, if sel { 0.16 } else { 0.08 }), 255);
                }
                if sel {
                    cv.ring(rr, 10., 1.2, p.accent);
                }
                cv.dot(rr.x + 16., rr.y + 21., 4.0, if is_live { p.ok } else { p.muted });
                cv.text_clip(Font::Semibold, 14., Rect::new(rr.x + 30., rr.y, rr.w - 160., 42.), p.fg, &dev.name, false);
                let tag = if is_live {
                    if ble.contact_lost { tr(lang, "Off wrist") } else { tr(lang, "Streaming") }
                } else {
                    "GATT 0x180D"
                };
                cv.text_clip(Font::Semibold, 12., Rect::new(rr.x + rr.w - 120., rr.y, 108., 42.), if is_live { p.ok } else { p.muted }, tag, true);
                if hov && inp.clicked {
                    self.ble_selected = i;
                }
            }
        }

        // Action row
        let btn_y = w.y + 358.;
        let chosen_id = ble.devices.get(self.ble_selected).map(|d| d.id.clone());
        if draw_btn(cv, p, Rect::new(x, btn_y, 196., 38.), tr(lang, "Scan & Connect"), true, false, inp) {
            action = UiAction::Ble(BleCmd::Connect(chosen_id));
        }
        if draw_btn(cv, p, Rect::new(x + 208., btn_y, 152., 38.), tr(lang, "Scan devices"), false, false, inp) {
            action = UiAction::Ble(BleCmd::Scan);
        }
        if ble.connected && draw_btn(cv, p, Rect::new(x + 372., btn_y, 146., 38.), tr(lang, "Disconnect"), false, true, inp) {
            action = UiAction::Ble(BleCmd::Disconnect);
        }
        if draw_btn(cv, p, Rect::new(x + inner_w - 196., btn_y, 196., 38.), tr(lang, "Open Bluetooth"), false, false, inp) {
            action = UiAction::OpenBluetooth;
        }

        // Footer with Bluetooth Adapter Health
        cv.fill(Rect::new(x, w.y + 412., inner_w, 1.), p.line, 255);
        cv.text(Font::Semibold, 13., x, w.y + 422., p.muted, tr(lang, "Connection details"));
        let bt_ok = self.bt_health.optimal;
        let bt_col = if bt_ok { p.ok } else { p.warn };
        let bt_lbl = tr(lang, if bt_ok { "BT Health: Optimal" } else if self.bt_health.adapters_power_saving > 0 { "BT Power-Save Active" } else { "BT Service Manual" });
        let bt_w = cv.measure(Font::Semibold, 12., bt_lbl);
        if bt_ok {
            cv.dot(x + inner_w - bt_w - 12., w.y + 429., 3.5, bt_col);
            cv.text(Font::Semibold, 12., x + inner_w - bt_w, w.y + 422., bt_col, bt_lbl);
        } else {
            let fix_r = Rect::new(x + inner_w - 122., w.y + 416., 122., 24.);
            cv.dot(fix_r.x - bt_w - 18., w.y + 429., 3.5, bt_col);
            cv.text(Font::Semibold, 12., fix_r.x - bt_w - 8., w.y + 422., bt_col, bt_lbl);
            if draw_btn(cv, p, fix_r, tr(lang, "Fix BT (UAC)"), false, false, inp) {
                action = UiAction::OptimizeBluetooth;
            }
        }
        cv.text_clip(Font::Regular, 13., Rect::new(x, w.y + 444., inner_w, 24.), p.muted, sub, false);

        action
    }

    #[allow(clippy::too_many_lines)]
    fn device_phone_bridge_panel(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        x: f32,
        inner_w: f32,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        use crate::i18n::tr;
        let lang = self.settings.language;
        crate::phone_bridge::ensure_discovery_listener();
        let cw = snap.watch.link.connected();
        let busy = self.connection.phase.busy();
        let reason = if cfg!(feature = "study") {
            "In-memory demo. No Phone Bridge network sockets are opened."
        } else {
            snap.watch.link.status_text()
        };
        let mut action = UiAction::None;

        let hy = w.y + 18.;
        let status_col = if cw.is_some() {
            p.ok
        } else if busy {
            p.accent
        } else {
            p.muted
        };
        cv.dot(x + 7., hy + 15., 5.2, status_col);
        cv.text_clip(
            Font::Semibold,
            23.,
            Rect::new(x + 22., hy, inner_w - 434., 30.),
            p.fg,
            tr(lang, "Phone Bridge (Android APK)"),
            false,
        );
        cv.text_clip(
            Font::Regular,
            13.5,
            Rect::new(x + 22., hy + 30., inner_w - 22., 22.),
            p.muted,
            tr(lang, "Connect PC to your Huawei Watch through the Nyades Pulse Android app over Wi-Fi or USB."),
            false,
        );

        let badge_w = 176.;
        let mode_x = x + inner_w - badge_w - 224.;
        if liquid::selection(cv, p, Rect::new(mode_x, hy + 2., 68., 28.), "Huawei", false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::HuaweiWatch;
            return UiAction::Watch(WatchCmd::Disconnect);
        }
        let _ = liquid::selection(cv, p, Rect::new(mode_x + 72., hy + 2., 68., 28.), tr(lang, "Phone"), true, inp);
        if liquid::selection(cv, p, Rect::new(mode_x + 144., hy + 2., 68., 28.), "BLE", false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::BleHeartRate;
            return UiAction::Ble(crate::ble_hr::BleCmd::Scan);
        }

        let badge_r = Rect::new(x + inner_w - badge_w, hy + 2., badge_w, 28.);
        let badge_txt = if let Some(dev) = cw {
            dev.battery.map_or_else(
                || tr(lang, "Connected").to_owned(),
                |b| format!("{} · {b}%", tr(lang, "Connected")),
            )
        } else if busy {
            tr(lang, "Connecting…").to_owned()
        } else {
            tr(lang, "Offline").to_owned()
        };
        cv.rounded(badge_r, 14., theme::blend(p.raised, status_col, 0.14), 255);
        cv.ring(badge_r, 14., 1.1, status_col);
        cv.text_clip(Font::Semibold, 12.5, badge_r, status_col, &badge_txt, true);

        cv.fill(Rect::new(x, w.y + 76., inner_w, 2.4), if cw.is_some() { p.ok } else if busy { p.accent } else { p.line }, 255);

        // Auto-discovered Android phones on LAN
        let disc_y = w.y + 92.;
        cv.text(Font::Semibold, 13.5, x, disc_y, p.fg, tr(lang, "Nearby phones running Nyades Pulse APK"));
        let phones = crate::phone_bridge::discovered_phones();
        let box_r = Rect::new(x, disc_y + 24., inner_w, 108.);
        cv.rounded(box_r, 14., p.raised, 255);
        cv.ring(box_r, 14., 1.0, p.line);
        if phones.is_empty() {
            cv.text_clip(
                Font::Regular,
                13.,
                Rect::new(box_r.x + 16., box_r.y + 16., box_r.w - 32., 24.),
                p.fg,
                tr(lang, "Listening for phones on local Wi-Fi (UDP 39472)…"),
                false,
            );
            cv.text_clip(
                Font::Regular,
                12.5,
                Rect::new(box_r.x + 16., box_r.y + 44., box_r.w - 32., 46.),
                p.muted,
                tr(lang, "Open Nyades Pulse on your phone → Bridge tab → enable PC Bridge. Or connect over USB with `adb forward tcp:39471 tcp:39471` and host 127.0.0.1."),
                false,
            );
        } else {
            for (i, ph) in phones.iter().take(2).enumerate() {
                let rr = Rect::new(box_r.x + 12., box_r.y + 10. + (i as f32) * 46., box_r.w - 24., 40.);
                let selected = self.settings.watch.bridge_host == ph.host
                    && self.settings.watch.bridge_port == ph.port;
                cv.register(rr);
                let hov = rr.contains(inp.mx, inp.my);
                if selected || hov {
                    cv.rounded(rr, 10., theme::blend(p.panel, p.accent, if selected { 0.16 } else { 0.08 }), 255);
                }
                if selected {
                    cv.ring(rr, 10., 1.2, p.accent);
                }
                cv.dot(rr.x + 16., rr.y + 20., 4.0, p.ok);
                let label = format!("{} · {} ({}:{})", ph.phone_name, ph.watch_name, ph.host, ph.port);
                cv.text_clip(Font::Semibold, 13.5, Rect::new(rr.x + 30., rr.y, rr.w - 130., 40.), p.fg, &label, false);
                cv.text_clip(Font::Semibold, 12., Rect::new(rr.x + rr.w - 92., rr.y, 82., 40.), p.accent, tr(lang, "Use phone"), true);
                if hov && inp.clicked {
                    self.settings.watch.bridge_host = ph.host.clone();
                    self.settings.watch.bridge_port = ph.port;
                    self.set_info(format!("Selected {} ({}:{}) — enter the 6-digit PIN and Connect.", ph.phone_name, ph.host, ph.port));
                }
            }
        }

        // Host, Port, PIN inputs
        let form_y = w.y + 240.;
        let host_w = inner_w - 310.;
        let port_x = x + host_w + 14.;
        let pin_x = port_x + 124.;
        cv.text(Font::Semibold, 13., x, form_y, p.fg, tr(lang, "Phone IP or host"));
        cv.text(Font::Semibold, 13., port_x, form_y, p.fg, tr(lang, "Port"));
        cv.text(Font::Semibold, 13., pin_x, form_y, p.fg, tr(lang, "6-digit PIN"));

        let cur_host = self.settings.watch.bridge_host.clone();
        let cur_port = self.settings.watch.bridge_port.to_string();
        let cur_pin = self.settings.watch.bridge_pin.clone();
        self.input(cv, p, EditField::BridgeHost, Rect::new(x, form_y + 22., host_w, 36.), &cur_host, "192.168.1.42 or 127.0.0.1", inp);
        self.input(cv, p, EditField::BridgePort, Rect::new(port_x, form_y + 22., 110., 36.), &cur_port, "39471", inp);
        self.input(cv, p, EditField::BridgePin, Rect::new(pin_x, form_y + 22., 172., 36.), &cur_pin, "6-digit PIN", inp);

        cv.text_clip(
            Font::Regular,
            12.5,
            Rect::new(x, form_y + 68., inner_w, 22.),
            p.muted,
            tr(lang, "AES-256-GCM encrypted RFCOMM tunnel · Full Watch D3 telemetry, Touch Alerts, Screen Studio & Elbow Tracker work through your phone."),
            false,
        );

        // Action row
        let btn_y = w.y + 358.;
        if let Some(device) = cw {
            let gap = 12.;
            let bw = (inner_w - gap * 4.) / 5.;
            for (i, (label, act)) in [
                ("Reconnect", UiAction::Watch(WatchCmd::Connect)),
                ("Sync time", UiAction::Watch(WatchCmd::SyncTime)),
                (
                    if device.finding { "Stop ring" } else { "Find watch" },
                    UiAction::Watch(WatchCmd::FindWatch(!device.finding)),
                ),
                ("Reset stats", UiAction::ResetStats),
                ("Disconnect", UiAction::Watch(WatchCmd::Disconnect)),
            ]
            .into_iter()
            .enumerate()
            {
                if draw_btn(cv, p, Rect::new(x + i as f32 * (bw + gap), btn_y, bw, 38.), tr(lang, label), false, i == 4, inp) {
                    action = act;
                }
            }
        } else if busy {
            if draw_btn(cv, p, Rect::new(x, btn_y, 196., 38.), tr(lang, "Cancel"), true, false, inp) {
                action = UiAction::Watch(WatchCmd::Disconnect);
            }
        } else {
            if draw_btn(cv, p, Rect::new(x, btn_y, 210., 38.), tr(lang, "Connect via Phone"), true, false, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    action = UiAction::Watch(WatchCmd::Connect);
                }
            }
            if draw_btn(cv, p, Rect::new(x + 222., btn_y, 178., 38.), tr(lang, "Pair via Phone"), false, false, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    action = UiAction::Watch(WatchCmd::PairWatch);
                }
            }
            if draw_btn(cv, p, Rect::new(x + 412., btn_y, 126., 38.), tr(lang, "Save"), false, false, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    action = UiAction::Save;
                }
            }
        }

        // Footer
        cv.fill(Rect::new(x, w.y + 412., inner_w, 1.), p.line, 255);
        cv.text(Font::Semibold, 13., x, w.y + 422., p.muted, tr(lang, "Connection details"));
        cv.text_clip(Font::Regular, 13., Rect::new(x, w.y + 444., inner_w, 24.), p.muted, reason, false);

        action
    }

    pub(super) fn device(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        use crate::i18n::tr;
        use connection::{Phase, StepState, connection_steps};

        cv.rounded(w, 24., p.panel, 255);
        let x = w.x + 32.;
        let inner_w = (w.w - 64.).max(320.);
        if self.settings.watch.device_mode == crate::config::DeviceMode::BleHeartRate {
            return self.device_ble_panel(cv, p, w, x, inner_w, inp);
        }
        if self.settings.watch.device_mode == crate::config::DeviceMode::PhoneBridge {
            return self.device_phone_bridge_panel(cv, p, w, x, inner_w, snap, inp);
        }
        if !self.paired_watches_checked {
            self.paired_watches_checked = true;
            self.paired_watches = crate::win::list_paired_huawei_watches();
        }
        let cw = snap.watch.link.connected();
        let reason = if cfg!(feature = "study") {
            "In-memory demo. No Bluetooth requests, pairing or vibration."
        } else {
            snap.watch.link.status_text()
        };
        let lang = self.settings.language;
        let phase = self.connection.phase;
        let (steps, current_step) = connection_steps(&snap.watch.link, phase);
        let any_failed = steps.contains(&StepState::Failed);
        let busy = phase.busy();

        // Smooth 0..1 wave for active step animation (completely static when Reduce motion is on)
        let pulse_t = if p.still || !busy {
            0.5
        } else {
            ((std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis())
                % 1400) as f32)
                / 1400.
        };
        let breathe = 0.5 - 0.5 * (pulse_t * std::f32::consts::TAU).cos();

        // ── 1. Header zone: live status dot + title + tip + stage badge ──
        let hy = w.y + 18.;
        let status_col = if cw.is_some() {
            p.ok
        } else if self.connection.cancelling || busy {
            p.accent
        } else if any_failed {
            if matches!(phase, Phase::PairRequired | Phase::Timeout) {
                p.warn
            } else {
                p.err
            }
        } else {
            p.muted
        };
        if busy && !p.still {
            cv.ring_alpha(
                Rect::new(x - 1. - breathe * 3., hy + 7. - breathe * 3., 16. + breathe * 6., 16. + breathe * 6.),
                8. + breathe * 3.,
                1.4,
                p.accent,
                ((1.0 - breathe * 0.7) * 180.0) as u8,
            );
        }
        cv.dot(x + 7., hy + 15., 5.2, status_col);

        let title = if self.connection.cancelling {
            tr(lang, "Cancelling…")
        } else {
            tr(lang, phase.screen_title())
        };
        let badge_w = 176.;
        let mode_x = x + inner_w - badge_w - 224.;
        cv.text_clip(
            Font::Semibold,
            23.,
            Rect::new(x + 22., hy, (mode_x - (x + 22.) - 12.).max(160.), 30.),
            p.fg,
            title,
            false,
        );
        let _ = liquid::selection(cv, p, Rect::new(mode_x, hy + 2., 68., 28.), "Huawei", true, inp);
        if liquid::selection(cv, p, Rect::new(mode_x + 72., hy + 2., 68., 28.), tr(lang, "Phone"), false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::PhoneBridge;
            crate::phone_bridge::ensure_discovery_listener();
            return UiAction::None;
        }
        if liquid::selection(cv, p, Rect::new(mode_x + 144., hy + 2., 68., 28.), "BLE", false, inp) {
            self.settings.watch.device_mode = crate::config::DeviceMode::BleHeartRate;
            return UiAction::Ble(crate::ble_hr::BleCmd::Scan);
        }
        let help = if self.connection.cancelling {
            tr(lang, "Your saved pairing won’t be removed.")
        } else {
            tr(lang, phase.screen_tip())
        };
        cv.text_clip(
            Font::Regular,
            14.,
            Rect::new(x + 22., hy + 30., inner_w - 22., 22.),
            p.muted,
            help,
            false,
        );

        // Right stage pill badge
        let badge_r = Rect::new(x + inner_w - badge_w, hy + 2., badge_w, 28.);
        let badge_txt = if let Some(dev) = cw {
            dev.battery.map_or_else(
                || tr(lang, "Connected").to_owned(),
                |b| format!("{} · {b}%", tr(lang, "Connected")),
            )
        } else if current_step > 0 {
            crate::i18n::step_progress_badge(lang, current_step, 5)
        } else {
            tr(lang, "Offline").to_owned()
        };
        cv.rounded(badge_r, 14., theme::blend(p.raised, status_col, 0.14), 255);
        cv.ring(badge_r, 14., 1.1, status_col);
        cv.text_clip(Font::Semibold, 12.5, badge_r, status_col, &badge_txt, true);

        // ── 2. Horizontal thin progress bar (2.4px stays opaque semantic ink at 0% glass) ──
        let bar_y = w.y + 76.;
        cv.fill(Rect::new(x, bar_y, inner_w, 2.4), p.line, 255);
        let done_count = steps.iter().filter(|s| **s == StepState::Done).count() as f32;
        let fill_frac = if cw.is_some() {
            1.0
        } else if busy {
            ((done_count + 0.35 + 0.45 * breathe) / 5.0).clamp(0.08, 0.98)
        } else if any_failed {
            ((done_count + 0.5) / 5.0).clamp(0.10, 0.95)
        } else {
            0.0
        };
        if fill_frac > 0.0 {
            cv.fill(Rect::new(x, bar_y, inner_w * fill_frac, 2.4), status_col, 255);
        }

        // ── 3. Five-stage live visual connection pipeline (all on one screen) ──
        let stage_titles = [
            "Find Watch D3",
            "Windows Bluetooth",
            "Watch RFCOMM link",
            "Watch D3 confirmation",
            "Sync & ready",
        ];
        let mut inline_action = UiAction::None;
        let list_y = w.y + 88.;
        let row_pitch = 52.;
        let row_h = 46.;
        for i in 0..5usize {
            let st = steps.get(i).copied().unwrap_or(StepState::Pending);
            let ry = list_y + i as f32 * row_pitch;
            let row_r = Rect::new(x, ry, inner_w, row_h);
            match st {
                StepState::Active => {
                    cv.rounded(row_r, 12., theme::blend(p.raised, p.accent, 0.14), 255);
                    cv.ring(row_r, 12., 1.2, p.accent);
                }
                StepState::Failed => {
                    cv.rounded(row_r, 12., theme::blend(p.raised, p.err, 0.12), 255);
                    cv.ring(row_r, 12., 1.2, p.err);
                }
                StepState::Done | StepState::Pending => {}
            }

            // Connector line to next stage node
            let cx = x + 22.;
            let cy = ry + row_h * 0.5;
            if i < 4 {
                let conn_col = if st == StepState::Done { p.ok } else { p.line };
                cv.fill(Rect::new(cx - 1.0, cy + 13.0, 2.0, row_pitch - 26.0), conn_col, 255);
            }

            // Circular node indicator (crisp semantic ink at every opacity)
            let node_r = Rect::new(cx - 12., cy - 12., 24., 24.);
            match st {
                StepState::Done => {
                    cv.ring(node_r, 12., 1.8, p.ok);
                    cv.polyline(
                        &[(cx - 4.5, cy + 0.5), (cx - 1.2, cy + 3.8), (cx + 5.0, cy - 3.6)],
                        2.0,
                        p.ok,
                        false,
                    );
                }
                StepState::Active => {
                    if !p.still {
                        let expand = breathe * 3.5;
                        cv.ring_alpha(
                            Rect::new(
                                cx - 12. - expand,
                                cy - 12. - expand,
                                24. + expand * 2.,
                                24. + expand * 2.,
                            ),
                            12. + expand,
                            1.3,
                            p.accent,
                            ((1.0 - breathe * 0.75) * 190.0) as u8,
                        );
                    }
                    cv.ring(node_r, 12., 2.0, p.accent);
                    cv.dot(cx, cy, 4.2, p.accent);
                }
                StepState::Failed => {
                    cv.ring(node_r, 12., 1.8, p.err);
                    cv.line(cx, cy - 5.2, cx, cy + 1.2, 2.0, p.err);
                    cv.dot(cx, cy + 4.8, 1.4, p.err);
                }
                StepState::Pending => {
                    cv.ring(node_r, 12., 1.2, p.line);
                    let num = format!("{}", i + 1);
                    cv.text_clip(Font::Semibold, 12., node_r, p.muted, &num, true);
                }
            }

            // Stage title + live stage-specific subtitle
            let title_col = match st {
                StepState::Pending => p.muted,
                StepState::Failed => p.err,
                StepState::Active | StepState::Done => p.fg,
            };
            let title_key = stage_titles.get(i).copied().unwrap_or("");
            cv.text_clip(
                if st == StepState::Pending {
                    Font::Regular
                } else {
                    Font::Semibold
                },
                14.,
                Rect::new(x + 48., ry + 4., inner_w - 252., 20.),
                title_col,
                tr(lang, title_key),
                false,
            );

            let sub_owned: String;
            let sub_text: &str = if cfg!(feature = "study") && st == StepState::Active {
                tr(lang, "Simulation preview — no Bluetooth actions are sent.")
            } else {
                match (i, st) {
                    (0, StepState::Done) => tr(lang, "Watch D3 found in Windows Bluetooth."),
                    (0, StepState::Failed) => {
                        tr(lang, "Not found in Windows. Open Bluetooth and add Watch D3.")
                    }
                    (0, _) => tr(lang, "Locate Watch D3 in Windows Bluetooth devices."),

                    (1, StepState::Done) => tr(lang, "Windows pairing confirmed with link key."),
                    (1, StepState::Active) if phase == Phase::Windows => {
                        tr(lang, "Confirm pairing in Windows or on Watch D3 if prompted.")
                    }
                    (1, StepState::Active) => {
                        sub_owned = reason.to_owned();
                        &sub_owned
                    }
                    (1, StepState::Failed) => {
                        tr(lang, "Pairing failed or key missing. Use Repair Bluetooth or Open Bluetooth.")
                    }
                    (1, StepState::Pending) => {
                        tr(lang, "Verify encrypted Classic Bluetooth link key with Windows.")
                    }

                    (2, StepState::Done) => tr(lang, "RFCOMM channel open."),
                    (2, StepState::Active) => {
                        sub_owned = reason.to_owned();
                        &sub_owned
                    }
                    (2, StepState::Failed) => {
                        tr(lang, "Watch didn’t answer RFCOMM. Keep watch nearby or click Repair Bluetooth.")
                    }
                    (2, StepState::Pending) => {
                        tr(lang, "Open the encrypted Bluetooth Classic channel to Watch D3.")
                    }

                    (3, StepState::Done) => tr(lang, "Watch D3 session authorized."),
                    (3, StepState::Active) if phase == Phase::Confirmation => {
                        tr(lang, "Unlock Watch D3 and tap the checkmark within 60 seconds.")
                    }
                    (3, StepState::Active) => {
                        sub_owned = reason.to_owned();
                        &sub_owned
                    }
                    (3, StepState::Failed) => tr(lang, phase.screen_tip()),
                    (3, StepState::Pending) => {
                        tr(lang, "Verify encrypted Pulse session and Huawei ID on Watch D3.")
                    }

                    (4, StepState::Done) => {
                        if let Some(dev) = cw {
                            let model = if dev.info.model.is_empty() {
                                "Watch D3"
                            } else {
                                dev.info.model.as_str()
                            };
                            sub_owned = match dev.battery {
                                Some(b) => format!("{model} · {b}% · {}", tr(lang, "Connected and streaming watch telemetry.")),
                                None => format!("{model} · {}", tr(lang, "Connected and streaming watch telemetry.")),
                            };
                            &sub_owned
                        } else {
                            tr(lang, "Connected and streaming watch telemetry.")
                        }
                    }
                    (4, StepState::Active) => tr(lang, "Syncing watch data…"),
                    (4, _) => tr(lang, "Load battery, health, alarms, watch faces, and notifications."),
                    _ => "",
                }
            };
            cv.text_clip(
                Font::Regular,
                12.5,
                Rect::new(x + 48., ry + 24., inner_w - 252., 18.),
                if st == StepState::Active { p.fg } else { p.muted },
                sub_text,
                false,
            );

            // Right-side per-stage action button (when failed) or crisp status tag
            let right_r = Rect::new(x + inner_w - 196., ry + 8., 186., 30.);
            let stage_fix: Option<(&str, UiAction)> = if st == StepState::Failed && !self.connection.cancelling {
                match (i, phase) {
                    (0, Phase::Missing) => Some(("Open Bluetooth", UiAction::OpenBluetooth)),
                    (1, Phase::WindowsError) => {
                        Some(("Repair Bluetooth", UiAction::Watch(WatchCmd::RepairBluetooth)))
                    }
                    (2, Phase::RadioError) => {
                        Some(("Repair Bluetooth", UiAction::Watch(WatchCmd::RepairBluetooth)))
                    }
                    (3, Phase::AccountMissing | Phase::AccountMismatch) => {
                        Some(("Open Huawei ID", UiAction::None))
                    }
                    (3, Phase::PairRequired | Phase::Timeout) => {
                        Some(("Pair watch", UiAction::Watch(WatchCmd::PairWatch)))
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some((btn_lbl, btn_act)) = stage_fix {
                if draw_btn(cv, p, right_r, tr(lang, btn_lbl), false, false, inp) {
                    if matches!(phase, Phase::AccountMissing | Phase::AccountMismatch) && i == 3 {
                        self.go(Page::Media);
                        self.account_draft.clear();
                        self.begin_edit(EditField::AccountId, "");
                        return UiAction::None;
                    }
                    inline_action = btn_act;
                }
            } else if i == 0 && self.paired_watches.len() > 1 {
                let lbl = format!("{} ({})", tr(lang, "Switch watch"), self.paired_watches.len());
                if draw_btn(cv, p, right_r, &lbl, false, false, inp) {
                    let cur_mac = cw.map(|c| c.mac_str.as_str()).unwrap_or("");
                    let cur_idx = self
                        .paired_watches
                        .iter()
                        .position(|(m, _)| format!("{m:012X}").eq_ignore_ascii_case(&cur_mac.replace(':', "")))
                        .unwrap_or(0);
                    let next_idx = (cur_idx + 1) % self.paired_watches.len();
                    if let Some((mac_u64, name)) = self.paired_watches.get(next_idx) {
                        let b = mac_u64.to_be_bytes();
                        let mac_str = format!("{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", b[2], b[3], b[4], b[5], b[6], b[7]);
                        self.settings.watch.shape = crate::config::WatchShape::from_model_name(name);
                        inline_action = UiAction::Watch(WatchCmd::SelectWatch {
                            mac: mac_str,
                            name: name.clone(),
                        });
                    }
                }
            } else {
                let (tag_key, tag_col) = match st {
                    StepState::Done => ("Done", p.ok),
                    StepState::Active => ("In progress…", p.accent),
                    StepState::Failed => ("Attention", p.err),
                    StepState::Pending => ("Waiting", p.muted),
                };
                let tag_txt = tr(lang, tag_key);
                let tw = cv.measure(Font::Semibold, 12.5, tag_txt);
                cv.text(
                    if matches!(st, StepState::Active | StepState::Failed | StepState::Done) {
                        Font::Semibold
                    } else {
                        Font::Regular
                    },
                    12.5,
                    x + inner_w - 12. - tw,
                    ry + 15.,
                    tag_col,
                    tag_txt,
                );
            }
        }

        // ── 4. Action bar (stays right on this screen so user watches every step live) ──
        let btn_y = w.y + 358.;
        let mut bar_action = UiAction::None;
        if !self.connection.cancelling {
            if let Some(device) = cw {
                let gap = 12.;
                let bw = (inner_w - gap * 4.) / 5.;
                for (i, (label, action)) in [
                    ("Reconnect", UiAction::Watch(WatchCmd::Connect)),
                    ("Sync time", UiAction::Watch(WatchCmd::SyncTime)),
                    (
                        if device.finding { "Stop ring" } else { "Find watch" },
                        UiAction::Watch(WatchCmd::FindWatch(!device.finding)),
                    ),
                    ("Reset stats", UiAction::ResetStats),
                    ("Disconnect", UiAction::Watch(WatchCmd::Disconnect)),
                ]
                .into_iter()
                .enumerate()
                {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + i as f32 * (bw + gap), btn_y, bw, 38.),
                        tr(lang, label),
                        false,
                        i == 4,
                        inp,
                    ) {
                        bar_action = action;
                    }
                }
            } else {
                if draw_btn(
                    cv,
                    p,
                    Rect::new(x, btn_y, 196., 38.),
                    tr(lang, phase.primary()),
                    true,
                    false,
                    inp,
                ) {
                    bar_action = self.connection_primary();
                }
                if busy {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 208., btn_y, 196., 38.),
                        tr(lang, "Open Bluetooth"),
                        false,
                        false,
                        inp,
                    ) {
                        bar_action = UiAction::OpenBluetooth;
                    }
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 416., btn_y, 244., 38.),
                        if cfg!(feature = "study") {
                            "How does this demo work?"
                        } else {
                            tr(lang, "No prompt on your watch?")
                        },
                        false,
                        false,
                        inp,
                    ) {
                        self.connection.help = !self.connection.help;
                    }
                } else if phase == Phase::Missing {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 208., btn_y, 196., 38.),
                        tr(lang, "I added my watch"),
                        false,
                        false,
                        inp,
                    ) {
                        bar_action = UiAction::Watch(WatchCmd::Connect);
                    }
                } else {
                    let mut bx = x + 208.;
                    if !matches!(phase, Phase::PairRequired | Phase::Timeout | Phase::WindowsError) {
                        if draw_btn(
                            cv,
                            p,
                            Rect::new(bx, btn_y, 166., 38.),
                            tr(lang, "Pair watch"),
                            false,
                            false,
                            inp,
                        ) {
                            bar_action = UiAction::Watch(WatchCmd::PairWatch);
                        }
                        bx += 178.;
                    }
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(bx, btn_y, 192., 38.),
                        tr(lang, "Repair Bluetooth"),
                        false,
                        false,
                        inp,
                    ) {
                        bar_action = UiAction::Watch(WatchCmd::RepairBluetooth);
                    }
                    bx += 204.;
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(bx, btn_y, 196., 38.),
                        tr(lang, "Open Bluetooth"),
                        false,
                        false,
                        inp,
                    ) {
                        bar_action = UiAction::OpenBluetooth;
                    }
                }
            }
        }

        // ── 5. Compact technical details footer + Bluetooth adapter health indicator ──
        cv.fill(Rect::new(x, w.y + 412., inner_w, 1.), p.line, 255);
        cv.text(Font::Semibold, 13., x, w.y + 422., p.muted, tr(lang, "Connection details"));
        let bt_ok = self.bt_health.optimal;
        let bt_col = if bt_ok { p.ok } else { p.warn };
        let bt_lbl = tr(lang, if bt_ok {
            "BT Health: Optimal"
        } else if self.bt_health.adapters_power_saving > 0 {
            "BT Power-Save Active"
        } else {
            "BT Service Manual"
        });
        let bt_w = cv.measure(Font::Semibold, 12., bt_lbl);
        if bt_ok {
            cv.dot(x + inner_w - bt_w - 12., w.y + 429., 3.5, bt_col);
            cv.text(Font::Semibold, 12., x + inner_w - bt_w, w.y + 422., bt_col, bt_lbl);
        } else {
            let fix_r = Rect::new(x + inner_w - 122., w.y + 416., 122., 24.);
            cv.dot(fix_r.x - bt_w - 18., w.y + 429., 3.5, bt_col);
            cv.text(Font::Semibold, 12., fix_r.x - bt_w - 8., w.y + 422., bt_col, bt_lbl);
            if draw_btn(cv, p, fix_r, tr(lang, "Fix BT (UAC)"), false, false, inp) {
                bar_action = UiAction::OptimizeBluetooth;
            }
        }
        let detail_text = if self.connection.help {
            phase.screen_help()
        } else {
            reason
        };
        let mut line = String::new();
        let mut ty = w.y + 442.;
        for ch in detail_text.chars() {
            if ch == '\n' || cv.measure(Font::Regular, 13.5, &line) >= inner_w - 8. {
                cv.text(Font::Regular, 13.5, x, ty, p.muted, &line);
                ty += 19.;
                line.clear();
                if ty > w.y + w.h - 20. {
                    break;
                }
                if ch == '\n' {
                    continue;
                }
            }
            line.push(ch);
        }
        if ty <= w.y + w.h - 12. {
            cv.text(Font::Regular, 13.5, x, ty, p.muted, &line);
        }

        if !matches!(inline_action, UiAction::None) {
            inline_action
        } else {
            bar_action
        }
    }

    pub(super) fn tools(&mut self, cv: &mut Canvas, p: Paint, inp: InputState) -> UiAction {
        use crate::i18n::{Lang, tr};
        let lang = self.settings.language;
        let menu = Rect::new(486., 72., 328., 446.);
        if inp.clicked && !menu.contains(inp.mx, inp.my) {
            self.overlay = Overlay::None;
            return UiAction::None;
        }
        cv.rounded(
            Rect::new(menu.x - 2., menu.y + 3., menu.w + 4., menu.h + 2.),
            23.,
            0,
            33,
        );
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.in_popup = true;
            cv.cut_ink(menu);
        }
        cv.rounded(menu, 21., p.panel, 255);
        cv.ring(menu, 21., 0.9, p.line);
        let x = menu.x + 14.;
        let width = menu.w - 28.;

        // Language picker (always readable in native script)
        cv.text(Font::Semibold, 13., x + 4., menu.y + 16., p.muted, tr(lang, "Language"));
        let bw3 = (width - 12.) / 3.;
        for (i, choice) in Lang::ALL.into_iter().enumerate() {
            let r = if i < 3 {
                Rect::new(x + i as f32 * (bw3 + 6.), menu.y + 40., bw3, 30.)
            } else {
                let bw2 = (width - 6.) / 2.;
                Rect::new(x + (i - 3) as f32 * (bw2 + 6.), menu.y + 76., bw2, 30.)
            };
            if liquid::selection(cv, p, r, choice.native_name(), lang == choice, inp) {
                self.settings.language = choice;
            }
        }
        cv.fill(Rect::new(x, menu.y + 116., width, 1.), p.line, 255);

        if liquid::toggle(
            cv,
            p,
            Rect::new(x + 2., menu.y + 124., width - 4., 42.),
            tr(
                lang,
                if cfg!(feature = "study") {
                    "Simulate startup"
                } else {
                    "Start with Windows"
                },
            ),
            self.startup,
            inp,
        ) {
            return UiAction::ToggleStartup;
        }
        cv.fill(Rect::new(x, menu.y + 173., width, 1.), p.line, 255);

        let upd_row = Rect::new(x - 3., menu.y + 181., width + 6., 39.);
        cv.register(upd_row);
        let upd_hover = upd_row.contains(inp.mx, inp.my);
        if upd_hover {
            cv.rounded(upd_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 8., upd_row.y + 11.5, p.fg, tr(lang, "Updates"));
        let (upd_tag, upd_col) = match &self.updater.status {
            crate::updater::Status::Checking => (tr(lang, "Checking…").to_string(), p.muted),
            crate::updater::Status::UpToDate => (
                crate::i18n::update_up_to_date_tag(lang, crate::updater::VERSION),
                p.ok,
            ),
            crate::updater::Status::Available(o) => {
                (crate::i18n::update_ready_tag(lang, &o.version), p.accent)
            }
            crate::updater::Status::Installing { .. }
            | crate::updater::Status::Restarting { .. } => {
                (tr(lang, "Installing…").to_string(), p.accent)
            }
            crate::updater::Status::Error { offer: Some(o), .. } => {
                (crate::i18n::update_ready_tag(lang, &o.version), p.accent)
            }
            crate::updater::Status::Idle | crate::updater::Status::Error { offer: None, .. } => {
                (format!("v{}", crate::updater::VERSION), p.muted)
            }
        };
        let uw = cv.measure(Font::Regular, 12.5, &upd_tag);
        cv.text(
            Font::Regular,
            12.5,
            upd_row.x + upd_row.w - uw - 24.,
            upd_row.y + 12.5,
            upd_col,
            &upd_tag,
        );
        cv.polyline(
            &[
                (upd_row.x + upd_row.w - 14., upd_row.y + 15.5),
                (upd_row.x + upd_row.w - 10., upd_row.y + 19.5),
                (upd_row.x + upd_row.w - 14., upd_row.y + 23.5),
            ],
            1.3,
            p.muted,
            false,
        );
        if upd_hover && inp.clicked {
            self.overlay = Overlay::Updates;
            return UiAction::None;
        }

        let gh_row = Rect::new(x - 3., menu.y + 222., width + 6., 39.);
        cv.register(gh_row);
        let gh_hover = gh_row.contains(inp.mx, inp.my);
        if gh_hover {
            cv.rounded(gh_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 8., gh_row.y + 11.5, p.fg, tr(lang, "GitHub"));
        let gh_hint = "N1ades/nyades-pulse ↗";
        let ghw = cv.measure(Font::Regular, 12.5, gh_hint);
        cv.text(
            Font::Regular,
            12.5,
            gh_row.x + gh_row.w - ghw - 12.,
            gh_row.y + 12.5,
            p.muted,
            gh_hint,
        );
        if gh_hover && inp.clicked {
            self.overlay = Overlay::None;
            return UiAction::OpenGitHub;
        }

        let folder_row = Rect::new(x - 3., menu.y + 263., width + 6., 39.);
        cv.register(folder_row);
        let folder_hover = folder_row.contains(inp.mx, inp.my);
        if folder_hover {
            cv.rounded(folder_row, 12., p.raised, 255);
        }
        cv.text(
            Font::Semibold,
            14.,
            x + 8.,
            folder_row.y + 11.5,
            p.fg,
            tr(
                lang,
                if cfg!(feature = "study") {
                    "Data · kept in memory"
                } else {
                    "Open data folder"
                },
            ),
        );
        if folder_hover && inp.clicked {
            self.overlay = Overlay::None;
            return UiAction::OpenFolder;
        }

        let mini_row = Rect::new(x - 3., menu.y + 304., width + 6., 39.);
        cv.register(mini_row);
        let mini_hover = mini_row.contains(inp.mx, inp.my);
        if mini_hover {
            cv.rounded(mini_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 8., mini_row.y + 11.5, p.fg, tr(lang, "Mini-Widget"));
        let mini_on = crate::mini_widget::is_open();
        let mini_tag = tr(lang, if mini_on { "On" } else { "Off" });
        let mtw = cv.measure(Font::Regular, 12.5, mini_tag);
        cv.text(
            Font::Regular,
            12.5,
            mini_row.x + mini_row.w - mtw - 12.,
            mini_row.y + 12.5,
            if mini_on { p.ok } else { p.muted },
            mini_tag,
        );
        if mini_hover && inp.clicked {
            self.overlay = Overlay::None;
            return UiAction::ToggleMiniWidget;
        }

        let wiz_row = Rect::new(x - 3., menu.y + 345., width + 6., 39.);
        cv.register(wiz_row);
        let wiz_hover = wiz_row.contains(inp.mx, inp.my);
        if wiz_hover {
            cv.rounded(wiz_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 8., wiz_row.y + 11.5, p.fg, tr(lang, "Setup wizard"));
        if wiz_hover && inp.clicked {
            self.overlay = Overlay::Onboarding(0);
            return UiAction::None;
        }

        cv.fill(Rect::new(x, menu.y + 390., width, 1.), p.line, 255);
        let quit_row = Rect::new(x - 3., menu.y + 396., width + 6., 39.);
        cv.register(quit_row);
        let quit_hover = quit_row.contains(inp.mx, inp.my);
        if quit_hover {
            cv.rounded(quit_row, 12., p.raised, 255);
        }
        cv.text(
            Font::Semibold,
            14.,
            x + 8.,
            quit_row.y + 11.5,
            p.err,
            tr(
                lang,
                if cfg!(feature = "study") {
                    "Quit simulation"
                } else {
                    "Quit Pulse"
                },
            ),
        );
        if quit_hover && inp.clicked {
            self.overlay = Overlay::None;
            return UiAction::Quit;
        }
        UiAction::None
    }

    pub(super) fn updates_sheet(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        inp: InputState,
    ) -> UiAction {
        use crate::i18n::tr;
        use crate::updater::{ASSET, Status, VERSION};
        let lang = self.settings.language;
        let menu = Rect::new(414., 72., 446., 336.);
        if inp.clicked && !menu.contains(inp.mx, inp.my) {
            self.overlay = Overlay::None;
            return UiAction::None;
        }
        cv.rounded(
            Rect::new(menu.x - 2., menu.y + 3., menu.w + 4., menu.h + 2.),
            23.,
            0,
            33,
        );
        #[cfg(feature = "rust-glass-ui")]
        {
            cv.in_popup = true;
            cv.cut_ink(menu);
        }
        cv.rounded(menu, 21., p.panel, 255);
        cv.ring(menu, 21., 0.9, p.line);

        let x = menu.x + 22.;
        let w = menu.w - 44.;
        cv.text(Font::Semibold, 18., x, menu.y + 20., p.fg, tr(lang, "Updates"));
        let ver_badge = format!("v{VERSION}");
        let vbw = cv.measure(Font::Semibold, 12., &ver_badge) + 16.;
        let vb_r = Rect::new(menu.x + menu.w - vbw - 56., menu.y + 20., vbw, 24.);
        cv.rounded(vb_r, 8., p.raised, 255);
        cv.text_clip(Font::Semibold, 12., vb_r, p.muted, &ver_badge, true);

        let close_r = Rect::new(menu.x + menu.w - 44., menu.y + 16., 30., 30.);
        cv.register(close_r);
        let close_hov = close_r.contains(inp.mx, inp.my);
        if close_hov {
            cv.rounded(close_r, 10., p.raised, 255);
        }
        let (cx, cy) = (close_r.x + 15., close_r.y + 15.);
        cv.line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, 1.4, p.muted);
        cv.line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, 1.4, p.muted);
        if close_hov && inp.clicked {
            self.overlay = Overlay::None;
            return UiAction::None;
        }

        let (headline, head_col, detail) = match &self.updater.status {
            Status::Idle => (
                tr(lang, "Check for stable updates").to_string(),
                p.fg,
                format!("GitHub Releases · {ASSET}"),
            ),
            Status::Checking => (
                tr(lang, "Checking GitHub Releases…").to_string(),
                p.fg,
                tr(lang, "Contacting api.github.com over HTTPS.").to_string(),
            ),
            Status::UpToDate => (
                tr(lang, "Nyades Pulse is up to date").to_string(),
                p.ok,
                crate::i18n::latest_version_detail(lang, VERSION),
            ),
            Status::Available(o) => {
                let mb = o.size as f64 / 1_048_576.0;
                let short_sha = o.sha256.get(..12).unwrap_or(&o.sha256);
                (
                    crate::i18n::update_available_headline(lang, &o.version),
                    p.accent,
                    format!("Windows x64 portable · {mb:.1} MB · SHA-256 {short_sha}…"),
                )
            }
            Status::Installing { version, detail } => (
                format!("{} v{version}", tr(lang, "Installing…")),
                p.accent,
                detail.clone(),
            ),
            Status::Restarting { version } => (
                format!("v{version}…"),
                p.ok,
                tr(lang, "Saving settings and handing off to the verified update helper.").to_string(),
            ),
            Status::Error { message, offer } => (
                tr(
                    lang,
                    if offer.is_some() {
                        "Could not install update"
                    } else {
                        "Update check failed"
                    },
                )
                .to_string(),
                p.err,
                message.clone(),
            ),
        };

        cv.text(Font::Semibold, 15.5, x, menu.y + 66., head_col, &headline);

        // Word-wrap detail cleanly up to 3 lines so errors never clip.
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in detail.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && cv.measure(Font::Regular, 13.5, &cand) > w {
                lines.push(std::mem::take(&mut cur));
                cur.push_str(word);
                if lines.len() == 2 {
                    break;
                }
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() && lines.len() < 3 {
            lines.push(cur);
        }
        for (idx, line) in lines.iter().enumerate() {
            cv.text_clip(
                Font::Regular,
                13.5,
                Rect::new(x, menu.y + 94. + idx as f32 * 21., w, 20.),
                p.muted,
                line,
                false,
            );
        }

        let busy = self.updater.busy();
        let offer = self.updater.available().cloned();
        let btn_y = menu.y + 174.;
        if let Some(offer) = offer {
            let install_label = crate::i18n::install_and_restart(lang, &offer.version);
            if !busy
                && draw_btn(
                    cv,
                    p,
                    Rect::new(x, btn_y, 244., 40.),
                    &install_label,
                    true,
                    false,
                    inp,
                )
            {
                return UiAction::InstallUpdate(offer.version);
            }
            if !busy
                && draw_btn(
                    cv,
                    p,
                    Rect::new(x + 256., btn_y, w - 256., 40.),
                    tr(lang, "Check again"),
                    false,
                    false,
                    inp,
                )
            {
                return UiAction::CheckUpdates;
            }
        } else {
            let lbl = tr(lang, if busy { "Working…" } else { "Check for updates" });
            if draw_btn(
                cv,
                p,
                Rect::new(x, btn_y, 212., 40.),
                lbl,
                !busy,
                false,
                inp,
            ) && !busy
            {
                return UiAction::CheckUpdates;
            }
        }

        cv.fill(Rect::new(x, menu.y + 234., w, 1.), p.line, 255);
        cv.text_clip(
            Font::Regular,
            12.,
            Rect::new(x, menu.y + 244., w, 22.),
            p.muted,
            tr(lang, "Verified by GitHub SHA-256 digest · atomic swap with rollback."),
            false,
        );

        let gh_r = Rect::new(x, menu.y + 278., 208., 36.);
        let rel_r = Rect::new(x + 220., menu.y + 278., w - 220., 36.);
        if draw_btn(cv, p, gh_r, tr(lang, "GitHub repository ↗"), false, false, inp) {
            self.overlay = Overlay::None;
            return UiAction::OpenGitHub;
        }
        if draw_btn(cv, p, rel_r, tr(lang, "Releases page ↗"), false, false, inp) {
            self.overlay = Overlay::None;
            return UiAction::OpenReleases;
        }
        UiAction::None
    }
}
