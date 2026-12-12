//! A single navigation surface around the production page controllers.
//! Coordinates in existing forms stay page-local. The navigation rail owns
//! the negative X range; a single transform applies to paint and input.
use super::*;
use Font::{Regular as R, Semibold as B};

pub(super) const PLOT: Rect = Rect::new(54., 230., 863., 212.);
const NAV_Y: [f32; 10] = [100., 145., 190., 235., 350., 395., 440., 485., 538., 583.];
const NAMES: [&str; 10] = [
    "Pulse",
    "Touch alerts",
    "OSC rules",
    "VRChat output",
    "Connection",
    "Notifications",
    "Health & alarms",
    "Audio & apps",
    "Screen Studio",
    "Watch faces",
];
const TITLES: [&str; 10] = [
    "Heart rate",
    "Touch alerts",
    "OSC rules",
    "VRChat",
    "Your watch",
    "Notifications",
    "Health & alarms",
    "Audio & apps",
    "Screen Studio",
    "Watch faces",
];
const HINTS: [&str; 10] = [
    "",
    "",
    "",
    "",
    "Manage the connection and troubleshoot pairing.",
    "Messages, weather and controls for your PC.",
    "Your activity, heart rate monitoring and alarms.",
    "Manage music, applications, PC audio and your Huawei ID.",
    "Design a photo or video background and set its layout.",
    "Organize gallery slots and installed watch faces.",
];
const fn left(x: f32) -> f32 {
    x - RAIL
}
fn index(page: Page) -> usize {
    PAGES.iter().position(|v| *v == page).unwrap_or(0)
}
pub(super) fn center_y(page: Page) -> f32 {
    NAV_Y[index(page)]
}
fn item(i: usize) -> Rect {
    Rect::new(left(25.), NAV_Y[i] - 20., 198., 40.)
}
fn label(cv: &mut Canvas, r: Rect, p: Paint, s: &str, inp: InputState) -> bool {
    cv.register(r);
    let hover = r.contains(inp.mx, inp.my);
    if hover {
        cv.rounded(r, r.h / 2., p.fg, if inp.down { 36 } else { 16 });
    }
    cv.text_clip(B, 14., r, p.fg, s, true);
    hover && inp.clicked
}
fn sy(history: &[(u16, u16)]) -> (u16, u16) {
    let (a, b) = history
        .iter()
        .flat_map(|&(a, b)| [a, b])
        .filter(|v| *v > 0)
        .fold((u16::MAX, 0u16), |(a, b), v| (a.min(v), b.max(v)));
    if b == 0 {
        return (0, 25);
    }
    let low = a.saturating_sub(3) / 5 * 5;
    let step = ((b.saturating_sub(low) + 1).div_ceil(20) * 5).max(5);
    (low, step)
}
fn line_y(value: u16, low: u16, step: u16) -> f32 {
    435. - 196. * f32::from(value.saturating_sub(low).min(4 * step)) / f32::from(step * 4)
}
fn sample_x(i: usize, n: usize) -> f32 {
    PLOT.x + PLOT.w * (i as f32 / (n.saturating_sub(1)).max(1) as f32)
}
fn theme_ink(bg: u32) -> u32 {
    if theme::is_dark(bg) {
        0xf7f7fa
    } else {
        0x19191e
    }
}
// Shape-preserving cubic: every sample is retained, no overshoot between readings.
fn curve(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut res = Vec::with_capacity(pts.len() * 5);
    let tangent = |i: usize| {
        if i == 0 {
            return pts[1].1 - pts[0].1;
        }
        if i + 1 == pts.len() {
            return pts[i].1 - pts[i - 1].1;
        }
        let l = pts[i].1 - pts[i - 1].1;
        let r = pts[i + 1].1 - pts[i].1;
        if l * r > 0. { 2. * l * r / (l + r) } else { 0. }
    };
    for (i, p) in pts.windows(2).enumerate() {
        let (m0, m1) = (tangent(i), tangent(i + 1));
        for n in 0..5 {
            let u = n as f32 / 5.;
            let a = u * u * (3. - 2. * u);
            res.push((
                p[0].0 + (p[1].0 - p[0].0) * u,
                p[0].1 + (p[1].1 - p[0].1) * a + u * (1. - u) * ((1. - u) * m0 - u * m1),
            ));
        }
    }
    res.push(pts[pts.len() - 1]);
    res
}
fn underlay(cv: &mut Canvas, p: Paint, snap: &AppSnapshot, home: bool) {
    let points = &snap.hr.history;
    if points.len() < 2 || !snap.hr.live || snap.watch.link.connected().is_none() {
        return;
    }
    let (low, step) = sy(points);
    let mut trace = Vec::with_capacity(points.len() + 32);
    let mut avg = Vec::with_capacity(points.len());
    // The small trend in the cutout is a compressed view of the same readings,
    // not a fabricated wallpaper. A separate chart starts at its labelled axis.
    let n = points.len().min(35);
    for (i, &(b, _)) in points[points.len() - n..].iter().enumerate() {
        if b > 0 {
            trace.push((
                left(250. * i as f32 / (n - 1) as f32),
                284. + (line_y(b, low, step) - 337.) * 0.38,
            ));
        }
    }
    let mini = curve(&trace);
    cv.polyline(&mini, 9., theme::blend(p.bg, p.accent, 0.12), false);
    cv.polyline(&mini, 2.7, p.accent, false);
    for i in 235..252 {
        cv.fill(
            Rect::new(left(i as f32), 244., 1., 92.),
            p.bg,
            ((i - 235) * 15) as u8,
        );
    }
    if !home {
        return;
    }
    trace.clear();
    for i in 0..5 {
        let y = 435. - i as f32 * 49.;
        cv.polyline(
            &[(PLOT.x, y), (PLOT.x + PLOT.w, y)],
            0.8,
            theme::blend(p.bg, p.fg, 0.16),
            true,
        );
    }
    for (i, &(b, v)) in points.iter().enumerate() {
        let x = sample_x(i, points.len());
        if b > 0 {
            trace.push((x, line_y(b, low, step)));
        }
        if v > 0 {
            avg.push((x, line_y(v, low, step)));
        }
    }
    let trace = curve(&trace);
    // A continuous area under the trace, rasterized horizontally, avoids thin
    // seams at fractional DPI and keeps readings at their original coordinates.
    cv.chart_area(&trace, 435., p.accent);
    cv.polyline(&curve(&avg), 2., p.secondary, true);
    cv.polyline(&trace, 3.35, p.accent, false);
    if let Some(&(x, y)) = trace.last() {
        cv.dot(x, y, 7., p.bg);
        cv.dot(x, y, 5., p.accent);
    }
}
impl UiState {
    pub(super) fn prioritize(&self, cv: &mut Canvas) {
        let priority = |r: &Rect| {
            if *r == item(0) || *r == item(1) || *r == item(2) {
                return 0;
            }
            if r.x < 0. {
                return 4;
            }
            if self.page == Page::Contacts && (r.y - 506.).abs() < 1. {
                return 1;
            }
            if self.page == Page::Rules && r.y > 520. && r.x >= 300. && r.x < 570. {
                return 1;
            }
            2
        };
        cv.controls.sort_by_key(priority);
    }
    pub(super) fn workspace(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        w: f32,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> (UiAction, Rect) {
        let page = self.page;
        let i = index(page);
        let y = NAV_Y[i];
        let dt = inp
            .now
            .saturating_duration_since(self.lens_at)
            .as_secs_f32();
        self.lens_at = inp.now;
        self.lens_pos = if p.still
            || !cv.window_active
            || self.focus.by_keyboard
            || self.lens_pos < 0.
            || (self.lens_pos - y).abs() < 0.45
        {
            y
        } else {
            self.lens_pos + (y - self.lens_pos) * (1. - (-39. * dt.clamp(0.003, 0.024)).exp())
        };
        let (wpx, hpx) = cv.size();
        let scale = wpx as f32 / OUTER_W;
        let mut act = UiAction::None;
        let live = page == Page::Pulse
            && self.overlay == Overlay::None
            && snap.hr.live
            && snap.watch.link.connected().is_some()
            && snap.hr.history.len() > 1;
        if live {
            cv.register(PLOT);
            let records = &snap.hr.history;
            let n = records.len();
            if !self.inspected.is_empty() && !records.starts_with(&self.inspected) {
                self.pin_index = None;
                self.read_index = None;
                self.inspected.clear();
            }
            if self.focus.focused(PLOT) {
                let cur = self.pin_index.or(self.read_index).unwrap_or(n - 1);
                let idx = cur
                    .saturating_add_signed(self.focus.nudge as isize)
                    .min(n - 1);
                self.read_index = Some(idx);
                if inp.clicked {
                    self.pin_index = if self.pin_index.is_some() {
                        None
                    } else {
                        Some(idx)
                    };
                } else if self.pin_index.is_some() {
                    self.pin_index = Some(idx);
                }
            } else {
                let at = PLOT.contains(inp.mx, inp.my).then(|| {
                    (((inp.mx - PLOT.x) / PLOT.w).clamp(0., 1.) * (n - 1) as f32).round() as usize
                });
                if inp.clicked
                    && let Some(k) = at
                {
                    self.pin_index = if self.pin_index == Some(k) {
                        None
                    } else {
                        Some(k)
                    };
                }
                self.read_index = self.pin_index.filter(|k| *k < n).or(at);
            }
            if self.pin_index.is_some() {
                self.inspected.clone_from(records);
            } else {
                self.inspected.clear();
            }
        } else {
            self.read_index = None;
            if !snap.hr.live || page != Page::Pulse {
                self.pin_index = None;
                self.inspected.clear();
            }
        }
        let lens = self
            .read_index
            .or_else(|| live.then(|| snap.hr.history.len() - 1));
        let (lx, ly, rad) = lens
            .and_then(|k| snap.hr.history.get(k).map(|p| (k, p.0)))
            .map_or((0., 0., 0.), |(k, b)| {
                let (lo, s) = sy(&snap.hr.history);
                (
                    RAIL + sample_x(k, snap.hr.history.len()),
                    line_y(b, lo, s),
                    if p.still || p.solid {
                        0.
                    } else if self.read_index.is_some() {
                        33.
                    } else {
                        23.
                    },
                )
            });
        let ch = |n: u32| ((p.accent >> n) & 255) as f32 / 255.;
        let over = cv.window_active
            && !p.still
            && inp.mx < 0.
            && inp.mx >= -RAIL
            && inp.my >= 0.
            && self.overlay == Overlay::None;
        cv.glass = [
            wpx as f32,
            hpx as f32,
            scale,
            if theme::is_dark(p.bg) { 1. } else { 0. },
            if p.solid {
                1.
            } else {
                (self.settings.theme.background_opacity as f32 / 100.).min(0.998)
            },
            if cv.window_active { 1. } else { 0. },
            self.lens_pos,
            if over {
                if inp.down { 1. } else { 0.64 }
            } else {
                0.
            },
            ch(16),
            ch(8),
            ch(0),
            1.,
            lx,
            ly,
            rad,
            if self.pin_index.is_some() { 1. } else { 0. },
            1.,
            0.,
            0.,
            inp.my,
            inp.mx + RAIL,
            0.,
            0.,
            0.,
        ];
        underlay(cv, p, snap, page == Page::Pulse);
        std::mem::swap(&mut cv.content, &mut cv.pixels);
        cv.pixels.resize(wpx * hpx, 0);
        cv.pixels.fill(0);
        let ink = theme_ink(p.bg);
        liquid::glyph(cv, Page::Pulse, left(41.), 39., p.accent);
        cv.text(B, 18., left(69.), 39., ink, "Nyades Pulse");
        for (k, target) in PAGES.iter().copied().enumerate() {
            let r = item(k);
            let hover = r.contains(inp.mx, inp.my);
            let active = k == i;
            cv.register(r);
            if hover {
                cv.rounded(r, 20., ink, if inp.down { 30 } else { 15 });
            }
            if target == Page::Output {
                let x = left(49.);
                let y = NAV_Y[k];
                cv.polyline(
                    &[(x - 7., y), (x + 8., y), (x + 2., y - 6.)],
                    1.7,
                    ink,
                    false,
                );
                cv.line(x + 8., y, x + 2., y + 6., 1.7, ink);
            } else {
                liquid::glyph(
                    cv,
                    target,
                    left(41.),
                    NAV_Y[k] - 9.,
                    if active { p.accent } else { ink },
                );
            }
            cv.text(
                if active { B } else { R },
                15.5,
                left(74.),
                NAV_Y[k] - 8.,
                ink,
                NAMES[k],
            );
            if active {
                cv.dot(left(207.), NAV_Y[k], 3., ink);
            }
            if hover && inp.clicked && target != page {
                self.commit_edit();
                if self.active_edit.is_none() {
                    self.go(target);
                }
            }
        }
        let state = if snap.watch.link.connected().is_some() {
            if cfg!(feature = "study") {
                "Demo watch"
            } else {
                "Connected"
            }
        } else if self.connection.phase.busy() {
            "Connecting"
        } else {
            "Offline"
        };
        cv.fill(Rect::new(left(35.), 618., 176., 1.), ink, 35);
        cv.dot(
            left(45.),
            648.,
            4.,
            if snap.watch.link.connected().is_some() {
                p.ok
            } else {
                ink
            },
        );
        cv.text(B, 14., left(61.), 640., ink, state);
        cv.text(B, 30., 31., 24., ink, TITLES[i]);
        if page == Page::Rules {
            cv.text(
                R,
                14.5,
                33.,
                80.,
                ink,
                "Choose a signal, set a condition and test its output before switching on.",
            );
        }
        if page == Page::Output {
            cv.text(
                R,
                14.5,
                33.,
                80.,
                ink,
                "Built-in heart rate channels and chatbox. These run separately from rules.",
            );
        }
        if !HINTS[i].is_empty() {
            cv.text(R, 14.5, 33., 80., ink, HINTS[i]);
        }
        let start = cv.controls.len();
        let theme = Rect::new(w - 232., 22., 122., 36.);
        let tools = Rect::new(w - 326., 22., 89., 36.);
        let close = Rect::new(w - 53., 22., 36., 36.);
        let min = Rect::new(w - 94., 22., 36., 36.);
        #[cfg(feature = "study")]
        {
            let badge = Rect::new(335., 21., 285., 39.);
            cv.rounded(badge, 19., p.raised, 255);
            if label(cv, badge, p, "Simulation  ·  Change watch state", inp) {
                act = UiAction::StudyCycle;
            }
        }
        if label(cv, theme, p, "Appearance", inp) {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::ThemeMenu;
            }
        }
        if label(cv, tools, p, "Options", inp) {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::Tools;
            }
        }
        for r in [min, close] {
            cv.register(r);
            let hover = r.contains(inp.mx, inp.my);
            let x = r.x + 18.;
            if hover {
                cv.rounded(r, 18., p.fg, 24);
            }
            if r == close {
                cv.line(x - 5., 35., x + 5., 45., 1.6, ink);
                cv.line(x - 5., 45., x + 5., 35., 1.6, ink);
            } else {
                cv.line(x - 5., 40., x + 5., 40., 1.6, ink);
            }
            if hover && inp.clicked {
                act = if r == close {
                    UiAction::Hide
                } else {
                    UiAction::Minimize
                };
            }
        }
        self.header_controls = cv.controls.split_off(start);
        if inp.pressed
            && inp.my >= 0.
            && inp.my < 70.
            && !self
                .header_controls
                .iter()
                .any(|r| r.contains(inp.mx, inp.my))
        {
            act = UiAction::DragWindow;
        }
        (act, theme)
    }

    pub(super) fn overview(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        snap: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        let hr = &snap.hr;
        let ink = theme_ink(p.bg);
        let left = 50.;
        let selected = self
            .read_index
            .and_then(|i| hr.history.get(i).map(|v| (i, v.0)));
        let caption = selected.map_or_else(
            || "Current pulse".to_owned(),
            |(k, _)| format!("Reading {} of {}", k + 1, hr.history.len()),
        );
        let val = selected.map_or(hr.bpm, |(_, b)| b).to_string();
        cv.text(B, 14., left, 99., ink, &caption);
        cv.text(B, 79., left - 3., 120., ink, &val);
        cv.text(
            B,
            20.,
            left + cv.measure(B, 79., &val) + 10.,
            172.,
            p.accent,
            "BPM",
        );
        let bat = snap
            .watch
            .link
            .connected()
            .and_then(|c| c.battery)
            .map_or_else(
                || "Watch details".to_string(),
                |b| format!("Watch D3  ·  {b}% battery   ›"),
            );
        if label(cv, Rect::new(704., 100., 228., 41.), p, &bat, inp) {
            self.go(Page::Device);
        }
        if hr.history.len() > 1 {
            let (low, step) = sy(&hr.history);
            for j in 0..5 {
                let n = low + j * step;
                cv.text(R, 12., 21., line_y(n, low, step) - 6., ink, &n.to_string());
            }
            if let Some((i, b)) = selected {
                let (x, y) = (sample_x(i, hr.history.len()), line_y(b, low, step));
                if p.still || p.solid {
                    cv.line(x, 230., x, 437., 1., ink);
                }
                cv.dot(x, y, 5., p.bg);
                cv.dot(x, y, 3.5, p.accent);
            }
            cv.line(left, 465., left + 24., 465., 3., p.accent);
            cv.text(R, 14., left + 35., 458., ink, "Pulse");
            cv.polyline(&[(166., 465.), (191., 465.)], 2., p.secondary, true);
            cv.text(R, 14., 202., 458., ink, "Rolling average");
            let hint = if self.pin_index.is_some() {
                "Esc to unpin"
            } else if self.focus.focused(PLOT) {
                "Arrow keys to browse   ·   Enter to pin"
            } else {
                "Select a reading to inspect it"
            };
            cv.text(R, 14., 917. - cv.measure(R, 14., hint), 458., ink, hint);
        } else {
            cv.text(
                R,
                17.,
                left,
                332.,
                ink,
                "Waiting for a second reading to plot the chart.",
            );
        }
        cv.fill(Rect::new(left, 510., 868., 1.), ink, 32);
        let range = if hr.min_bpm > 0 {
            format!("{}–{} bpm", hr.min_bpm, hr.max_bpm)
        } else {
            "—".to_string()
        };
        let hrv = hr
            .hrv_ms
            .map_or_else(|| "—".into(), |v| format!("{v:.0} ms"));
        let spo2 = snap
            .watch
            .link
            .connected()
            .and_then(|c| c.spo2)
            .map_or_else(|| "—".into(), |v| format!("{v}%"));
        for (i, (key, value)) in [
            ("Rolling average", format!("{} bpm", hr.avg_bpm)),
            ("Session range", range),
            ("HRV", hrv),
            ("Blood oxygen", spo2),
        ]
        .iter()
        .enumerate()
        {
            let x = left + i as f32 * 226.;
            cv.text(R, 14., x, 545., ink, key);
            cv.text(B, 25., x, 573., ink, value);
        }
        UiAction::None
    }
}
#[cfg(all(test, feature = "study"))]
mod tests {
    use super::*;
    fn render(
        ui: &mut UiState,
        cv: &mut Canvas,
        scale: f32,
        s: &AppSnapshot,
        inp: InputState,
    ) -> UiAction {
        cv.begin(
            (OUTER_W * scale) as u32,
            (LOGICAL_H * scale) as u32,
            scale,
            ui.settings.theme.palette()[0],
        );
        cv.start_workspace(true);
        ui.sync(s);
        ui.render_and_update(cv, s, inp)
    }
    fn neutral() -> InputState {
        InputState {
            mx: -311.,
            my: -22.,
            pressed: false,
            down: false,
            clicked: false,
            wheel: 0.,
            now: Instant::now(),
        }
    }
    #[test]
    fn alarm_draft_survives_old_snapshot_until_matching_ack() {
        let mut snap = crate::study::Study::new(Default::default()).snapshot();
        let mut u = UiState::new(Default::default(), false);
        u.page = Page::Health;
        let mut cv = Canvas::new().unwrap();
        render(&mut u, &mut cv, 1., &snap, neutral());
        let click = |u: &mut UiState, cv: &mut Canvas, x: f32, y: f32| {
            let tap = InputState {
                mx: x,
                my: y,
                ..neutral()
            };
            render(
                u,
                cv,
                1.,
                &snap,
                InputState {
                    pressed: true,
                    down: true,
                    ..tap
                },
            );
            render(
                u,
                cv,
                1.,
                &snap,
                InputState {
                    clicked: true,
                    ..tap
                },
            )
        };
        let initial = u.alarms_local[0].enabled;
        let _ = click(&mut u, &mut cv, 550., 275.);
        assert_ne!(u.alarms_local[0].enabled, initial);
        let draft = u.alarms_local.clone();
        let act = click(&mut u, &mut cv, 895., 227.);
        assert!(matches!(act, UiAction::Watch(WatchCmd::SaveAlarms(_))));
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.alarms_local, draft);
        if let LinkState::Connected(ref mut w) = snap.watch.link {
            w.alarms = draft.clone();
        }
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.alarms_local, draft);
        assert!(!u.alarms_dirty);
    }
    #[test]
    fn keyboard_scroll_follows_visible_sidebar_order() {
        let mut u = UiState::new(Default::default(), false);
        u.page = Page::Health;
        let _ = u.on_key(Key::NextPage, None);
        assert_eq!(u.page, Page::Media);
        for row in NAV_Y.windows(2) {
            assert!(row[0] < row[1]);
        }
    }
    #[test]
    fn all_pages_keep_production_routes() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        for scale in [1., 1.25, 1.5] {
            let mut u = UiState::new(Default::default(), false);
            for (i, page) in PAGES.into_iter().enumerate() {
                let tap = InputState {
                    mx: left(109.),
                    my: NAV_Y[i],
                    ..neutral()
                };
                for curr in [
                    neutral(),
                    InputState {
                        pressed: true,
                        down: true,
                        ..tap
                    },
                    InputState {
                        clicked: true,
                        ..tap
                    },
                    neutral(),
                ] {
                    assert!(matches!(
                        render(&mut u, &mut cv, scale, &snap, curr),
                        UiAction::None
                    ));
                }
                assert_eq!(u.page, page, "scale={scale}");
            }
            for page in PAGES {
                let _ = u.on_key(Key::NextPage, None);
                assert_eq!(u.page, page);
            }
        }
    }
    #[test]
    fn chart_keyboard_and_pins() {
        let mut snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        let mut u = UiState::new(Default::default(), false);
        render(&mut u, &mut cv, 1., &snap, neutral());
        for _ in 0..15 {
            let _ = u.on_key(Key::Tab, None);
            render(&mut u, &mut cv, 1., &snap, neutral());
            if u.focus.focused(PLOT) {
                break;
            }
        }
        assert!(u.focus.focused(PLOT));
        let n = snap.hr.history.len();
        let _ = u.on_key(Key::Left, None);
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.read_index, Some(n - 2));
        let _ = u.on_key(Key::Enter, None);
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.pin_index, Some(n - 2));
        assert!(matches!(u.on_key(Key::Escape, None), UiAction::None));
        assert_eq!(u.pin_index, None);
        let _ = u.on_key(Key::Enter, None);
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert!(u.pin_index.is_some());
        snap.hr.history.remove(0);
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.pin_index, None);
    }
    #[test]
    fn geometric_controls() {
        let n = 1.5f64;
        let theta = (30f64.to_radians().sin() / n).asin().to_degrees();
        assert!((theta - 19.47122).abs() < 0.0001);
        assert!((((1. - n) / (1. + n)).powi(2) - 0.04).abs() < 1e-10);
        assert!(((1. / n).asin().to_degrees() - 41.810315).abs() < 0.0001);
        let mut prev = 0.;
        let mut peak = 0f64;
        for i in 1..=1000 {
            let t = i as f64 / 1000.;
            let slope = 2.64 * t * (1. - t);
            let incidence = slope.atan();
            let refracted = incidence - (incidence.sin() / n).asin();
            let exit = (n * refracted.sin()).asin();
            let dy = (0.2 + 0.44 * t * t * (3. - 2. * t)) * refracted.tan() + 0.2 * exit.tan();
            assert!(t + dy > prev);
            prev = t + dy;
            peak = peak.max(dy);
        }
        assert!((peak * 16. - 2.57124).abs() < 0.0001);
    }
}
