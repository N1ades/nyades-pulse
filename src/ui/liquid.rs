//! Windows interpretation of a single floating navigation layer.
use super::*;

pub(super) fn muted_button(cv: &mut Canvas, p: Paint, r: Rect, label: &str) {
    let muted=if cv.glass[4]<0.4 {p.muted}else{theme::blend(p.muted,p.bg,0.10)};
    cv.text_clip(Font::Regular,14.,r,muted,label,true);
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
    let f = if on {
        theme::blend(p.raised,p.accent,0.12)
    } else if hover {
        theme::blend(p.raised, p.fg, 0.085)
    } else {
        p.raised
    };
    let part = if hover && inp.down && !p.still {
        r.inflate(-0.7)
    } else {
        r
    };
    cv.rounded(
        part,
        if cv.origin > 0. {
            8.
        } else {
            part.h.min(34.) * 0.42
        },
        f,
        255,
    );
    if on && (p.solid || cv.glass[4]<0.36) {
        cv.ring(
            part,
            if cv.origin > 0. {
                8.
            } else {
                part.h.min(34.) * 0.42
            },
            1.,
            p.accent,
        );
    }
    let col = theme::legible(p.fg,&[f]);
    let px=if r.h<34. || r.w<94. {13.}else{14.};
    let room=part.w-cv.measure(Font::Semibold,px,label);
    let mut title=part;
    if on && part.h>=22. {
        // A selected theme must not disappear along with the background fill.
        if room>=34. && part.h>=30. {
            let (x,y)=(part.x+8.,part.y+part.h/2.);
            cv.polyline(&[(x,y),(x+2.7,y+2.7),(x+8.,y-3.4)],1.8,col,false);
            title.x+=10.; title.w-=10.;
        } else {
            cv.line(part.x+part.w*0.36,part.y+part.h-3.,part.x+part.w*0.64,
                    part.y+part.h-3.,1.8,theme::blend(p.accent,col,0.39));
        }
    }
    cv.text_clip(if on{Font::Semibold}else{Font::Regular},px,title,col,label,true);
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
    let width=if cfg!(feature="rust-glass-ui") && cv.origin>0. {42.}else{34.};
    let sw = Rect::new(r.x + r.w - width, r.y + (r.h - 19.) / 2., width, 19.);
    let base = if on {
        p.accent
    } else if hover {
        theme::blend(p.panel, p.fg, 0.62)
    } else {
        theme::blend(p.panel, p.fg, 0.51)
    };
    let mut fill = base;
    for i in 1..=16 {
        if theme::ratio(fill, 0xffffff) >= 3.1 {
            break;
        }
        fill = theme::blend(base, 0, i as f32 / 16.);
    }
    // text_clip reserves 10 DIP itself. Keep even a compact On/Off
    // alongside the switch; the original row's hit area never moves.
    let label_r = Rect::new(r.x, r.y, r.w-width+6., r.h);
    cv.text_clip(
        Font::Semibold,
        14.,
        label_r,
        if on || hover { p.fg } else { p.muted },
        label,
        false,
    );
    #[cfg(feature = "rust-glass-ui")]
    if cv.mirror(crate::rust_layer::Control::Toggle {
        r: sw,
        on,
        color: if on { fill } else { p.accent },
    }) {
        return hover && inp.clicked;
    }
    cv.rounded(sw, 9.5, fill, 255);
    if hover && cfg!(feature="rust-glass-ui") && cv.glass[4]<0.36 {
        cv.ring(sw,9.5,if inp.down {2.} else {1.6},p.fg);
    }
    let x = if on { sw.x + sw.w - 9.5 } else { sw.x + 9.5 };
    cv.dot(
        x,
        sw.y + 9.5,
        8.9,
        if theme::ratio(fill, 0xffffff) < 3. {
            theme::ink(fill)
        } else {
            0xffffff
        },
    );
    cv.dot(
        x,
        sw.y + 9.5,
        if hover && inp.down && !p.still {
            8.6
        } else {
            7.95
        },
        0xffffff,
    );
    #[cfg(feature="rust-glass-ui")]
    if cv.split && cv.glass[4]<0.36 {
        cv.dot(x,sw.y+9.5,2.7,if on {p.accent}else{p.fg});
    }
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
    let width = (r.w - 6.) / count;
    let mut choice = None;
    let track = theme::blend(p.panel, p.fg, 0.128);
    #[cfg(feature = "rust-glass-ui")]
    let mirrored = cv.mirror(crate::rust_layer::Control::Segments {
        r,
        choice: current,
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        track,
    });
    #[cfg(not(feature = "rust-glass-ui"))]
    let mirrored = false;
    if !mirrored {
        cv.rounded(r, 8.5, track, 255);
    }
    for (i, &label) in labels.iter().enumerate() {
        // The hit region must not jump at the clear/solid/material boundary.
        // Inset only the fallback visual, not the registered segment cell.
        let full_hit=cfg!(feature="rust-glass-ui") && cv.origin>0.;
        let item = if mirrored || full_hit {
            let w = r.w / count;
            Rect::new(r.x + w * i as f32, r.y, w, r.h)
        } else {
            Rect::new(r.x + 3. + width * i as f32, r.y + 2., width, r.h - 4.)
        };
        cv.register(item);
        let hover = item.contains(inp.mx, inp.my) && (!(mirrored||full_hit) || inp.mx < item.x + item.w);
        let chosen = i == current;
        if mirrored {
            cv.text_clip(if chosen {Font::Semibold}else{Font::Regular},
                         13.5,item,p.fg,label,true);
            if hover && !chosen {
                cv.rounded(item.inflate(-3.),8.,p.fg,if inp.down {34}else{19});
            }
            if hover && inp.clicked {
                choice = Some(i);
            }
            continue;
        }
        let item=if full_hit {item.inflate(-2.)} else {item};
        let fill = if chosen {
            if theme::is_dark(p.bg) {
                theme::blend(p.panel, p.fg, 0.25)
            } else {
                0xffffff
            }
        } else if hover {
            theme::blend(track, p.fg, 0.075)
        } else {
            track
        };
        if chosen || hover {
            let item = if hover && inp.down && !p.still {
                item.inflate(-0.75)
            } else {
                item
            };
            cv.rounded(item, 6.6, fill, 255);
            if chosen {
                cv.rounded(
                    Rect::new(
                        item.x + item.w * 0.35,
                        item.y + item.h - 2.4,
                        item.w * 0.3,
                        1.8,
                    ),
                    0.9,
                    theme::legible(p.accent, &[fill]),
                    255,
                );
            }
        }
        let color = theme::legible(p.fg, &[fill]);
        cv.text_clip(
            if chosen {
                Font::Semibold
            } else {
                Font::Regular
            },
            13.,
            item,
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
            fg: 0xffffff,
            muted: 0xe7e7ec,
            ok: 0xc2ffe6,
            err: 0xffe6e9,
            line: 0x53535b,
            ..p
        }
    } else {
        Paint {
            fg: 0x0b1628,
            muted: 0x162338,
            ok: 0x063f25,
            err: 0x660d1b,
            line: 0x8094ac,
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
            for j in [0., 9.] {
                for k in [0., 9.] {
                    cv.ring(
                        Rect::new(x + 1.5 + j, y + 1.5 + k, 6., 6.),
                        1.8,
                        1.35,
                        color,
                    );
                }
            }
        }
        Page::Pulse => path(&[
            (0., 9.),
            (4., 9.),
            (7., 2.),
            (10., 16.),
            (13., 6.),
            (15., 9.),
            (18., 9.),
        ]),
        Page::Contacts => {
            path(&[
                (4., 11.),
                (5., 14.),
                (9., 17.),
                (12., 17.),
                (15., 14.),
                (15., 8.),
                (12., 7.),
                (9., 7.),
                (9., 3.),
                (8., 2.),
                (7., 2.),
                (6., 3.),
                (6., 11.),
                (4., 9.),
                (2., 9.),
                (2., 10.),
                (4., 12.),
            ]);
            path(&[(2., 6.), (2., 3.), (4., 1.)]);
            path(&[(12., 1.), (13., 3.), (13., 4.)]);
        }
        Page::History => {
            path(&[(1.,7.),(3.,4.),(6.,2.),(10.,2.),(14.,4.),(16.,8.),(15.,12.),(12.,15.),(7.,16.),(3.,14.)]);
            path(&[(1.,3.),(1.,7.),(5.,7.)]);
            path(&[(9.,5.),(9.,9.),(12.,11.)]);
        }
        Page::Output => {
            path(&[(2., 4.), (6., 4.), (9., 9.), (13., 14.), (16., 14.)]);
            path(&[(2., 14.), (6., 14.), (12., 4.), (16., 4.)]);
            path(&[(14., 2.), (16., 4.), (14., 6.)]);
            path(&[(14., 12.), (16., 14.), (14., 16.)]);
        }
        Page::Alerts => {
            path(&[
                (2., 13.),
                (4., 10.),
                (4., 6.),
                (5., 4.),
                (7., 2.),
                (11., 2.),
                (13., 4.),
                (14., 6.),
                (14., 10.),
                (16., 13.),
                (2., 13.),
            ]);
            path(&[(7., 16.), (9., 17.), (11., 16.)]);
        }
        Page::Health => path(&[
            (9., 16.),
            (2., 9.),
            (1., 6.),
            (2., 3.),
            (5., 2.),
            (7., 2.),
            (9., 4.),
            (11., 2.),
            (13., 2.),
            (16., 3.),
            (17., 6.),
            (16., 9.),
            (9., 16.),
        ]),
        Page::Studio => {
            path(&[
                (2., 16.),
                (3., 11.),
                (13., 1.),
                (17., 5.),
                (7., 15.),
                (2., 16.),
            ]);
            path(&[(11., 3.), (15., 7.)]);
        }
        Page::Faces => {
            cv.ring(Rect::new(x + 3., y + 3., 12., 12.), 3.8, 1.6, color);
            cv.line(x + 6., y + 1., x + 12., y + 1., 1.5, color);
            cv.line(x + 6., y + 17., x + 12., y + 17., 1.5, color);
            cv.line(x + 9., y + 6., x + 9., y + 9., 1.5, color);
            cv.line(x + 9., y + 9., x + 11., y + 10., 1.5, color);
        }
        Page::Motion => {
            path(&[(8.,1.), (8.,10.), (16.,14.)]);
            path(&[(1.,14.), (8.,10.)]);
            path(&[(5.,4.), (8.,1.), (11.,4.)]);
            path(&[(4.,15.), (1.,14.), (2.,11.)]);
            path(&[(13.,15.), (16.,14.), (15.,11.)]);
        }
        Page::Media => {
            path(&[(6., 13.), (6., 4.), (15., 2.), (15., 11.)]);
            path(&[(6., 7.), (15., 5.)]);
            cv.dot(x + 4., y + 14., 2.55, color);
            cv.dot(x + 13., y + 12., 2.55, color);
        }
    }
}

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
                    cv.rounded(ear, 1.7, color, 255);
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
                cv.rounded(body, 2.6, color, 255);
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
            Page::Pulse => 0.,
            Page::Contacts => 1.,
            Page::Output => 2.,
            _ => 3.,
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
            || self.lens_pos < 0.
            || (target - self.lens_pos).abs() < 0.002
        {
            self.lens_pos = target;
        } else {
            self.lens_pos += (target - self.lens_pos) * (1. - (-36. * delta.min(0.038)).exp());
        }
        let left = r.x + 4.;
        let width = (r.w - 8.) / 4.;
        let slider = Rect::new(left + self.lens_pos * width, r.y + 4., width, r.h - 8.);
        let dark = theme::is_dark(p.bg);
        if p.solid {
            cv.rounded(r, r.h * 0.5, p.raised, 255);
            cv.rounded(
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
            let item = Rect::new(left + i as f32 * width, r.y + 4., width, r.h - 8.);
            cv.register(item);
            let hover = item.contains(inp.mx, inp.my);
            if hover && i as f32 != target {
                cv.rounded(item, item.h * 0.5, p.fg, if inp.down { 24 } else { 13 });
            }
            let ink = if dark { 0xffffff } else { 0x17171a };
            let text_w = cv.measure(Font::Semibold, 14., label);
            let gx =
                (item.x + (item.w - text_w - 26. - if i == 3 { 10. } else { 0. }) * 0.5).round();
            glyph(cv, page, gx, (item.y + item.h * 0.5 - 9.).round(), ink);
            cv.text(
                Font::Semibold,
                14.,
                gx + 26.,
                item.y + (item.h - 14.) * 0.5 - 0.5,
                ink,
                label,
            );
            if i == 3 {
                let x = gx + text_w + 31.;
                let y = item.y + item.h * 0.5;
                cv.polyline(
                    &[(x, y - 1.), (x + 3.5, y + 2.), (x + 7., y - 1.)],
                    1.45,
                    ink,
                    false,
                );
            }
            // Small, truthfully scoped running indicators do not turn an
            // armed alert into a claim that the watch is currently connected.
            if i==1 && self.settings.contact.active {
                cv.dot(item.x + item.w - 10., item.y + item.h / 2., 2.7, p.accent);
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

    pub(super) fn appearance(&mut self, cv: &mut Canvas, p: Paint, m: Rect, inp: InputState) {
        cv.text(
            Font::Semibold,
            19.,
            m.x + 18.,
            m.y + 15.,
            p.fg,
            &format!("Appearance  ·  {}", self.settings.theme.name()),
        );
        let done = Rect::new(m.x + m.w - 94., m.y + 11., 78., 34.);
        if draw_btn(cv, p, done, "Done", true, false, inp) {
            self.overlay = Overlay::None;
            return;
        }
        let x = m.x + 18.;
        let width = m.w - 36.;
        let y = m.y + 56.;
        for (i, name) in NAMES.iter().take(6).enumerate() {
            let w = (width - 12.) / 3.;
            let r = Rect::new(
                x + (i % 3) as f32 * (w + 6.),
                y + (i / 3) as f32 * 40.,
                w,
                34.,
            );
            if selection(
                cv,
                p,
                r,
                name,
                usize::from(self.settings.theme.index) == i,
                inp,
            ) {
                self.settings.theme.index = i as u8;
            }
        }
        if selection(
            cv,
            p,
            Rect::new(x, y + 81., 94., 34.),
            "Custom",
            self.settings.theme.index == 6,
            inp,
        ) {
            self.settings.theme.index = 6;
        }
        for (i, lbl) in ["BG", "Panel", "Text", "Tint"].into_iter().enumerate() {
            let r = Rect::new(x + 103. + i as f32 * 56., y + 81., 51., 34.);
            let c = self.settings.theme.custom[i];
            cv.register(r);
            // The swatch and its label have separate roles. The chosen
            // color no longer determines contrast of the word above it.
            cv.rounded(r,10.,p.raised,255);
            if r.contains(inp.mx,inp.my) {cv.ring(r,10.,1.3,p.accent);}
            let row=Rect::new(r.x,r.y-3.5,r.w,r.h);
            cv.text_clip(Font::Semibold,12.5,row,p.fg,lbl,true);
            cv.line(r.x+12.,r.y+r.h-6.,r.x+r.w-12.,r.y+r.h-6.,2.35,c);
            if inp.clicked && r.contains(inp.mx, inp.my) {
                self.overlay = Overlay::ColorPicker(i);
                return;
            }
        }
        let y = y + 132.;
        let shift = self.settings.theme.hue_shift;
        cv.text(Font::Semibold, 16., x, y + 7., p.fg, "Hue shift");
        cv.text(
            Font::Semibold,
            16.,
            x + 98.,
            y + 7.,
            theme::blend(p.accent,p.fg,0.3),
            &format!("{shift:+}°"),
        );
        if draw_btn(
            cv,
            p,
            Rect::new(x + width - 93., y, 93., 32.),
            "Reset hue",
            false,
            false,
            inp,
        ) {
            self.settings.theme.hue_shift = 0;
        }
        let rail = Rect::new(x + 7., y + 38., width - 14., 34.);
        cv.register(rail);
        let accent = self.settings.theme.original()[3];
        let flat = theme::hue(accent, 1) == accent || accent == 0xffffff || accent == 0;
        let thin = cfg!(feature="rust-glass-ui") && cv.glass[4]<0.36;
        for i in 0..180 {
            let c = theme::hue(if flat { 0x6ddbd9 } else { accent }, i * 2 - 180);
            cv.fill(
                Rect::new(
                    rail.x + rail.w * f32::from(i) / 180.,
                    rail.y + if thin {16.}else{13.},
                    rail.w / 180. + 0.2,
                    if thin {2.}else{8.},
                ),
                c,
                255,
            );
        }
        let cx = rail.x + rail.w * (f32::from(shift) + 180.) / 360.;
        cv.dot(cx, rail.y + 17., 11., p.fg);
        cv.dot(cx, rail.y + 17., 8., p.bg);
        // The narrow gradient is semantic ink. Put the thumb's outline
        // above it as well; otherwise the strip crosses the knob at 100%.
        cv.ring(Rect::new(cx-9.5,rail.y+7.5,19.,19.),9.5,2.,p.fg);
        cv.ring(Rect::new(cx-7.5,rail.y+9.5,15.,15.),7.5,1.8,p.bg);
        cv.dot(cx, rail.y + 17., if thin {2.5}else{6.}, p.accent);
        if self.focus.focused(rail) && let Some(max)=self.focus.endpoint {
            self.settings.theme.hue_shift=if max {180}else{-180};
        }
        if self.focus.focused(rail) && self.focus.nudge != 0 {
            self.settings.theme.hue_shift = (shift + i16::from(self.focus.nudge)).clamp(-180, 180);
        }
        if inp.pressed && rail.contains(inp.mx, inp.my) {
            self.drag_slider = Some("hue");
        }
        if inp.down && self.drag_slider == Some("hue") {
            self.settings.theme.hue_shift =
                (((inp.mx - rail.x) / rail.w).clamp(0., 1.) * 360. - 180.).round() as i16;
        }
        cv.fill(Rect::new(x, y + 80., width, 1.), p.line, 255);
        if toggle(
            cv,
            p,
            Rect::new(x, y + 91., width, 38.),
            "Reduce transparency",
            self.settings.theme.reduce_transparency,
            inp,
        ) {
            // Forced solid is a rendering fallback, not a saved preference.
            self.settings.theme.reduce_transparency = !self.settings.theme.reduce_transparency;
        }
        if toggle(
            cv,
            p,
            Rect::new(x, y + 130., width, 38.),
            if cv.accessibility.still || cv.accessibility.high_contrast {"Reduce motion · Windows"}else{"Reduce motion"},
            self.settings.theme.reduce_motion,
            inp,
        ) {
            self.settings.theme.reduce_motion = !self.settings.theme.reduce_motion;
        }
        let rail = Rect::new(x, y + 181., width, 39.);
        if p.solid {
            let saved=format!("Background opacity  ·  {}% saved",self.settings.theme.background_opacity);
                muted_button(cv, p, rail, &saved);
        } else {
            let mut value = f32::from(self.settings.theme.background_opacity);
            let text = format!("{value:.0}%");
            if self.slider(
                cv,
                p,
                "opacity",
                rail,
                "Background opacity",
                &text,
                &mut value,
                if cfg!(feature="rust-glass-ui"){0.}else{20.},
                100.,
                inp,
            ) {
                self.settings.theme.background_opacity = value.round() as u8;
            }
        }
        let opacity=self.settings.theme.background_opacity;
        let blur=self.settings.theme.background_blur;
        let blur_track=Rect::new(x,y+231.,width,39.);
        let paused=p.solid || opacity==100;
        if paused {
            cv.text(Font::Semibold,13.,x+10.,blur_track.y+11.,p.muted,"Background blur");
            let label=format!("Paused   ·   {blur}%");
            let w=cv.measure(Font::Semibold,13.,&label);
            cv.text(Font::Semibold,13.,x+width-10.-w,blur_track.y+11.,p.muted,&label);
        } else {
            let mut value=f32::from(blur);
            if self.slider(cv,p,"blur",blur_track,"Background blur","",&mut value,0.,100.,inp){
                self.settings.theme.background_blur=value.round() as u8;
            }
        }
        let hint=if cv.accessibility.high_contrast {"Windows high contrast. Effects are paused."}
            else if cv.accessibility.solid {"Transparency is turned off in Windows."}
            else if p.solid && !self.settings.theme.reduce_transparency {"Glass unavailable. Your choices are saved."}
            else if p.solid {"Turn off Reduce transparency to adjust blur."}
            else if opacity==100 {"Lower opacity to see blur behind the window."}
            else if self.settings.theme.background_blur==0 {"Window content behind Pulse stays sharp."}
            else if opacity==0 {"No fill. Only the background is blurred."}
            else {"Blur softens other windows, not Pulse controls."};
        cv.text_clip(Font::Regular,13.,Rect::new(x,y+280.,width,29.),p.muted,hint,false);

        // Separate from Reset hue. Only restore the appearance, never the
        // entire settings object. Keep an undo option until the next edit.
        let defaults = theme::Theme::default();
        if self.settings.theme != defaults { self.appearance_undo = None; }
        let reset = Rect::new(x,y+317.,166.,36.);
        let undo = Rect::new(x+width-82.,reset.y,82.,reset.h);
        if draw_btn(cv,p,reset,"Reset appearance",false,false,inp) {
            if self.settings.theme != defaults {
                self.appearance_undo = Some(self.settings.theme);
                self.settings.theme = defaults;
            }
        } else if let Some(previous) = self.appearance_undo
            && draw_btn(cv,p,undo,"Undo",false,false,inp)
        {
            self.settings.theme = previous;
            self.appearance_undo = None;
        }
    }
}
