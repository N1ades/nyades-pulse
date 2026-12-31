//! Apple Liquid Glass 2026 interactive controls for Nyades Pulse,
//! backed by `liquid-glass-win` optical `GlassElement` materials.

use super::*;
use crate::canvas::{GlassCorner, GlassKind};

pub(super) fn muted_button(cv: &mut Canvas, p: Paint, r: Rect, label: &str) {
    let muted = if cv.opacity() < 0.4 {
        p.muted
    } else {
        theme::blend(p.muted, p.bg, 0.10)
    };
    cv.text_clip(Font::Regular, 14.0, r, muted, label, true);
}

pub(super) fn selection(
    cv: &mut Canvas,
    p: Paint,
    r: Rect,
    label: &str,
    on: bool,
    inp: InputState,
) -> bool {
    cv.register(r);
    let hover = r.contains(inp.mx, inp.my);
    let pressed = hover && inp.down;
    let f = if on {
        theme::blend(p.raised, p.accent, 0.22)
    } else if hover {
        theme::blend(p.raised, p.fg, 0.085)
    } else {
        p.raised
    };
    let part = if pressed && !p.still {
        r.inflate(-0.7)
    } else {
        r
    };
    let rad = if cv.origin > 0.0 {
        9.0
    } else {
        part.h.min(34.0) * 0.42
    };
    if p.solid {
        cv.rounded_ink(part, rad, f, 255);
        if on {
            cv.ring(part, rad, 1.2, p.accent);
        } else {
            cv.ring_alpha(part, rad, 1.0, p.lg.ctrl_border(), 180);
        }
    } else {
        cv.rounded(part, rad, f, 255);
        cv.push_glass(
            part,
            rad,
            GlassCorner::Squircle,
            if on {
                GlassKind::ActiveBlob
            } else {
                GlassKind::Button
            },
            2,
            f,
            if on { 0.46 } else { 0.34 },
            if hover { 1.0 } else { 0.0 },
            if pressed { 1.0 } else { 0.0 },
            if on { 1.0 } else { 0.0 },
            if on { 1.05 } else { 0.90 },
        );
        if on && cv.opacity() < 0.36 {
            cv.ring_alpha(part, rad, 1.1, p.accent, 210);
        }
    }
    let surf = p.lg.glass_surface(p.panel, f, if on { 0.46 } else { 0.34 });
    let col = theme::legible(p.fg, &[surf, f]);
    let px = if r.h < 34.0 || r.w < 94.0 { 13.0 } else { 14.0 };
    let room = part.w - cv.measure(Font::Semibold, px, label);
    let mut title = part;
    if on && part.h >= 22.0 {
        if room >= 34.0 && part.h >= 30.0 {
            let (x, y) = (part.x + 8.0, part.y + part.h * 0.5);
            cv.polyline(
                &[(x, y), (x + 2.7, y + 2.7), (x + 8.0, y - 3.4)],
                1.8,
                col,
                false,
            );
            title.x += 10.0;
            title.w -= 10.0;
        } else {
            cv.line(
                part.x + part.w * 0.36,
                part.y + part.h - 3.0,
                part.x + part.w * 0.64,
                part.y + part.h - 3.0,
                1.8,
                theme::blend(p.accent, col, 0.39),
            );
        }
    }
    cv.text_clip(
        if on { Font::Semibold } else { Font::Regular },
        px,
        title,
        col,
        label,
        true,
    );
    hover && inp.clicked
}

