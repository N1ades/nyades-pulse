//! rust-glass 0.4.0, used directly as the GPU renderer. The native host is the
//! sole event dispatcher. These are paint intents, not a second application
//! model. Re-layout is allowed to replay painting but never Pulse actions.
use crate::canvas::{Canvas, Rect as Box2};
use rust_glass::{headless::Headless, input::Event, prelude::*};
use std::time::Instant;

/// One bounded chart snapshot; pointer movement doesn't rasterize the
/// gradient and stroke again. Never cache ink, overlays or the inspection lens.
#[derive(Default)]
pub(crate) struct PlotCache {
    pub key: [u32; 7],
    pub samples: Vec<(u16, u16)>,
    pub image: Vec<u32>,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Control {
    Button {
        r: Box2,
        primary: bool,
    },
    Toggle {
        r: Box2,
        on: bool,
        color: u32,
    },
    Segments {
        r: Box2,
        choice: usize,
        labels: Vec<String>,
        track: u32,
    },
}
impl Canvas {
    pub(crate) fn mirror(&mut self, control: Control) -> bool {
        // Dense legacy pages retain their existing drawing and stable hit
        // boxes. No transient widget can steal a click from a popover.
        if self.origin == 0.
            || self.glass[18] > 0.5
            || self.glass[4] < 0.36
            || !matches!(self.glass[21] as u32, 2 | 3)
            || self.in_popup
            || self.rg_fallback
        {
            return false;
        }
        self.mirrors.push(control);
        true
    }
}
fn geometry(mut m: Material, on: bool) -> Material {
    if !on {
        m.refraction = 0.;
        m.outer_refraction = 0.;
        m.pinch = 0.;
        m.dispersion = 0.;
        m.corner_dispersion = 0.;
        m.magnify = 1.;
    }
    m
}
fn upload(scene: &[u32]) -> Vec<u8> {
    // Only the opaque, straight-sRGB scene reaches add_image. The separate
    // foreground alpha plane is never copied into the refracted material.
    let mut rgba = Vec::with_capacity(scene.len() * 4);
    for &px in scene {
        let [b, g, r, _] = px.to_le_bytes();
        rgba.extend_from_slice(&[r, g, b, 255]);
    }
    rgba
}

struct PaintFrame<'a> {
    image: Option<ImageId>,
    paper: Color,
    cv: &'a Canvas,
    p: &'a [f32; 24],
}
impl PaintFrame<'_> {
    fn chrome(&self, ctx: &mut Context, anchor: Vec2, down: bool) {
        let u = self.p;
        let active = u[5] > 0.5;
        let motion = u[23] > 0.5 && active && !self.cv.rg_blocked;
        let solid = u[18] > 0.5 || u[4] <= 0.;
        let dark = u[3] > 0.5;
        let accent = ctx.theme.accent;
        // Dock the material to the window, not inside a floating card.
        // Its leading corners run off canvas. Content can flow beneath it.
        let rail=rect(-20.,0.,260.,700.);
        let has_detail=matches!(u[21] as u32,2|3)||(u[21]==1. && !self.cv.rg_blocked);
        let detail=has_detail.then_some(rect(571.,16.,222.,38.));
        let audio = rect(816., 16., 82., 38.);
        let tools = rect(908., 16., 200., 38.);
        let panel = if dark {
            Color::hex(0x19191d)
        } else {
            Color::hex(0xeff0f4)
        };
        let selected=if dark{Color::hex(0x3c3d44)}else{Color::hex(0xd8dbe2)};
        let target = u[6];
        let id = Id::new("pulse-sidebar");
        if !motion || solid {
            ctx.set(id.with("lift"), rust_glass::animation::Spring::new(0.));
        }
        let s = if motion && !solid {
            ctx.animate_vec2(
                id.with("selection"),
                vec2(120., target),
                Tuning::new(0.20, 0.90),
            )
        } else {
            ctx.set(
                id.with("selection"),
                rust_glass::animation::Spring2d::new(vec2(120., target)),
            );
            rust_glass::animation::Spring2d::new(vec2(120., target))
        };
        let row = Rect::from_center_size(s.value(), vec2(216., 33.));
        if solid {
            let mut p = ctx.background();
            p.fill(rail,20.,panel);
            p.fill(row,11.,selected);
            p.fill(tools,Corner::Capsule,panel);
            p.fill(audio,Corner::Capsule,panel);
            if let Some(q)=detail {p.fill(q,Corner::Capsule,panel);}
            return;
        }
        let rail_hot = motion && rail.contains(anchor);
        let light = if rail_hot {
            if down { 0.95 } else { 0.28 }
        } else {
            0.
        };
        let mut field = Glass::new(rail, 20., ctx.theme.regular).glow(anchor,light);
        field.material.tint=Some(panel.alpha(if dark {0.33}else{0.25}));
        field.material.rim*=0.80;
        field.material.shadow*=0.73;
        ctx.prepare_glass(id, &mut field, false);
        // Keep text appearance stable even during an instantaneous theme change.
        field.darkness = u[3];
        if !active {
            field.material.rim *= 0.58;
            field.material.shadow *= 0.60;
        }
        ctx.background().glass(&field);
        let over = motion && tools.contains(anchor);
        let mut tool = Glass::new(tools, Corner::Capsule, ctx.theme.regular).glow(
            anchor,
            if over {
                if down { 1. } else { 0.36 }
            } else {
                0.
            },
        );
        ctx.prepare_glass(Id::new("toolbar"), &mut tool, false);
        tool.darkness = u[3];
        if !active {
            tool.material.rim *= 0.62;
        }
        ctx.background().glass(&tool);
        let over_audio = motion && audio.contains(anchor);
        let mut audio_glass = Glass::new(audio, Corner::Capsule, ctx.theme.regular).glow(
            anchor,
            if over_audio {
                if down { 1. } else { 0.36 }
            } else {
                0.
            },
        );
        ctx.prepare_glass(Id::new("audio_bar"), &mut audio_glass, false);
        audio_glass.darkness = u[3];
        if !active {
            audio_glass.material.rim *= 0.62;
        }
        ctx.background().glass(&audio_glass);
        if let Some(q)=detail {
            let hot=motion && q.contains(anchor);
            let area=if hot && down {q.scale_from_center(0.985,0.963)}else{q};
            let mut plate=Glass::new(area,Corner::Capsule,ctx.theme.regular)
                .glow(anchor,if hot {if down {0.74}else{0.19}}else{0.});
            ctx.prepare_glass(Id::new("context"),&mut plate,false);
            plate.darkness=u[3];
            plate.material.rim*=if active {0.72}else{0.39};
            ctx.background().glass(&plate);
        }

        // At rest selection is a tint within the single navigation surface.
        // On press or in transit it briefly lifts as rust-glass's own BLOB.
        let pressed = rail_hot && down && row.contains(anchor);
        let lift = if motion {
            ctx.animate_bool(id.with("lift"), pressed, Tuning::PRESS)
                .clamp(0., 1.)
                .max((s.velocity().y.abs() / 900.).min(0.93))
        } else {
            0.
        };
        let mut p = ctx.background();
        p.fill(
            row,
            11.,
            selected.alpha(0.92-0.42*lift),
        );
        if lift > 0.01 {
            let mut bubble = Glass::new(
                row.scale_from_center(1. + 0.010 * lift, 1. + 0.073 * lift),
                12.,
                geometry(Material::BLOB, u[16] > 0.5),
            )
            .darkness(u[3])
            .presence(lift);
            bubble.material.tint = Some(accent.alpha(0.08));
            p.glass(&bubble);
        }
        if u[14] > 0. {
            let uv = vec2(u[12], u[13]);
            let reader = Rect::from_center_size(uv, Vec2::splat(u[14] * 2.));
            let m = geometry(Material::LENS, u[16] > 0.5);
            let focus = Glass::new(reader, Corner::Capsule, m).darkness(u[3]).glow(
                anchor,
                if motion && reader.contains(anchor) {
                    0.17
                } else {
                    0.
                },
            );
            p.glass(&focus);
        }
    }

    fn controls(&self, ctx: &mut Context) {
        for (i, c) in self.cv.mirrors.iter().enumerate() {
            let r = match c {
                Control::Button { r, .. }
                | Control::Toggle { r, .. }
                | Control::Segments { r, .. } => r,
            };
            let mut box2 = rect(r.x + self.cv.origin, r.y, r.w, r.h);
            let id = Id::new((self.p[21] as u32, i, r.x.to_bits(), r.y.to_bits()));
            match c {
                Control::Button { primary, .. } => {
                    // Pulse lays out localized ink on the final, unfiltered plane.
                    ctx.theme.control_height = r.h;
                    // Upstream tinted glass is translucent. Select the resting
                    // ink once and reserve contrast for its lifted/hovered state.
                    let rgb = |c: f32| (c * 255.).round().clamp(0., 255.) as u32;
                    let raw = (rgb(self.p[8]) << 16) | (rgb(self.p[9]) << 8) | rgb(self.p[10]);
                    let tint = if crate::theme::ink(raw) == 0xffffff {
                        ctx.theme.accent.lerp(Color::BLACK, 0.42)
                    } else {
                        ctx.theme.accent.lerp(Color::WHITE, 0.36)
                    };
                    region(ctx, id, box2, |ui| {
                        let b = Button::new("").width(r.w);
                        let _ = ui.add(if *primary { b.tinted(tint) } else { b });
                    });
                }
                Control::Toggle { on, color, .. } => {
                    let k = 0.70;
                    box2 = Rect::from_min_size(
                        vec2(box2.right() - 60. * k, box2.center().y - 13.5 * k - 2.),
                        vec2(60. * k, 27. * k + 4.),
                    );
                    // A neutral base under the stock 15% / 22% fill stops
                    // the white thumb disappearing on light or selected rows.
                    let track = Rect::from_center_size(box2.center(), vec2(60. * k, 27. * k))
                        .snap(ctx.pixels_per_point);
                    let base = if ctx.theme.dark { 0x393a42 } else { 0x777b83 };
                    ctx.background()
                        .fill(track, Corner::Capsule, Color::hex(base));
                    let mut mirror = *on;
                    region(ctx, id, box2, |ui| {
                        let _ = ui.add(Toggle::new(&mut mirror).scale(k).tint(Color::hex(*color)));
                    });
                }
                Control::Segments {
                    choice,
                    labels,
                    track,
                    ..
                } => {
                    // The document owns quiet, matte selectors. One thumb, not
                    // a stack of three lenses; release is still owned by Pulse.
                    let d=ctx.theme.dark;
                    let units=labels.len().max(1) as f32;
                    let u=box2.width()/units;
                    let x=box2.left()+*choice as f32*u+u*0.5;
                    let y=box2.center().y;
                    let hot=ctx.input.pointer.is_some_and(|p|box2.contains(p));
                    let down=hot && ctx.input.down && self.p[23]>0.5;
                    let inset=if down {3.75}else{2.8};
                    let thumb=Rect::from_center_size(vec2(x,y),
                        vec2(u-2.*inset,r.h-2.*inset));
                    let selected=if d {Color::hex(0x48494f)}else{Color::WHITE};
                    let muted=if d {Color::hex(0x242529)}else{Color::hex(*track)};
                    let mut surface=ctx.background();
                    surface.fill(box2,11.,muted);
                    surface.fill(thumb,8.2,selected);
                }
            }
        }
    }
}

