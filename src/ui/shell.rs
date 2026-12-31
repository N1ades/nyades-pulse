//! A single navigation surface around the production page controllers.
//! Coordinates in existing forms stay page-local. The navigation rail owns
//! the negative X range; a single transform applies to paint and input.
use super::*;
use Font::{Regular as R, Semibold as B};

pub(super) const PLOT: Rect = Rect::new(3., 198., 888., 280.);
const NAV_Y: [f32; 11] = [105.,141.,177.,213.,294.,330.,366.,402.,438.,519.,555.];
const NAMES: [&str; 11] = [
    "Pulse",
    "Touch alerts",
    "OSC output",
    "History",
    "Connection",
    "Notifications",
    "Health & alarms",
    "Audio & apps",
    "Elbow tracker",
    "Screen Studio",
    "Watch faces",
];
const TITLES: [&str; 11] = [
    "Heart rate",
    "Touch alerts",
    "OSC output",
    "History",
    "Your watch",
    "Notifications",
    "Health & alarms",
    "Audio & apps",
    "Elbow tracker",
    "Screen Studio",
    "Watch faces",
];
const HINTS: [&str; 11] = [
    "",
    "",
    "",
    "",
    "Manage the connection and troubleshoot pairing.",
    "Messages, weather and controls for your PC.",
    "Your activity, heart rate monitoring and alarms.",
    "Manage music, applications and your Huawei ID.",
    "Virtual SteamVR tracker between your wrist and elbow for VRChat.",
    "Design a photo or video background and set its layout.",
    "Organize gallery slots and installed watch faces.",
];
const fn left(x: f32) -> f32 {
    x - RAIL
}
fn index(page: Page) -> usize {
    PAGES.iter().position(|v| *v == page).unwrap_or(0)
}
fn group(i: usize) -> usize {
    if i<4 {0} else if i<9 {1} else {2}
}
fn inset(idx: usize, fold: u8) -> f32 {
    (if idx>=1 && fold&1!=0 {144.} else {0.}) + (if idx>=2 && fold&2!=0 {180.}else{0.})
}
fn heading(i: usize, fold: u8) -> Rect {
    Rect::new(left(14.), [56.,245.,470.][i] - inset(i, fold), 212., 28.)
}
pub(super) fn expand(page: Page, fold: u8) -> u8 {
    fold & !(1 << group(index(page)))
}
pub(super) fn center_y(page: Page, fold: u8) -> f32 {
    let i = index(page);
    let sect = group(i);
    if fold & (1 << sect) != 0 {
        return heading(sect, fold).y + 14.;
    }
    NAV_Y[i] - inset(sect, fold)
}
fn item(i: usize, fold: u8) -> Rect {
    Rect::new(
        left(12.),
        NAV_Y[i] - inset(group(i), fold) - 16.5,
        216.,
        33.,
    )
}
fn label(cv: &mut Canvas, r: Rect, p: Paint, s: &str, inp: InputState) -> bool {
    cv.register(r);
    let hover = r.contains(inp.mx, inp.my);
    if hover {
        cv.rounded(r, r.h / 2., p.fg, if inp.down { 36 } else { 16 });
    }
    cv.text_clip(if hover {B}else{R}, 14., r, p.fg, s, true);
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
    470. - 264. * f32::from(value.saturating_sub(low).min(4 * step)) / f32::from(step * 4)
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
fn signal(p: Paint) -> u32 {
    // Measured heart rate has a semantic color distinct from interactive tint.
    if theme::is_dark(p.bg) {
        0xff617e
    } else {
        0xde244f
    }
}
fn extend(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    // Mirror just the graph (not dates, values, controls, or credentials).
    // Only the noninteractive leading gutter and panel get the extension.
    let mut t = Vec::with_capacity(2 * pts.len());
    let Some(&(x0, _)) = pts.first() else {
        return t;
    };
    let end = pts
        .iter()
        .position(|&(x, _)| 2. * x0 - x < -RAIL - 5.)
        .map_or(pts.len(), |i| i + 1);
    for &(x, y) in pts[..end].iter().skip(1).rev() {
        let mirrored = 2. * x0 - x;
        t.push((mirrored, y));
    }
    t.extend_from_slice(pts);
    t
}
fn underlay(cv: &mut Canvas, p: Paint, snap: &AppSnapshot, home: bool) {
    let points = &snap.hr.history;
    if !home || points.len() < 2 || !snap.hr.live || snap.watch.link.connected().is_none() {
        return;
    }
    let clear = !p.solid && cv.opacity() < 0.36;
    let (low, step) = sy(points);
    let mut trace = Vec::with_capacity(points.len());
    let mut avg = Vec::with_capacity(points.len());
    for i in 0..5 {
        let y = 470.0 - i as f32 * 66.0;
        cv.fill(Rect::new(0.0, y, 902.0, 1.0), p.fg, 25);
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
    let trace = curve(&if p.solid || clear { trace } else { extend(&trace) });
    let avg = curve(&if p.solid || clear { avg } else { extend(&avg) });
    if !clear {
        cv.chart_area(&trace, 470.0, signal(p));
    }
    cv.polyline(&avg, 1.9, p.accent, true);
    cv.polyline(&trace, 3.8, signal(p), false);
    if let Some(&(x, y)) = trace.last() {
        if !clear {
            cv.dot(x, y, 7.5, p.bg);
        }
        cv.dot(x, y, if clear { 3.0 } else { 5.25 }, signal(p));
    }
}
impl UiState {
    pub(super) fn prioritize(&self, cv: &mut Canvas) {
        let priority = |r: &Rect| {
            if *r == item(0, self.rail_folded)
                || *r == item(1, self.rail_folded)
                || *r == item(2, self.rail_folded)
            {
                return 0;
            }
            if r.x < 0. {
                return 4;
            }
            if self.page == Page::Contacts && (*r == touch::SIM || *r == touch::TEST) {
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
        let y = center_y(page, self.rail_folded);
        let dt = inp
            .now
            .saturating_duration_since(self.lens_at)
            .as_secs_f32();
        self.lens_at = inp.now;
        self.lens_pos = if p.still
            || !cv.window_active
            || self.focus.by_keyboard
            || self.lens_pos < 0.0
            || (self.lens_pos - y).abs() < 0.45
        {
            y
        } else {
            self.lens_pos + (y - self.lens_pos) * (1.0 - (-28.0 * dt.clamp(0.003, 0.024)).exp())
        };
        let (wpx, hpx) = cv.size();
        let scale = wpx as f32 / OUTER_W;
        let _ = (hpx, scale);
        let mut act = UiAction::None;
        // A state snapshot can precede the tracker reset by one frame.
        // Never paint stale samples over the pause message or hit targets.
        let show_live_plot = page == Page::Pulse
            && !self.interval.open && !self.archive_plot(snap)
            && self.settings.watch.live_hr
            && !snap.watch.link.connected().is_some_and(|w| w.live_wrist_paused);
        let live = show_live_plot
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
        let show_chart_in_ink = !p.solid && cv.opacity() < 0.36;
        if !show_chart_in_ink {
            underlay(cv, p, snap, show_live_plot);
        }
        cv.begin_ink(!p.solid);
        if show_chart_in_ink {
            underlay(cv, p, snap, show_live_plot);
        }

        // Apple Liquid Glass 2026 floating Sidebar + ActiveBlob navigation pill + Header Capsules
        // (Zero vertical left accent bars — pure curved glass optics).
        let sidebar_r = Rect::new(left(8.0), 8.0, RAIL - 14.0, LOGICAL_H - 16.0);
        let active_pill = Rect::new(left(14.0), self.lens_pos - 16.5, RAIL - 26.0, 33.0);
        let audio_cap = Rect::new(w - 406.0, 16.0, 86.0, 38.0);
        let action_cap = Rect::new(w - 314.0, 16.0, 204.0, 38.0);
        let win_cap = Rect::new(w - 97.0, 16.0, 83.0, 38.0);
        let row_ink = theme::blend(p.panel, p.fg, if theme::is_dark(p.bg) { 0.135 } else { 0.095 });

        if p.solid || cv.rg_fallback {
            cv.rounded_ink(sidebar_r, 18.0, p.lg.sidebar, 255);
            cv.ring_alpha(sidebar_r, 18.0, 1.0, p.line, 210);
            cv.rounded_ink(active_pill, 16.5, row_ink, 255);
            for cap in [audio_cap, action_cap, win_cap] {
                cv.rounded_ink(cap, 19.0, p.panel, 255);
                cv.ring_alpha(cap, 19.0, 1.0, p.line, 210);
            }
            if cv.rg_fallback {
                cv.text(B, 12.0, left(36.0), 575.0, p.muted, "Solid mode · GPU offline");
            }
        } else {
            cv.push_glass(
                sidebar_r,
                18.0,
                crate::canvas::GlassCorner::Squircle,
                crate::canvas::GlassKind::Sidebar,
                0,
                p.lg.sidebar,
                if p.lg.dark { 0.30 } else { 0.44 },
                0.0,
                0.0,
                0.0,
                1.0,
            );
            let rail_hover = cv.window_active
                && !p.still
                && inp.mx < 0.0
                && inp.mx >= -RAIL
                && inp.my >= 0.0
                && self.overlay == Overlay::None;
            cv.push_glass(
                active_pill,
                16.5,
                crate::canvas::GlassCorner::Capsule,
                crate::canvas::GlassKind::ActiveBlob,
                2,
                theme::blend(p.lg.sidebar, p.accent, if p.lg.dark { 0.26 } else { 0.20 }),
                0.42,
                if rail_hover { 0.65 } else { 0.25 },
                if rail_hover && inp.down { 0.8 } else { 0.0 },
                1.0,
                1.18,
            );
            for cap in [audio_cap, action_cap, win_cap] {
                let hov = cap.contains(inp.mx, inp.my);
                cv.push_glass(
                    cap,
                    19.0,
                    crate::canvas::GlassCorner::Capsule,
                    crate::canvas::GlassKind::Capsule,
                    1,
                    p.panel,
                    if p.lg.dark { 0.32 } else { 0.46 },
                    if hov { 0.85 } else { 0.0 },
                    if hov && inp.down { 0.7 } else { 0.0 },
                    0.0,
                    1.0,
                );
            }
        }
        let ink = theme_ink(p.bg);
        let x = left(22.0);
        cv.fill(Rect::new(0.0, 65.0, w, 1.0), ink, if p.solid { 40 } else { 29 });
        liquid::glyph(cv, Page::Pulse, x+3., 25., signal(p));
        cv.text(B,17.,x+34.,25.,ink,"Nyades Pulse");
        let lang = self.settings.language;
        let folded = self.rail_folded;
        for (k, target) in PAGES.iter().copied().enumerate() {
            let g = group(k);
            let visible = folded & (1 << g) == 0;
            if matches!(k,0|4|9) {
                let h = heading(g, folded);
                cv.register(h);
                let hover = h.contains(inp.mx, inp.my);
                if hover {
                    cv.rounded(h, 8., ink, if inp.down { 36 } else { 15 });
                }
                let head_color=if hover {ink}else{p.muted};
                let title = crate::i18n::tr(lang, ["Activity", "Watch", "Personalize"][g]);
                cv.text(B, 12.5, x + 2., h.y + 7., head_color, title);
                let (cx, cy) = (h.x + h.w - 14., h.y + 14.);
                if visible {
                    cv.polyline(
                        &[(cx - 4., cy - 1.6), (cx, cy + 2.2), (cx + 4., cy - 1.6)],
                        1.5,
                        head_color,
                        false,
                    );
                } else {
                    cv.polyline(
                        &[(cx - 2., cy - 4.), (cx + 2., cy), (cx - 2., cy + 4.)],
                        1.5,
                        head_color,
                        false,
                    );
                }
                if inp.clicked && hover {
                    self.rail_folded ^= 1 << g;
                    self.test_capture = None;
                    self.confirm = None;
                }
            }
            if !visible {
                continue;
            }
            let r = item(k, folded);
            let center = r.y + r.h * 0.5;
            let hover = r.contains(inp.mx, inp.my);
            let active = k == i;
            cv.register(r);
            if hover && !active {
                cv.rounded_ink(r, 12.0, ink, if inp.down { 32 } else { 16 });
                if !p.solid && cv.opacity() < 0.36 {
                    cv.ring_alpha(r, 12.0, if inp.down { 1.6 } else { 1.0 }, ink, 140);
                }
            }
            let icon = if active {
                theme::blend(p.accent,ink,0.28)
            } else {theme::blend(p.muted,ink,0.27)};
            if target == Page::Output {
                let x = left(34.);
                cv.polyline(
                    &[(x - 7., center), (x + 8., center), (x + 2., center - 6.)],
                    1.7,
                    icon,
                    false,
                );
                cv.line(x + 8., center, x + 2., center + 6., 1.7, icon);
            } else {
                liquid::glyph(cv, target, left(25.), center - 9., icon);
            }
            cv.text_clip(
                if active { B } else { R },
                15.,
                Rect::new(left(55.), center - 12., 152., 24.),
                ink,
                crate::i18n::tr(lang, NAMES[k]),
                false,
            );
            if target == Page::Contacts && self.settings.contact.active {
                cv.dot(left(209.), center, 3.0, p.ok);
            }
            if target == Page::Motion && self.settings.tracker.enabled {
                let live = snap.tracker.publishing_left || snap.tracker.publishing_right;
                cv.dot(left(209.), center, 3.0, if live { p.ok } else { p.warn });
            }
            if hover && inp.clicked && target != page {
                self.commit_edit();
                if self.active_edit.is_none() {
                    self.go(target);
                }
            }
        }
        let status = if snap.watch.link.connected().is_some() {
            if let Some(status)=self.interval.sidebar(snap){
                status
            } else if snap.watch.link.connected().is_some_and(|w| w.off_wrist) {
                crate::i18n::tr(lang, "Off wrist")
            } else if !self.settings.watch.live_hr {
                crate::i18n::tr(lang, "Live HR off")
            } else if snap.watch.link.connected().is_some_and(|w| w.live_wrist_paused) {
                crate::i18n::tr(lang, "Live paused")
            } else if snap.hr.live {
                crate::i18n::tr(lang, "Connected")
            } else {
                crate::i18n::tr(lang, "No reading")
            }
        } else if self.connection.phase.busy() {
            crate::i18n::tr(lang, "Connecting")
        } else {
            crate::i18n::tr(lang, "Offline")
        };
        cv.fill(Rect::new(left(20.), 604., 199., 1.), ink, 35);
        #[cfg(feature = "study")]
        {
            let sim = Rect::new(left(25.), 612., 198., 46.);
            cv.register(sim);
            if sim.contains(inp.mx, inp.my) {
                cv.rounded(sim, 12., ink, if inp.down { 32 } else { 16 });
                if inp.clicked {
                    act = UiAction::StudyCycle;
                }
            }
        }
        cv.dot(
            left(42.),
            627.,
            4.,
            if snap.watch.link.connected().is_some() {
                p.ok
            } else {
                ink
            },
        );
        cv.text(
            B,
            14.,
            left(55.),
            619.,
            ink,
            if cfg!(feature = "study") {
                "Simulation"
            } else {
                "Watch D3"
            },
        );
        let secondary = if cfg!(feature = "study") {
            format!("{status}   ·   Change state")
        } else {
            status.into()
        };
        cv.text(R, 12.5, left(55.), 639., ink, &secondary);
        #[cfg(feature = "study")]
        {
            let (x, y) = (left(205.), 627.);
            cv.polyline(
                &[(x - 3., y - 2.), (x, y - 5.), (x + 3., y - 2.)],
                1.45,
                ink,
                false,
            );
            cv.polyline(
                &[(x - 3., y + 2.), (x, y + 5.), (x + 3., y + 2.)],
                1.45,
                ink,
                false,
            );
        }
        let gh_r = Rect::new(left(22.), 663., 92., 26.);
        cv.register(gh_r);
        let gh_hover = gh_r.contains(inp.mx, inp.my);
        if gh_hover {
            cv.rounded(gh_r, 8., ink, if inp.down { 32 } else { 16 });
        }
        cv.text_clip(
            if gh_hover { B } else { R },
            12.,
            gh_r,
            if gh_hover { ink } else { p.muted },
            "GitHub ↗",
            true,
        );
        if gh_hover && inp.clicked {
            act = UiAction::OpenGitHub;
        }
        let ver_r = Rect::new(left(118.), 663., 100., 26.);
        cv.register(ver_r);
        let ver_hover = ver_r.contains(inp.mx, inp.my);
        let has_update = self.updater.available().is_some();
        if has_update {
            cv.rounded(ver_r, 8., p.accent, if ver_hover { 58 } else { 34 });
        } else if ver_hover {
            cv.rounded(ver_r, 8., ink, if inp.down { 32 } else { 16 });
        }
        let ver_label = if let Some(offer) = self.updater.available() {
            format!("v{} ↑", offer.version)
        } else {
            format!("v{}", crate::updater::VERSION)
        };
        cv.text_clip(
            if has_update || ver_hover { B } else { R },
            12.,
            ver_r,
            if has_update {
                p.accent
            } else if ver_hover {
                ink
            } else {
                p.muted
            },
            &ver_label,
            true,
        );
        if ver_hover && inp.clicked {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::Updates;
            }
        }
        cv.text(B, 23., 32., 22., ink, crate::i18n::tr(lang, TITLES[i]));
        if !HINTS[i].is_empty() {
            cv.text(R, 14., 33., 78., p.muted, crate::i18n::tr(lang, HINTS[i]));
        }
        let start = cv.controls.len();
        if live {
            let bat = snap
                .watch
                .link
                .connected()
                .and_then(|c| c.battery)
                .map_or_else(
                    || crate::i18n::tr(lang, "Watch details").to_string(),
                    |b| {
                        crate::i18n::battery_label(
                            lang,
                            if cfg!(feature = "study") { "Demo D3" } else { "Watch D3" },
                            b,
                        )
                    },
                );
            if label(cv, Rect::new(351., 18., 201., 35.), p, &bat, inp) {
                self.go(Page::Device);
            }
        }
        if let Some((text, next)) = match page {
            Page::Contacts => Some((
                if snap.watch.link.connected().is_some() {
                    if cfg!(feature = "study") {
                        "Demo D3 connected  ›"
                    } else {
                        crate::i18n::tr(lang, "Watch connected  ›")
                    }
                } else {
                    crate::i18n::tr(lang, "Watch offline  ›")
                },
                Page::Device,
            )),
            _ => None,
        } {
            if label(cv, Rect::new(336., 17., 216., 36.), p, text, inp) {
                self.commit_edit();
                if self.active_edit.is_none() {
                    self.go(next);
                }
            }
        }
        let connected = snap.watch.link.connected().is_some();
        let speaker_r = Rect::new(w - 403., 17., 40., 36.);
        let mic_r = Rect::new(w - 362., 17., 40., 36.);
        cv.fill(Rect::new(w - 363., 25., 1., 20.), ink, 39);
        self.draw_header_audio(cv, p, ink, speaker_r, mic_r, connected, inp);
        let theme = Rect::new(w - 229., 17., 115., 36.);
        let tools = Rect::new(w - 310., 17., 80., 36.);
        let close = Rect::new(w - 53., 17., 36., 36.);
        let min = Rect::new(w - 94., 17., 36., 36.);
        cv.fill(Rect::new(w - 230., 25., 1., 20.), ink, 39);
        if label(cv, theme, p, crate::i18n::tr(lang, "Appearance"), inp) {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::ThemeMenu;
            }
        }
        if label(cv, tools, p, crate::i18n::tr(lang, "Options"), inp) {
            self.commit_edit();
            if self.active_edit.is_none() {
                self.overlay = Overlay::Tools;
            }
        }
        if self.updater.available().is_some() {
            cv.dot(tools.x + tools.w - 9., tools.y + 10., 3.2, p.accent);
        }
        for r in [min, close] {
            cv.register(r);
            let hover = r.contains(inp.mx, inp.my);
            let x = r.x + 18.;
            if hover {
                cv.rounded(r, 12., p.fg, 24);
            }
            if r == close {
                cv.line(x - 5., 30., x + 5., 40., 1.45, ink);
                cv.line(x + 5., 30., x - 5., 40., 1.45, ink);
            } else {
                cv.line(x - 5., 35., x + 5., 35., 1.45, ink);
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
            && inp.my < if inp.mx < 0. { 55. } else { 65. }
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
        let _ = inp;
        let hr = &snap.hr;
        let ink = theme_ink(p.bg);
        let subtle = p.muted;
        let left = 36.;
        let selected = self
            .read_index
            .and_then(|i| hr.history.get(i).map(|p| (i, p.0)));
        let val = hr.bpm.to_string();
        cv.text(B, 76., left - 3., 84., ink, &val);
        let unit = left + cv.measure(B, 76., &val) + 8.;
        // Keep the chart's medical signal red, but do not use its more
        // saturated color for small type on a translucent background.
        cv.text(B, 20., unit, 125., theme::blend(signal(p),ink,0.76), "BPM");
        let lang = self.settings.language;
        if let Some(age) = hr.age_seconds {
            cv.text(R, 13., 300., 127., subtle, &crate::i18n::received_ago(lang, age));
        }
        let count = hr.history.len();
        if count > 1 {
            let (low, step) = sy(&hr.history);
            for j in 0..5 {
                let n = low + j * step;
                cv.text(
                    R,
                    12.5,
                    917.,
                    line_y(n, low, step) - 6.,
                    subtle,
                    &n.to_string(),
                );
            }
            if let Some((i, b)) = selected {
                let (x, y) = (sample_x(i, count), line_y(b, low, step));
                cv.fill(Rect::new(x - 0.6, 205.0, 1.2, 266.0), ink, 56);
                let title = format!("{b} BPM");
                let sample_line = format!("Sample {}/{count}", i + 1);
                let avg_line = hr
                    .history
                    .get(i)
                    .map(|p| p.1)
                    .filter(|&a| a > 0)
                    .map(|a| format!("Avg {a} BPM"));
                let mut lines: Vec<(&str, u32)> = vec![(sample_line.as_str(), p.muted)];
                if let Some(ref a_txt) = avg_line {
                    lines.push((a_txt.as_str(), p.accent));
                }
                cv.inner.origin_x = cv.origin;
                liquid_glass_win::ui::draw_loupe(
                    &mut cv.inner,
                    p.lg,
                    x,
                    y,
                    if self.pin_index.is_some() { 26.0 } else { 22.0 },
                    &title,
                    &lines,
                    PLOT,
                );
            }
            cv.line(616., 136., 638., 136., 3.2, signal(p));
            cv.text(R, 13., 647., 129., ink, "Pulse");
            cv.polyline(&[(719., 136.), (746., 136.)], 1.85, p.accent, true);
            cv.text(R, 13., 754., 129., ink, "Rolling average");
            let info = if self.pin_index.is_some() {
                "Press Esc to unpin"
            } else if self.focus.focused(PLOT) {
                "Use arrows to browse   ·   Enter to pin"
            } else {
                "Select a reading to inspect it"
            };
            cv.text(
                R,
                13.,
                left,
                486.,
                subtle,
                &format!("Last {count} readings"),
            );
            cv.text(R, 13., 901. - cv.measure(R, 13., info), 486., subtle, info);
        } else {
            cv.text(
                R,
                16.,
                left,
                305.,
                subtle,
                "Waiting for a second reading to plot the chart.",
            );
        }
        cv.fill(Rect::new(left, 538., 892., 1.), ink, 29);
        self.live_summary(cv,p,snap)
    }

    pub(super) fn live_summary(&self,cv:&mut Canvas,p:Paint,snap:&AppSnapshot)->UiAction {
        let hr=&snap.hr;
        let ink=theme_ink(p.bg);
        let subtle=p.muted;
        let left=36.;
        let range = if hr.min_bpm > 0 {
            format!("{}–{}", hr.min_bpm, hr.max_bpm)
        } else {
            "—".to_string()
        };
        let hrv = hr.hrv_ms.map_or_else(|| "—".into(), |v| format!("{v:.0}"));
        let spo2 = snap
            .watch
            .link
            .connected()
            .and_then(|c| c.spo2)
            .map_or_else(|| "—".into(), |v| format!("{v}"));
        for (i, (key, value, unit)) in [
            ("Rolling average", hr.avg_bpm.to_string(), "bpm"),
            ("Session range", range, "bpm"),
            ("HRV", hrv, "ms"),
            ("Blood oxygen", spo2, "%"),
        ]
        .iter()
        .enumerate()
        {
            let x = left + i as f32 * 234.;
            cv.text(R, 13.5, x, 568., subtle, key);
            cv.text(B, 28., x - 1., 590., ink, value);
            if value != "—" {
                cv.text(
                    R,
                    15.,
                    x + cv.measure(B, 28., value) + 5.,
                    602.,
                    subtle,
                    unit,
                );
            }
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
    fn segment_cells_match_the_visible_track_edges() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        for (opacity, solid) in [(0, false), (20, false), (70, false), (100, false), (0, true)] {
            for scale in [1., 1.25, 1.5] {
                let mut u = UiState::new(Default::default(), false);
                u.page = Page::Contacts;
                u.settings.theme.background_opacity = opacity;
                u.settings.theme.reduce_transparency = solid;
                render(&mut u, &mut cv, scale, &snap, neutral());
                let hit = InputState {
                    mx: 638.4,
                    my: 449.6,
                    ..neutral()
                };
                for frame in [
                    InputState {
                        down: true,
                        pressed: true,
                        ..hit
                    },
                    InputState {
                        clicked: true,
                        ..hit
                    },
                ] {
                    render(&mut u, &mut cv, scale, &snap, frame);
                }
                assert_eq!(
                    u.settings.contact.trigger,
                    crate::contact::Trigger::Release,
                    "scale={scale}, opacity={opacity}"
                );
            }
        }
    }
    #[test]
    fn clear_swatch_strokes_keep_each_palette_colour_and_selection() {
        let mut cv = Canvas::new().unwrap();
        cv.begin(1220, 700, 1., 0xfafafa);
        cv.start_workspace(true);
        let mut t = Settings::default().theme;
        t.background_opacity = 0;
        let p = Paint::from(t);
        cv.set_uniforms(crate::canvas::FrameUniforms::from_theme_paint(
            1220,
            700,
            1.0,
            t,
            p.lg,
            true,
            (-999.0, -999.0),
            RAIL,
            8.0,
            crate::canvas::GlassCorner::Squircle,
        ));
        cv.clear_transparent();
        cv.begin_ink(true);
        let rect = Rect::new(0., 0., 546., 30.);
        let _ = super::super::draw_color_swatches(
            &mut cv,
            p,
            rect,
            super::super::COLOR_SWATCHES[3],
            neutral(),
        );
        for (i, &c) in super::super::COLOR_SWATCHES.iter().enumerate() {
            let w = (rect.w - 6. * (super::super::COLOR_SWATCHES.len() - 1) as f32)
                / super::super::COLOR_SWATCHES.len() as f32;
            let x = (RAIL + i as f32 * (w + 6.) + w * 0.5).round() as usize;
            let a = (4..26)
                .filter(|&y| cv.pixels()[1220 * y + x] == (c | 0xff000000))
                .count();
            assert!((1..=4).contains(&a), "missing or solid swatch {i}: {a}");
            assert_eq!(cv.pixels()[1220 * 8 + x] >> 24, 0);
        }
    }
    #[test]
    fn no_gpu_keeps_the_same_ui_and_hits_without_glass_elements() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        let mut u = UiState::new(Default::default(), false);
        u.page = Page::Contacts;
        render(&mut u, &mut cv, 1.5, &snap, neutral());
        assert!((cv.opacity() - 0.09).abs() < 0.001);
        assert!(!cv.inner.glass_elements.is_empty());
        u.settings.theme.background_opacity = 70;
        render(&mut u, &mut cv, 1.5, &snap, neutral());
        let enabled = cv.controls.len();
        assert!(!cv.inner.glass_elements.is_empty());
        cv.rg_fallback = true;
        render(&mut u, &mut cv, 1.5, &snap, neutral());
        assert_eq!(cv.controls.len(), enabled);
        assert!(cv.inner.glass_elements.is_empty());
        assert_eq!(cv.opacity(), 1.);
        assert!(cv.is_solid());
        assert_eq!(cv.pixels()[(141 * 3 / 2) * 1830 + 200 * 3 / 2] >> 24, 255);
        assert!(!u.settings.theme.reduce_transparency);
        let hit = InputState {
            mx: 924.,
            my: 93.,
            ..neutral()
        };
        for frame in [
            InputState {
                down: true,
                pressed: true,
                ..hit
            },
            InputState {
                clicked: true,
                ..hit
            },
        ] {
            render(&mut u, &mut cv, 1.5, &snap, frame);
        }
        assert!(u.settings.contact.zones[0].enabled);
    }
    #[test]
    fn chart_physical_to_model_exactly_once_and_live_loupe() {
        let mut snap = crate::study::Study::new(Default::default()).snapshot();
        snap.hr.history.truncate(61);
        let mut cv = Canvas::new().unwrap();
        for (scale, opacity) in [1., 1.25, 1.5]
            .into_iter()
            .flat_map(|s| [0, 9, 70].map(|a| (s, a)))
        {
            let mut u = UiState::new(Default::default(), false);
            u.settings.theme.background_opacity = opacity;
            let tap = InputState {
                mx: (687. * scale) / scale - RAIL,
                my: 331.,
                ..neutral()
            };
            render(&mut u, &mut cv, scale, &snap, tap);
            assert_eq!(u.read_index, Some(30));
            assert!(
                cv.inner.glass_elements.iter().any(|e| {
                    (e.shape[2] - f32::from(crate::canvas::GlassKind::Loupe as u8)).abs() < 0.01
                }),
                "expected GPU Loupe element at scale={scale} opacity={opacity}"
            );
            let px = if opacity < 36 {
                let red = signal(Paint::from(u.settings.theme));
                assert!(cv.pixels().iter().filter(|v| (**v & 0xffffff) == red).count() > 100);
                cv.pixels().to_vec()
            } else {
                cv.content().to_vec()
            };
            let mut changed = snap.clone();
            changed.hr.history[30].0 += 8;
            render(&mut u, &mut cv, scale, &changed, tap);
            assert_ne!(&px[..], if opacity < 36 { cv.pixels() } else { cv.content() });
            render(
                &mut u,
                &mut cv,
                scale,
                &snap,
                InputState { mx: -11., ..tap },
            );
            assert_eq!(u.read_index, None);
        }
    }
    #[test]
    fn background_full_range_and_mouse_to_keyboard() {
        for a in [0, 1, 19, 20, 45, 70, 99, 100] {
            let config = Settings::parse(&format!("background_opacity={a}\n"));
            assert_eq!(config.theme.background_opacity, a);
            assert_eq!(Settings::parse(&config.serialize()), config);
        }
        assert_eq!(Settings::parse("background_opacity=222\n").theme.background_opacity, 100);
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        for scale in [1., 1.25, 1.5] {
            let mut u = UiState::new(Default::default(), false);
            u.overlay = Overlay::ThemeMenu;
            let base = Instant::now();
            for step in 0..12 {
                render(
                    &mut u,
                    &mut cv,
                    scale,
                    &snap,
                    InputState {
                        now: base + Duration::from_millis(step * 30),
                        ..neutral()
                    },
                );
            }
            // Expanded 1220×700: Appearance Studio (760×566) centered at (230, 67),
            // right col rx=624..968 (local 384..728), bg_opacity slider at y=237..271 (mid 254).
            for (x, a) in [(384., 0), (727.5, 100), (556., 50)] {
                let hit = InputState {
                    mx: x,
                    my: 254.,
                    ..neutral()
                };
                for frame in [
                    InputState {
                        down: true,
                        pressed: true,
                        ..hit
                    },
                    InputState {
                        clicked: true,
                        ..hit
                    },
                ] {
                    render(&mut u, &mut cv, scale, &snap, frame);
                }
                assert_eq!(u.settings.theme.background_opacity, a);
            }
            u.settings.theme.reduce_transparency = true;
            render(&mut u, &mut cv, scale, &snap, neutral());
            assert_eq!(cv.opacity(), 1.);
            assert_eq!(u.settings.theme.background_opacity, 50);
            u.settings.theme.reduce_transparency = false;
            render(&mut u, &mut cv, scale, &snap, neutral());
            assert!((cv.opacity() - 0.5).abs() < 0.001);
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
    fn actual_trace_continues_through_the_sidebar() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut u = UiState::new(Default::default(), false);
        // Extension under glass is decorative and stops in thin mode.
        u.settings.theme.background_opacity=70;
        let mut cv = Canvas::new().unwrap();
        for scale in [1., 1.25, 1.5] {
            render(&mut u, &mut cv, scale, &snap, neutral());
            let (w, _) = cv.size();
            let x = (234. * scale) as usize;
            let (lo, s) = sy(&snap.hr.history);
            let y = line_y(snap.hr.history[0].0, lo, s);
            let row = (y * scale) as usize;
            let bg = u.settings.theme.palette()[0];
            assert!(
                (x - 5..x + ((50. * scale) as usize)).all(|xx| (row - 100..row + 100).any(|yy| {
                    let p = cv.content()[yy * w + xx] & 0xffffff;
                    theme::ratio(bg, p) > 2.0
                })),
                "lost signal through glass at {scale}"
            );
        }
    }
    #[test]
    fn disclosure_hides_noncurrent_rows_and_keyboard_returns_to_destination() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut u = UiState::new(Default::default(), false);
        let mut cv = Canvas::new().unwrap();
        render(&mut u, &mut cv, 1., &snap, neutral());
        let tap = InputState {
            mx: left(194.),
            my: heading(1, 0).y + 14.,
            ..neutral()
        };
        render(
            &mut u,
            &mut cv,
            1.,
            &snap,
            InputState {
                pressed: true,
                down: true,
                ..tap
            },
        );
        render(
            &mut u,
            &mut cv,
            1.,
            &snap,
            InputState {
                clicked: true,
                ..tap
            },
        );
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.page, Page::Pulse);
        assert_eq!(u.rail_folded, 0b010);
        assert!(u.focus.hit(left(100.), 434.).is_none());
        assert_eq!(u.focus.hit(left(100.), NAV_Y[9]-180.),Some(item(9,0b010)));
        for _ in 0..index(Page::Device) {
            u.on_key(Key::NextPage, None);
        }
        render(&mut u, &mut cv, 1., &snap, neutral());
        assert_eq!(u.page, Page::Device);
        assert_eq!(u.nav_target(), NAV_Y[index(Page::Device)]);
        assert_eq!(u.rail_folded, 0);
    }
    #[test]
    fn inspector_and_global_watch_controls_are_independent() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        for scale in [1., 1.25, 1.5] {
            let mut u = UiState::new(Default::default(), false);
            u.page = Page::Contacts;
            render(&mut u, &mut cv, scale, &snap, neutral());
            let mut tap = |u: &mut UiState, x: f32, y: f32| {
                let p = InputState {
                    mx: x,
                    my: y,
                    ..neutral()
                };
                render(
                    u,
                    &mut cv,
                    scale,
                    &snap,
                    InputState {
                        pressed: true,
                        down: true,
                        ..p
                    },
                );
                render(u, &mut cv, scale, &snap, InputState { clicked: true, ..p })
            };
            for (i,x,y) in [
                (0,228.,160.), (1,228.,232.), (3,228.,304.), (4,352.,352.),
                (5,104.,352.), (6,296.,568.), (7,160.,568.), (2,380.,93.)
            ] {
                tap(&mut u, x, y);
                assert_eq!(u.touch_zone, i);
                assert!(!u.settings.contact.active);
                assert!(u.settings.contact.zones.iter().all(|z| !z.enabled));
                tap(&mut u, 650., 292.);
                assert!(u.touch_demo.is_some());
                assert!(matches!(tap(&mut u,855.,292.),UiAction::TestTouch(k,_) if k==i));
            }
            tap(&mut u, 924., 402.);
            assert!(u.settings.contact.active);
            u.begin_edit(EditField::ContactPort, "bad");
            tap(&mut u, 924., 402.);
            assert!(!u.settings.contact.active);
            assert!(u.active_edit.is_some());
        }
    }
    #[test]
    fn header_watch_button_does_not_drag_the_window() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        let mut u = UiState::new(Default::default(), false);
        render(&mut u, &mut cv, 1., &snap, neutral());
        let tap = InputState {
            mx: 528.,
            my: 36.,
            ..neutral()
        };
        assert!(matches!(
            render(
                &mut u,
                &mut cv,
                1.,
                &snap,
                InputState {
                    pressed: true,
                    down: true,
                    ..tap
                }
            ),
            UiAction::None
        ));
        render(
            &mut u,
            &mut cv,
            1.,
            &snap,
            InputState {
                clicked: true,
                ..tap
            },
        );
        assert_eq!(u.page, Page::Device);
    }
    #[test]
    fn the_touch_map_has_no_list_selection() {
        let snap = crate::study::Study::new(Default::default()).snapshot();
        let mut cv = Canvas::new().unwrap();
        let (page,y)=(Page::Contacts,130);
        {
            let mut u = UiState::new(Default::default(), false);
            u.page = page;
            render(&mut u, &mut cv, 1., &snap, neutral());
            let col = |x: usize, y: usize| cv.content()[y * 1220 + x] & 0xffffff;
            let surface = Paint::from(u.settings.theme);
            assert_eq!(col(229,y),surface.bg);
            assert_eq!(col(278,y),surface.bg);
            assert_eq!(col(278, y + 35), surface.bg);
            assert_eq!(col(229, y + 35), surface.bg);
        }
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

// End-to-end through the shipping controller, using only the in-memory study.
// Click coordinates stay page-local; the native host subtracts RAIL once.
#[cfg(all(test, feature = "study"))]
mod appearance_checks {
    use super::*;
    fn blur(s:&Settings)->Option<u8>{
        s.serialize().lines().find_map(|s|s.strip_prefix("background_blur=")?.parse().ok())
    }
    #[test]
    fn appearance_config_migrates_without_changing_user_choices(){
        for n in [0u8,1,20,70,100] {
            let old=Settings::parse(&format!("theme=3\nbackground_opacity={n}\nhue_shift=-78\nreduce_motion=1\nreduce_transparency=1"));
            assert_eq!(blur(&old),Some(60));
            assert_eq!(old.theme.background_opacity,n);
            for b in [0u8,1,25,50,60,85,99,100,250] {
                let s=Settings::parse(&format!("{}background_blur={b}\n",old.serialize()));
                assert_eq!(blur(&s),Some(b.min(100)));
                assert_eq!(s.theme.background_opacity,n);
                assert!(s.theme.reduce_motion&&s.theme.reduce_transparency);
                assert_eq!((s.theme.index,s.theme.hue_shift),(3,-78));
                assert_eq!(s,Settings::parse(&s.serialize()));
            }
        }
        assert_eq!(blur(&Settings::parse("background_blur=oops")),Some(60));
    }
    fn off()->InputState {
        InputState{mx:-381.,my:-22.,pressed:false,down:false,clicked:false,wheel:0.,now:Instant::now()}
    }
    fn draw(u:&mut UiState,c:&mut Canvas,s:&AppSnapshot,scale:f32,i:InputState) {
        c.begin((OUTER_W*scale) as u32,(LOGICAL_H*scale) as u32,scale,u.settings.theme.palette()[0]);
        c.start_workspace(true);
        u.sync(s);
        assert!(matches!(u.render_and_update(c,s,i),UiAction::None));
    }
    #[test]
    fn appearance_blur_mouse_pause_and_reopen(){
        for scale in [1.,1.25,1.5] {
            let cfg=Settings::parse("background_opacity=20\nhue_shift=-78");
            let s=crate::study::Study::new(cfg.clone()).snapshot();
            let mut u=UiState::new(cfg,false);
            let mut c=Canvas::new().unwrap();
            let frame=|u:&mut UiState,c:&mut Canvas,i|draw(u,c,&s,scale,i);
            let tap=|u:&mut UiState,c:&mut Canvas,x:f32,y:f32|{
                frame(u,c,off());
                let i=InputState{mx:(x*scale).round()/scale,my:(y*scale).round()/scale,..off()};
                frame(u,c,InputState{pressed:true,down:true,..i});
                frame(u,c,InputState{clicked:true,..i});
                frame(u,c,off());
            };
            tap(&mut u,&mut c,810.,35.);
            assert_eq!(u.overlay,Overlay::ThemeMenu);
            let base = Instant::now();
            for step in 1..=12 {
                frame(&mut u,&mut c,InputState{now:base+Duration::from_millis(step*30),..off()});
            }
            // Expanded Appearance Studio (760×566): rx_local = 384..728, bg_opacity y = 254, bg_blur y = 296, reduce_transparency y = 507
            for (x,v) in [(384.,0),(727.5,100),(556.,50)]{
                tap(&mut u,&mut c,x,296.);
                assert_eq!(blur(&u.settings),Some(v));
                assert_eq!((u.settings.theme.background_opacity,u.settings.theme.hue_shift),(20,-78));
            }
            tap(&mut u,&mut c,700.,507.);
            assert!(u.settings.theme.reduce_transparency);
            assert_eq!(c.opacity(),1.);
            tap(&mut u,&mut c,384.,296.);
            assert_eq!(blur(&u.settings),Some(50));
            tap(&mut u,&mut c,700.,507.);
            assert_eq!(u.settings.theme.background_opacity,20);
            for (x,a) in [(384.,0),(727.5,100)]{
                tap(&mut u,&mut c,x,254.);
                assert_eq!(u.settings.theme.background_opacity,a);
            }
            let _=u.on_key(Key::Escape,None);
            assert_eq!(u.overlay,Overlay::None);
            let mut reopen=UiState::new(Settings::parse(&u.settings.serialize()),false);
            tap(&mut reopen,&mut c,810.,35.);
            assert_eq!(blur(&reopen.settings),Some(50));
            assert_eq!(reopen.settings.theme.background_opacity,100);
        }
    }
}