pub(super) fn toggle(
    cv: &mut Canvas,
    p: Paint,
    r: Rect,
    label: &str,
    on: bool,
    inp: InputState,
) -> bool {
    cv.register(r);
    let hover = r.contains(inp.mx, inp.my);
    let pressed = hover && inp.down;
    let width = if cv.origin > 0.0 { 42.0 } else { 34.0 };
    let sw = Rect::new(r.x + r.w - width, r.y + (r.h - 22.0) * 0.5, width, 22.0);
    let track_rgb = if on {
        p.accent
    } else if p.lg.dark {
        theme::blend(p.panel, p.fg, if hover { 0.36 } else { 0.26 })
    } else {
        theme::blend(p.panel, p.fg, if hover { 0.42 } else { 0.32 })
    };
    let mut fill = track_rgb;
    if on {
        for i in 1..=12 {
            if theme::ratio(fill, 0xff_ffff) >= 2.8 {
                break;
            }
            fill = theme::blend(track_rgb, 0x0c_1018, i as f32 / 14.0);
        }
    }

    let label_r = Rect::new(r.x, r.y, (r.w - width + 6.0).max(0.0), r.h);
    if !label.is_empty() {
        cv.text_clip(
            Font::Semibold,
            14.0,
            label_r,
            if on || hover { p.fg } else { p.muted },
            label,
            false,
        );
    }

    let rad = sw.h * 0.5;
    if p.solid {
        cv.rounded_ink(sw, rad, fill, 255);
        cv.ring_alpha(
            sw,
            rad,
            1.0,
            if on { p.accent } else { p.lg.ctrl_border() },
            210,
        );
    } else {
        cv.rounded(sw, rad, fill, 255);
        cv.push_glass(
            sw,
            rad,
            GlassCorner::Capsule,
            GlassKind::Toggle,
            2,
            fill,
            if on { 0.82 } else { 0.46 },
            if hover { 1.0 } else { 0.0 },
            if pressed { 1.0 } else { 0.0 },
            if on { 1.0 } else { 0.0 },
            1.05,
        );
        // Subtle crisp track fill in foreground ink so toggle state stays unmistakable at 0% opacity.
        cv.rounded_ink(sw, rad, fill, if on { 190 } else { 96 });
        if hover && cv.opacity() < 0.36 {
            cv.ring_alpha(sw, rad, if pressed { 1.8 } else { 1.3 }, p.fg, 220);
        }
    }

    // Pure white crystal droplet knob with subtle dark rim (matches liquid-glass-win standard).
    let knob_r = if pressed && !p.still { 8.3 } else { 7.8 };
    let kx = if on {
        sw.x + sw.w - 11.0
    } else {
        sw.x + 11.0
    };
    let ky = sw.y + sw.h * 0.5;
    cv.dot(kx, ky, knob_r, 0xff_ffff);
    cv.ring_alpha(
        Rect::new(kx - knob_r, ky - knob_r, knob_r * 2.0, knob_r * 2.0),
        knob_r,
        0.9,
        0x0c_1018,
        if on { 52 } else { 68 },
    );
    hover && inp.clicked
}

pub(super) fn segment(
    cv: &mut Canvas,
    p: Paint,
    r: Rect,
    labels: &[&str],
    current: usize,
    inp: InputState,
) -> Option<usize> {
    let count = labels.len().max(1) as f32;
    let width = (r.w - 6.0) / count;
    let mut choice = None;
    let track = theme::blend(p.panel, p.fg, 0.128);
    let track_rad = (r.h * 0.34).min(11.0);
    if p.solid {
        cv.rounded_ink(r, track_rad, track, 255);
        cv.ring_alpha(r, track_rad, 1.0, p.lg.ctrl_border(), 180);
    } else {
        cv.rounded(r, track_rad, track, 255);
        cv.push_glass(
            r,
            track_rad,
            GlassCorner::Squircle,
            GlassKind::Segment,
            2,
            track,
            0.34,
            0.0,
            0.0,
            0.0,
            0.90,
        );
    }

    let full_hit = cv.origin > 0.0;
    for (i, &label) in labels.iter().enumerate() {
        let item = if full_hit {
            let w = r.w / count;
            Rect::new(r.x + w * i as f32, r.y, w, r.h)
        } else {
            Rect::new(r.x + 3.0 + width * i as f32, r.y + 2.0, width, r.h - 4.0)
        };
        cv.register(item);
        let hover = item.contains(inp.mx, inp.my) && (!full_hit || inp.mx < item.x + item.w);
        let chosen = i == current;
        let vis = if full_hit { item.inflate(-2.0) } else { item };
        let vis_rad = (vis.h * 0.34).min(9.0);
        let fill = if chosen {
            if theme::is_dark(p.bg) {
                theme::blend(p.panel, p.fg, 0.25)
            } else {
                0xff_ffff
            }
        } else if hover {
            theme::blend(track, p.fg, 0.085)
        } else {
            track
        };
        if chosen || hover {
            let pill = if hover && inp.down && !p.still {
                vis.inflate(-0.75)
            } else {
                vis
            };
            if p.solid {
                cv.rounded_ink(pill, vis_rad, fill, 255);
            } else if chosen {
                cv.push_glass(
                    pill,
                    vis_rad,
                    GlassCorner::Squircle,
                    GlassKind::ActiveBlob,
                    2,
                    theme::blend(p.panel, p.accent, if p.lg.dark { 0.26 } else { 0.20 }),
                    0.46,
                    if hover { 1.0 } else { 0.0 },
                    if hover && inp.down { 1.0 } else { 0.0 },
                    1.0,
                    1.05,
                );
            } else {
                cv.rounded_ink(pill, vis_rad, p.fg, if inp.down { 34 } else { 18 });
            }
            if chosen {
                cv.rounded_ink(
                    Rect::new(
                        pill.x + pill.w * 0.35,
                        pill.y + pill.h - 2.6,
                        pill.w * 0.30,
                        1.8,
                    ),
                    0.9,
                    theme::legible(p.accent, &[fill]),
                    255,
                );
            }
        }
        let surf = p.lg.glass_surface(p.panel, fill, 0.42);
        let color = theme::legible(p.fg, &[surf, fill]);
        cv.text_clip(
            if chosen {
                Font::Semibold
            } else {
                Font::Regular
            },
            13.0,
            vis,
            color,
            label,
            true,
        );
        if hover && inp.clicked {
            choice = Some(i);
        }
    }
    choice
}