impl App for PaintFrame<'_> {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        let area = ctx.screen;
        ctx.background().fill(area, 0., self.paper);
        if let Some(id) = self.image {
            ctx.background()
                .image(area, 0., id, rect(0., 0., 1., 1.), Color::WHITE);
        } else if self.p[22] > 0. {
            let item = rect(264., self.p[22], 252., 36.);
            let c=if ctx.theme.dark {Color::hex(0x34353a)}else{Color::hex(0xe1e3e8)};
            ctx.background().fill(item, 10., c);
        }
        let cursor = ctx.input.pointer.unwrap_or(vec2(-300., -300.));
        let down = ctx.input.down;
        self.chrome(ctx, cursor, down);
        // Controller already committed or declined the release; never let a
        // native paint mirror flip the model, even during a repeated layout.
        ctx.input.released = false;
        self.controls(ctx);
    }
}

#[derive(Default)]
pub(crate) struct Engine {
    state: Option<Box<Layer>>,
    pub(crate) repaint: bool,
    pub(crate) uploads: u32,
    pub(crate) steps: u32,
    pub(crate) readbacks: u32,
    pub(crate) last_gpu_ms: Option<f32>,
    pub(crate) latest: String,
}
struct Layer {
    h: Headless,
    dim: (u32, u32, u32),
    saved: Vec<u32>,
    image: Option<ImageId>,
    last: Instant,
    prev: [f32; 24],
    blocked: bool,
    prior: Vec<Control>,
    pixels: Vec<u8>,
}
impl Engine {
    pub(crate) fn draw(
        &mut self,
        back: &[u32],
        cv: &Canvas,
        u: &[f32; 24],
    ) -> Result<&[u8], String> {
        let (w, h) = (u[0] as u32, u[1] as u32);
        if back.len() != w as usize * h as usize || back.is_empty() {
            return Err("Bad app texture".to_owned());
        }
        let dim = (w, h, u[2].to_bits());
        if self.state.as_ref().is_none_or(|s| s.dim != dim) {
            let host = Headless::new(w, h, u[2])?;
            self.state = Some(Box::new(Layer {
                h: host,
                dim,
                saved: Vec::new(),
                image: None,
                last: Instant::now(),
                prev: [-1.; 24],
                blocked:false,
                prior: Vec::new(),
                pixels: Vec::new(),
            }));
            self.repaint = true;
        }
        let s = self.state.as_mut().ok_or("GPU layer unavailable")?;
        let native = &mut s.h;
        let solid = u[18] > 0.5 || u[4] <= 0.;
        let motion = u[23] > 0.5 && u[5] > 0.5 && !solid;
        let clip = (u[21] == 1. || u[21] == 2.) && u[4] >= 0.36;
        let backdrop = Color::hex(back[0]);
        let changed = if clip {
            if s.image.is_some() && s.saved == back {
                false
            } else {
                if let Some(old) = s.image.take() {
                    native.ctx.remove_image(old);
                }
                s.image = Some(native.ctx.add_image(w, h, upload(back)));
                s.saved.clear();
                s.saved.extend_from_slice(back);
                self.uploads += 1;
                true
            }
        } else {
            // Keep at most one chart or avatar for re-entry. Other pages are a
            // fill and selection, never an ever-growing list of images.
            native.ctx.clear_color != backdrop
        };
        let mut events = Vec::with_capacity(3);
        let cursor =
            motion && !cv.rg_blocked && u[20] >= 0. && u[19] >= 0. && u[20] < 1220. && u[19] < 700.;
        let pressed = cursor && cv.rg_down;
        let point = vec2(u[20], u[19]);
        if native.ctx.input.focused != (u[5] > 0.5) {
            events.push(Event::Focus(u[5] > 0.5));
        }
        if cursor && native.ctx.input.pointer != Some(point) {
            events.push(Event::PointerMoved(point));
        }
        if pressed != native.ctx.input.down {
            events.push(if pressed {
                Event::PointerDown
            } else {
                Event::PointerUp
            });
        }
        if !cursor && native.ctx.input.pointer.is_some() {
            events.push(Event::PointerLeft);
        }
        if !self.repaint
            && !changed
            && events.is_empty()
            && s.blocked == cv.rg_blocked
            && s.prev == *u
            && s.prior == cv.mirrors
            && !s.pixels.is_empty()
        {
            return Ok(&s.pixels);
        }
        native.ctx.clear_color = backdrop;
        let theme = &mut native.ctx.theme;
        theme.dark = u[3] > 0.5;
        theme.accent = Color::rgb(u[8], u[9], u[10]);
        theme.glass_tint = (u[4] * 0.5).clamp(0., 1.);
        theme.reduce_transparency = solid;
        theme.reduce_motion = !motion;
        theme.adaptive = false;
        theme.regular = geometry(Material::REGULAR, u[16] > 0.5);
        theme.lens = geometry(Material::LENS, u[16] > 0.5);
        theme.blob = geometry(Material::BLOB, u[16] > 0.5);
        theme.blob_labels = geometry(Material::BLOB_LABELS, u[16] > 0.5);
        native.ctx.set_tilt(if cursor {
            vec2(
                (point.x / 1220. - 0.5) * 0.24,
                (point.y / 700. - 0.5) * 0.22,
            )
        } else {
            Vec2::ZERO
        });
        let mut frame = PaintFrame {
            image: if clip { s.image } else { None },
            paper: backdrop,
            cv,
            p: u,
        };
        let now = Instant::now();
        let delta = if u[17] > 0.5 {
            1. / 60.
        } else {
            now.saturating_duration_since(s.last)
                .as_secs_f64()
                .clamp(1. / 240., 1. / 24.)
        };
        s.last = now;
        native.step(&mut frame, delta, &events);
        self.steps += 1;
        s.pixels = native.pixels();
        self.readbacks += 1;
        if s.pixels.len() != back.len() * 4 {
            return Err("rust-glass readback unavailable".into());
        }
        self.repaint = motion && native.ctx.wants_repaint();
        let g = native.info.gpu;
        self.last_gpu_ms = g.gpu_ms_last;
        if u[17] > 0.5 || self.latest.is_empty() {
            self.latest = format!(
                "{} · {:?} · passes={} glasses={} redraw={}",
                native.describe(),
                g.quality,
                g.passes,
                g.glasses,
                g.redrawn_px
            );
        }
        s.blocked=cv.rg_blocked;
        s.prev = *u;
        s.prior.clone_from(&cv.mirrors);
        Ok(&s.pixels)
    }
}
#[cfg(test)]
mod tests;
