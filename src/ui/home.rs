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
        let (label, next) = match self.page {
            Page::Output => ("VRChat output", None),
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
        let live = enabled && !wrist_pause && snap.hr.live && snap.hr.bpm > 0;
        if self.expanded && live && snap.watch.link.connected().is_some()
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
            let phase = self.connection.phase;
            watch_mark(cv, p, mid, 264.);
            if self.connection.cancelling {
                center(cv, Font::Semibold, 32., 357., title, "Cancelling…");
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
            center(cv, Font::Semibold, 32., 357., title, phase.screen_title());
            center(cv, Font::Regular, 16., 406., detail, phase.screen_tip());
            if draw_btn(
                cv,
                p,
                Rect::new(mid - 100., 446., 200., 46.),
                phase.primary(),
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
                        "No prompt on your watch?"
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
                    "I added my watch",
                    inp,
                ) {
                    return UiAction::Watch(WatchCmd::Connect);
                }
            } else if phase == connection::Phase::RadioError && !cfg!(feature = "study") {
                if text_action(
                    cv,
                    p,
                    Rect::new(mid - 190., 499., 180., 37.),
                    "Repair Bluetooth",
                    inp,
                ) {
                    return UiAction::Watch(WatchCmd::RepairBluetooth);
                }
                if text_action(
                    cv,
                    p,
                    Rect::new(mid + 10., 499., 180., 37.),
                    "Connection details",
                    inp,
                ) {
                    self.go(Page::Device);
                }
            } else if phase != connection::Phase::Idle
                && text_action(
                    cv,
                    p,
                    Rect::new(mid - 114., 499., 228., 37.),
                    "Connection details",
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
                "View watch details",
                inp,
            ) {
                self.go(Page::Device);
            }
            return UiAction::None;
        }
        let x = 72.;
        if let Some(age) = snap.hr.age_seconds {
            cv.text(Font::Regular, 13., 298., 133., p.muted, &format!("Received {age}s ago"));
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
            "Watch details",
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
                "The graph starts with the next reading.",
            );
        }
        let stats = [
            (
                "30 s average",
                (snap.hr.avg_bpm > 0).then(|| format!("{} bpm", snap.hr.avg_bpm)),
            ),
            (
                "Range",
                (snap.hr.min_bpm > 0)
                    .then(|| format!("{}–{} bpm", snap.hr.min_bpm, snap.hr.max_bpm)),
            ),
            ("HRV", snap.hr.hrv_ms.map(|v| format!("{v:.0} ms"))),
            ("Blood oxygen", cw.spo2.map(|v| format!("{v}%"))),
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

    pub(super) fn device(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: Rect,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        cv.rounded(w, 24., p.panel, 255);
        let x = w.x + 40.;
        let y = w.y + 35.;
        let cw = snap.watch.link.connected();
        let reason = if cfg!(feature = "study") {
            "In-memory demo. No Bluetooth requests, pairing or vibration."
        } else {
            snap.watch.link.status_text()
        };
        let phase = self.connection.phase;
        cv.text(
            Font::Semibold,
            27.,
            x,
            y,
            p.fg,
            if self.connection.cancelling {
                "Cancelling…"
            } else {
                phase.screen_title()
            },
        );
        let help = if self.connection.cancelling {
            "Your saved pairing won’t be removed."
        } else {
            phase.screen_tip()
        };
        cv.text(Font::Regular, 16., x, y + 53., p.muted, help);
        if !self.connection.cancelling {
            if let Some(device) = cw {
                for (i, (label, action)) in [
                    ("Reconnect", UiAction::Watch(WatchCmd::Connect)),
                    ("Sync time", UiAction::Watch(WatchCmd::SyncTime)),
                    (
                        if device.finding {
                            "Stop ring"
                        } else {
                            "Find watch"
                        },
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
                        Rect::new(x + i as f32 * 164., y + 99., 151., 41.),
                        label,
                        false,
                        i == 4,
                        inp,
                    ) {
                        return action;
                    }
                }
            } else {
                if draw_btn(
                    cv,
                    p,
                    Rect::new(x, y + 99., 203., 43.),
                    phase.primary(),
                    true,
                    false,
                    inp,
                ) {
                    if !phase.busy() {
                        self.go(Page::Pulse);
                    }
                    return self.connection_primary();
                }
                if phase.busy() {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 219., y + 99., 239., 43.),
                        if cfg!(feature = "study") {
                            "How does this demo work?"
                        } else {
                            "No prompt on your watch?"
                        },
                        false,
                        false,
                        inp,
                    ) {
                        self.connection.help = true;
                        self.go(Page::Pulse);
                    }
                } else if phase == connection::Phase::Missing {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 219., y + 99., 176., 43.),
                        "I added my watch",
                        false,
                        false,
                        inp,
                    ) {
                        self.go(Page::Pulse);
                        return UiAction::Watch(WatchCmd::Connect);
                    }
                } else if matches!(phase, connection::Phase::Idle | connection::Phase::RadioError) {
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 219., y + 99., 176., 43.),
                        "Pair watch",
                        false,
                        false,
                        inp,
                    ) {
                        self.go(Page::Pulse);
                        return UiAction::Watch(WatchCmd::PairWatch);
                    }
                    if draw_btn(
                        cv,
                        p,
                        Rect::new(x + 411., y + 99., 188., 43.),
                        "Repair Bluetooth",
                        false,
                        false,
                        inp,
                    ) {
                        self.go(Page::Pulse);
                        return UiAction::Watch(WatchCmd::RepairBluetooth);
                    }
                } else if phase == connection::Phase::WindowsError
                    && draw_btn(
                        cv,
                        p,
                        Rect::new(x + 219., y + 99., 188., 43.),
                        "Repair Bluetooth",
                        false,
                        false,
                        inp,
                    )
                {
                    self.go(Page::Pulse);
                    return UiAction::Watch(WatchCmd::RepairBluetooth);
                }
            }
        }
        cv.fill(Rect::new(x, y + 185., w.w - 80., 1.), p.line, 255);
        cv.text(Font::Semibold, 18., x, y + 211., p.fg, "Connection details");
        // Preserve the actual error, including the last WSA code, and wrap on
        // character boundaries. No tokens, personal identifiers or logs are read.
        let mut line = String::new();
        let mut ty = y + 250.;
        for ch in reason.chars() {
            if ch == '\n' || cv.measure(Font::Regular, 15., &line) >= w.w - 99. {
                cv.text(Font::Regular, 15., x, ty, p.muted, &line);
                ty += 23.;
                line.clear();
                if ty > y + 440. {
                    break;
                }
                if ch == '\n' {
                    continue;
                }
            }
            line.push(ch);
        }
        cv.text(Font::Regular, 15., x, ty, p.muted, &line);
        UiAction::None
    }

    pub(super) fn tools(&mut self, cv: &mut Canvas, p: Paint, inp: InputState) -> UiAction {
        let menu = Rect::new(486., 72., 328., 592.);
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
        #[cfg(feature="rust-glass-ui")]
        {cv.in_popup=true;cv.cut_ink(menu);}
        cv.rounded(menu, 21., p.panel, 255);
        cv.ring(menu, 21., 0.9, p.line);
        let x = menu.x + 11.;
        let width = menu.w - 22.;
        for (i, (page, label)) in [
            (Page::Device, "Watch connection"),
            (Page::Alerts, "Alerts & notifications"),
            (Page::Health, "Health & alarms"),
            (Page::Studio, "Screen Studio"),
            (Page::Faces, "Watch faces"),
            (Page::Media, "Audio & apps"),
            (Page::Output, "VRChat output & chatbox"),
            (Page::History, "History"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::new(x, menu.y + 11. + i as f32 * 43., width, 42.);
            cv.register(row);
            let hover = row.contains(inp.mx, inp.my);
            if hover || self.page == page {
                cv.rounded(row, 12., p.raised, 255);
            }
            liquid::glyph(
                cv,
                page,
                x + 12.,
                row.y + 12.,
                if self.page == page { p.accent } else { p.fg },
            );
            cv.text(Font::Semibold, 15., x + 43., row.y + 13., p.fg, label);
            cv.polyline(
                &[
                    (x + 282., row.y + 17.),
                    (x + 286., row.y + 21.),
                    (x + 282., row.y + 25.),
                ],
                1.3,
                p.muted,
                false,
            );
            if hover && inp.clicked {
                self.go(page);
                return UiAction::None;
            }
        }
        cv.fill(
            Rect::new(x + 12., menu.y + 365., width - 24., 1.),
            p.line,
            255,
        );
        if liquid::toggle(
            cv,
            p,
            Rect::new(x + 12., menu.y + 374., width - 24., 42.),
            if cfg!(feature = "study") {
                "Simulate startup"
            } else {
                "Start with Windows"
            },
            self.startup,
            inp,
        ) {
            return UiAction::ToggleStartup;
        }
        let upd_row = Rect::new(x, menu.y + 422., width, 39.);
        cv.register(upd_row);
        let upd_hover = upd_row.contains(inp.mx, inp.my);
        if upd_hover {
            cv.rounded(upd_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 12., upd_row.y + 11.5, p.fg, "Updates");
        let (upd_tag, upd_col) = match &self.updater.status {
            crate::updater::Status::Checking => ("Checking…".to_string(), p.muted),
            crate::updater::Status::UpToDate => (format!("v{} · Up to date", crate::updater::VERSION), p.ok),
            crate::updater::Status::Available(o) => (format!("v{} ready", o.version), p.accent),
            crate::updater::Status::Installing { .. } | crate::updater::Status::Restarting { .. } => {
                ("Installing…".to_string(), p.accent)
            }
            crate::updater::Status::Error { offer: Some(o), .. } => {
                (format!("v{} ready", o.version), p.accent)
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
                (x + 286., upd_row.y + 15.5),
                (x + 290., upd_row.y + 19.5),
                (x + 286., upd_row.y + 23.5),
            ],
            1.3,
            p.muted,
            false,
        );
        if upd_hover && inp.clicked {
            self.overlay = Overlay::Updates;
            return UiAction::None;
        }
        let gh_row = Rect::new(x, menu.y + 463., width, 39.);
        cv.register(gh_row);
        let gh_hover = gh_row.contains(inp.mx, inp.my);
        if gh_hover {
            cv.rounded(gh_row, 12., p.raised, 255);
        }
        cv.text(Font::Semibold, 14., x + 12., gh_row.y + 11.5, p.fg, "GitHub");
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
        for (i, (label, action)) in [
            (
                if cfg!(feature = "study") {
                    "Data · kept in memory"
                } else {
                    "Open data folder"
                },
                UiAction::OpenFolder,
            ),
            (
                if cfg!(feature = "study") {
                    "Quit simulation"
                } else {
                    "Quit Pulse"
                },
                UiAction::Quit,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let item = Rect::new(x, menu.y + 504. + 41. * i as f32, width, 39.);
            cv.register(item);
            let hover = item.contains(inp.mx, inp.my);
            if hover {
                cv.rounded(item, 12., p.raised, 255);
            }
            cv.text(
                Font::Semibold,
                14.,
                x + 12.,
                item.y + 11.5,
                if i == 0 { p.fg } else { p.err },
                label,
            );
            if hover && inp.clicked {
                self.overlay = Overlay::None;
                return action;
            }
        }
        UiAction::None
    }

    pub(super) fn updates_sheet(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        inp: InputState,
    ) -> UiAction {
        use crate::updater::{ASSET, Status, VERSION};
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
        cv.text(Font::Semibold, 18., x, menu.y + 20., p.fg, "Updates");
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
                "Check for stable updates".to_string(),
                p.fg,
                format!("Checks the latest published GitHub Release for {ASSET}."),
            ),
            Status::Checking => (
                "Checking GitHub Releases…".to_string(),
                p.fg,
                "Contacting api.github.com over HTTPS.".to_string(),
            ),
            Status::UpToDate => (
                "Nyades Pulse is up to date".to_string(),
                p.ok,
                format!("You are running the latest stable release (v{VERSION})."),
            ),
            Status::Available(o) => {
                let mb = o.size as f64 / 1_048_576.0;
                let short_sha = o.sha256.get(..12).unwrap_or(&o.sha256);
                (
                    format!("Nyades Pulse v{} is available", o.version),
                    p.accent,
                    format!("Windows x64 portable · {mb:.1} MB · SHA-256 {short_sha}…"),
                )
            }
            Status::Installing { version, detail } => (
                format!("Installing v{version}…"),
                p.accent,
                detail.clone(),
            ),
            Status::Restarting { version } => (
                format!("Restarting into v{version}…"),
                p.ok,
                "Saving settings and handing off to the verified update helper.".to_string(),
            ),
            Status::Error { message, offer } => (
                if offer.is_some() {
                    "Could not install update".to_string()
                } else {
                    "Update check failed".to_string()
                },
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
            let install_label = format!("Install v{} & restart", offer.version);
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
                    "Check again",
                    false,
                    false,
                    inp,
                )
            {
                return UiAction::CheckUpdates;
            }
        } else {
            let lbl = if busy {
                "Working…"
            } else {
                "Check for updates"
            };
            if draw_btn(
                cv,
                p,
                Rect::new(x, btn_y, 196., 40.),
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
        cv.text(
            Font::Regular,
            12.,
            x,
            menu.y + 247.,
            p.muted,
            "Verified by GitHub SHA-256 digest · atomic swap with rollback.",
        );

        let gh_r = Rect::new(x, menu.y + 278., 208., 36.);
        let rel_r = Rect::new(x + 220., menu.y + 278., w - 220., 36.);
        if draw_btn(cv, p, gh_r, "GitHub repository ↗", false, false, inp) {
            self.overlay = Overlay::None;
            return UiAction::OpenGitHub;
        }
        if draw_btn(cv, p, rel_r, "Releases page ↗", false, false, inp) {
            self.overlay = Overlay::None;
            return UiAction::OpenReleases;
        }
        UiAction::None
    }
}