pub(super) fn rail_paint(p: Paint) -> Paint {
    if p.solid {
        return p;
    }
    if theme::is_dark(p.bg) {
        Paint {
            fg: 0xff_ffff,
            muted: 0xe7_e7ec,
            ok: 0xc2_ffe6,
            err: 0xff_e6e9,
            line: 0x53_535b,
            ..p
        }
    } else {
        Paint {
            fg: 0x0b_1628,
            muted: 0x16_2338,
            ok: 0x06_3f25,
            err: 0x66_0d1b,
            line: 0x80_94ac,
            ..p
        }
    }
}

pub(super) fn glyph(cv: &mut Canvas, page: Page, x: f32, y: f32, color: u32) {
    let mut path = |points: &[(f32, f32)]| {
        let points: Vec<_> = points.iter().map(|(a, b)| (x + a, y + b)).collect();
        cv.polyline(&points, 1.55, color, false);
    };
    match page {
        Page::Device => {
            for j in [0.0, 9.0] {
                for k in [0.0, 9.0] {
                    cv.ring(
                        Rect::new(x + 1.5 + j, y + 1.5 + k, 6.0, 6.0),
                        1.8,
                        1.35,
                        color,
                    );
                }
            }
        }
        Page::Pulse => path(&[
            (0.0, 9.0),
            (4.0, 9.0),
            (7.0, 2.0),
            (10.0, 16.0),
            (13.0, 6.0),
            (15.0, 9.0),
            (18.0, 9.0),
        ]),
        Page::Contacts => {
            path(&[
                (4.0, 11.0),
                (5.0, 14.0),
                (9.0, 17.0),
                (12.0, 17.0),
                (15.0, 14.0),
                (15.0, 8.0),
                (12.0, 7.0),
                (9.0, 7.0),
                (9.0, 3.0),
                (8.0, 2.0),
                (7.0, 2.0),
                (6.0, 3.0),
                (6.0, 11.0),
                (4.0, 9.0),
                (2.0, 9.0),
                (2.0, 10.0),
                (4.0, 12.0),
            ]);
            path(&[(2.0, 6.0), (2.0, 3.0), (4.0, 1.0)]);
            path(&[(12.0, 1.0), (13.0, 3.0), (13.0, 4.0)]);
        }
        Page::History => {
            path(&[
                (1.0, 7.0),
                (3.0, 4.0),
                (6.0, 2.0),
                (10.0, 2.0),
                (14.0, 4.0),
                (16.0, 8.0),
                (15.0, 12.0),
                (12.0, 15.0),
                (7.0, 16.0),
                (3.0, 14.0),
            ]);
            path(&[(1.0, 3.0), (1.0, 7.0), (5.0, 7.0)]);
            path(&[(9.0, 5.0), (9.0, 9.0), (12.0, 11.0)]);
        }
        Page::Output => {
            path(&[(2.0, 4.0), (6.0, 4.0), (9.0, 9.0), (13.0, 14.0), (16.0, 14.0)]);
            path(&[(2.0, 14.0), (6.0, 14.0), (12.0, 4.0), (16.0, 4.0)]);
            path(&[(14.0, 2.0), (16.0, 4.0), (14.0, 6.0)]);
            path(&[(14.0, 12.0), (16.0, 14.0), (14.0, 16.0)]);
        }
        Page::Alerts => {
            path(&[
                (2.0, 13.0),
                (4.0, 10.0),
                (4.0, 6.0),
                (5.0, 4.0),
                (7.0, 2.0),
                (11.0, 2.0),
                (13.0, 4.0),
                (14.0, 6.0),
                (14.0, 10.0),
                (16.0, 13.0),
                (2.0, 13.0),
            ]);
            path(&[(7.0, 16.0), (9.0, 17.0), (11.0, 16.0)]);
        }
        Page::Health => path(&[
            (9.0, 16.0),
            (2.0, 9.0),
            (1.0, 6.0),
            (2.0, 3.0),
            (5.0, 2.0),
            (7.0, 2.0),
            (9.0, 4.0),
            (11.0, 2.0),
            (13.0, 2.0),
            (16.0, 3.0),
            (17.0, 6.0),
            (16.0, 9.0),
            (9.0, 16.0),
        ]),
        Page::Studio => {
            path(&[
                (2.0, 16.0),
                (3.0, 11.0),
                (13.0, 1.0),
                (17.0, 5.0),
                (7.0, 15.0),
                (2.0, 16.0),
            ]);
            path(&[(11.0, 3.0), (15.0, 7.0)]);
        }
        Page::Faces => {
            cv.ring(Rect::new(x + 3.0, y + 3.0, 12.0, 12.0), 3.8, 1.6, color);
            cv.line(x + 6.0, y + 1.0, x + 12.0, y + 1.0, 1.5, color);
            cv.line(x + 6.0, y + 17.0, x + 12.0, y + 17.0, 1.5, color);
            cv.line(x + 9.0, y + 6.0, x + 9.0, y + 9.0, 1.5, color);
            cv.line(x + 9.0, y + 9.0, x + 11.0, y + 10.0, 1.5, color);
        }
        Page::Motion => {
            path(&[(8.0, 1.0), (8.0, 10.0), (16.0, 14.0)]);
            path(&[(1.0, 14.0), (8.0, 10.0)]);
            path(&[(5.0, 4.0), (8.0, 1.0), (11.0, 4.0)]);
            path(&[(4.0, 15.0), (1.0, 14.0), (2.0, 11.0)]);
            path(&[(13.0, 15.0), (16.0, 14.0), (15.0, 11.0)]);
        }
        Page::Media => {
            path(&[(6.0, 13.0), (6.0, 4.0), (15.0, 2.0), (15.0, 11.0)]);
            path(&[(6.0, 7.0), (15.0, 5.0)]);
            cv.dot(x + 4.0, y + 14.0, 2.55, color);
            cv.dot(x + 13.0, y + 12.0, 2.55, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn audio_glyph(
    cv: &mut Canvas,
    dir: crate::audio::Direction,
    enabled: bool,
    muted_slash: bool,
    x: f32,
    y: f32,
    color: u32,
    slash_color: u32,
) {
    let mut path = |points: &[(f32, f32)]| {
        let points: Vec<_> = points.iter().map(|(a, b)| (x + a, y + b)).collect();
        cv.polyline(&points, 1.55, color, false);
    };
    match dir {
        crate::audio::Direction::Speaker => {
            path(&[
                (2.5, 11.2),
                (2.6, 8.2),
                (3.8, 5.2),
                (6.2, 3.2),
                (9.0, 2.5),
                (11.8, 3.2),
                (14.2, 5.2),
                (15.4, 8.2),
                (15.5, 11.2),
            ]);
            for ear_x in [2.0, 12.2] {
                let ear = Rect::new(x + ear_x, y + 9.4, 3.8, 6.4);
                if enabled {
                    cv.rounded_ink(ear, 1.7, color, 255);
                } else {
                    cv.ring(ear, 1.7, 1.45, color);
                }
            }
        }
        crate::audio::Direction::Mic => {
            path(&[
                (4.2, 8.5),
                (4.5, 11.0),
                (6.3, 12.7),
                (9.0, 13.3),
                (11.7, 12.7),
                (13.5, 11.0),
                (13.8, 8.5),
            ]);
            let body = Rect::new(x + 6.4, y + 1.8, 5.2, 8.6);
            if enabled {
                cv.rounded_ink(body, 2.6, color, 255);
            } else {
                cv.ring(body, 2.6, 1.45, color);
            }
            cv.line(x + 9.0, y + 13.3, x + 9.0, y + 16.3, 1.55, color);
            cv.line(x + 6.0, y + 16.3, x + 12.0, y + 16.3, 1.55, color);
        }
    }
    if muted_slash {
        cv.line(x + 2.2, y + 2.2, x + 15.8, y + 15.8, 1.7, slash_color);
    }
}

impl UiState {
    pub(super) fn nav_target(&self) -> f32 {
        if self.expanded {
            return shell::center_y(self.page, self.rail_folded);
        }
        match self.page {
            Page::Pulse => 0.0,
            Page::Contacts => 1.0,
            Page::Output => 2.0,
            _ => 3.0,
        }
    }

    pub(super) fn draw_tabs(
        &mut self,
        cv: &mut Canvas,
        p: Paint,
        r: Rect,
        _: &AppSnapshot,
        inp: InputState,
    ) {
        let labels = ["Pulse", "Touch", "OSC", "Tools"];
        let pages = [Page::Pulse, Page::Contacts, Page::Output, Page::Device];
        let now = inp.now;
        let target = self.nav_target();
        let delta = now.saturating_duration_since(self.lens_at).as_secs_f32();
        self.lens_at = now;
        if p.still
            || self.focus.by_keyboard
            || self.lens_pos < 0.0
            || (target - self.lens_pos).abs() < 0.002
        {
            self.lens_pos = target;
        } else {
            self.lens_pos += (target - self.lens_pos) * (1.0 - (-36.0 * delta.min(0.038)).exp());
        }
        let left = r.x + 4.0;
        let width = (r.w - 8.0) / 4.0;
        let slider = Rect::new(left + self.lens_pos * width, r.y + 4.0, width, r.h - 8.0);
        let dark = theme::is_dark(p.bg);
        if p.solid {
            cv.rounded_ink(r, r.h * 0.5, p.raised, 255);
            cv.rounded_ink(
                slider,
                slider.h * 0.5,
                theme::blend(p.panel, p.fg, 0.16),
                255,
            );
        } else {
            cv.toolbar(r);
            cv.lens(slider, true);
        }
        let start = cv.controls.len();
        for (i, (page, label)) in pages.into_iter().zip(labels).enumerate() {
            let item = Rect::new(left + i as f32 * width, r.y + 4.0, width, r.h - 8.0);
            cv.register(item);
            let hover = item.contains(inp.mx, inp.my);
            if hover && i as f32 != target {
                cv.rounded_ink(item, item.h * 0.5, p.fg, if inp.down { 24 } else { 13 });
            }
            let ink = if dark { 0xff_ffff } else { 0x17_171a };
            let text_w = cv.measure(Font::Semibold, 14.0, label);
            let gx = (item.x
                + (item.w - text_w - 26.0 - if i == 3 { 10.0 } else { 0.0 }) * 0.5)
                .round();
            glyph(cv, page, gx, (item.y + item.h * 0.5 - 9.0).round(), ink);
            cv.text(
                Font::Semibold,
                14.0,
                gx + 26.0,
                item.y + (item.h - 14.0) * 0.5 - 0.5,
                ink,
                label,
            );
            if i == 3 {
                let x = gx + text_w + 31.0;
                let y = item.y + item.h * 0.5;
                cv.polyline(
                    &[(x, y - 1.0), (x + 3.5, y + 2.0), (x + 7.0, y - 1.0)],
                    1.45,
                    ink,
                    false,
                );
            }
            if i == 1 && self.settings.contact.active {
                cv.dot(item.x + item.w - 10.0, item.y + item.h * 0.5, 2.7, p.accent);
            }
            if hover && inp.clicked {
                self.commit_edit();
                if self.active_edit.is_some() {
                    continue;
                }
                if i == 3 {
                    self.overlay = Overlay::Tools;
                } else if self.page != page {
                    self.go(page);
                }
            }
        }
        let nav = cv.controls.split_off(start);
        self.header_controls = std::mem::replace(&mut cv.controls, nav);
    }
}
