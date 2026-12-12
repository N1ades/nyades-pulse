//! A single refractive surface for each navigation region. Geometry follows a
//! rounded signed-distance field. The selected piece samples the *original*
//! scene, not another lens. Only small strips outside content are cached.
//!
//! The refracted pattern is generated locally. Desktop transparency is genuine
//! source-over composition by Windows; the app never reads desktop pixels.
use super::{Canvas, Rect};
use crate::theme::{hue, is_dark};

#[derive(Clone, Copy, PartialEq, Default)]
struct Key {
    width: u32,
    height: u32,
    scale: f32,
    bg: u32,
    base: u32,
    tint: u32,
    opacity: u8,
    side: bool,
}

#[derive(Default)]
pub(super) struct Cache {
    key: Key,
    strips: Vec<Tile>,
    nav: Option<Tile>,
    selected: Option<Tile>,
}

#[derive(Default)]
struct Tile {
    bounds: Rect,
    x: usize,
    y: usize,
    width: usize,
    data: Vec<u32>,
}

impl Tile {
    fn new(k: Key, bounds: Rect, mut sample: impl FnMut(f32, f32) -> u32) -> Self {
        let scale = k.scale;
        let x = (bounds.x * scale).floor().clamp(0., k.width as f32) as usize;
        let y = (bounds.y * scale).floor().clamp(0., k.height as f32) as usize;
        let right = ((bounds.x + bounds.w) * scale)
            .ceil()
            .clamp(0., k.width as f32) as usize;
        let bottom = ((bounds.y + bounds.h) * scale)
            .ceil()
            .clamp(0., k.height as f32) as usize;
        let width = right.saturating_sub(x);
        let mut data = Vec::with_capacity(width * bottom.saturating_sub(y));
        for py in y..bottom {
            let fy = (py as f32 + 0.5) / scale;
            for px in x..right {
                data.push(sample((px as f32 + 0.5) / scale, fy));
            }
        }
        Self {
            bounds,
            x,
            y,
            width,
            data,
        }
    }
    fn draw(&self, pixels: &mut [u32], stride: usize, masked: bool) {
        if self.width == 0 {
            return;
        }
        for (dy, src) in self.data.chunks_exact(self.width).enumerate() {
            let start = (self.y + dy) * stride + self.x;
            let Some(dest) = pixels.get_mut(start..start + self.width) else {
                continue;
            };
            if masked {
                for (d, s) in dest.iter_mut().zip(src.iter().copied()) {
                    if s != 0 {
                        *d = s;
                    }
                }
            } else {
                dest.copy_from_slice(src);
            }
        }
    }
}

#[inline]
fn mix(a: u32, b: u32, frac: f32) -> u32 {
    let n = (frac.clamp(0., 1.) * 256.) as u32;
    let m = 256 - n;
    let pair = (((a & 0xff00ff) * m + (b & 0xff00ff) * n) >> 8) & 0xff00ff;
    pair | ((((a & 0xff00) * m + (b & 0xff00) * n) >> 8) & 0xff00)
}
#[inline]
fn alpha(c: u32, a: f32) -> u32 {
    (c & 0xffffff) | ((a.clamp(1., 255.) as u32) << 24)
}

#[inline]
fn bloom(v: f32) -> f32 {
    1. / (1. + v * v)
}
#[inline]
fn smooth(v: f32) -> f32 {
    let u = v.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

// Signed distance + outward normal. The bevel has finite shoulders on the
// straight edges too, not only on corners.
fn field(r: Rect, rad: f32, x: f32, y: f32) -> (f32, f32, f32) {
    let px = x - r.x - r.w * 0.5;
    let py = y - r.y - r.h * 0.5;
    let a = px.abs() - r.w * 0.5 + rad;
    let b = py.abs() - r.h * 0.5 + rad;
    if a <= 0. || b <= 0. {
        if a > b {
            return (rad - a, px.signum(), 0.);
        }
        return (rad - b, 0., py.signum());
    }
    let len = (a * a + b * b).sqrt();
    (rad - len, (px.signum() * a) / len, (py.signum() * b) / len)
}

struct Scene {
    k: Key,
    dark: bool,
    water: u32,
    violet: u32,
    light: u32,
    nav: Rect,
    side: Rect,
}

impl Scene {
    fn new(k: Key) -> Self {
        let dark = is_dark(k.bg);
        let w = k.width as f32 / k.scale;
        let h = k.height as f32 / k.scale;
        let tint = hue(k.tint, 18);
        let water = mix(tint, if dark { 0x289dd6 } else { 0x7dbaff }, 0.22);
        let violet = mix(
            hue(k.tint, 87),
            if dark { 0x765ae8 } else { 0xbe91e2 },
            0.31,
        );
        Self {
            k,
            dark,
            water,
            violet,
            light: mix(tint, 0xffffff, 0.82),
            nav: Rect::new(16., 54., w - 32., 50.),
            side: Rect::new(16., 114., 254., h - 158.),
        }
    }
    // A single, asymmetric silk fold sweeping from the lower left through
    // the navigation. Its crest is still traceable through refracted glass.
    fn fabric(&self, x: f32, y: f32, blur: f32) -> u32 {
        let u = x / 980.;
        let v = y / 700.;
        let a = 0.5 + 0.5 * ((u * 4.8 + v * 1.6) - 1.12).sin();
        let base = if self.dark {
            mix(self.k.bg, 0x151838, 0.26)
        } else {
            mix(self.k.bg, 0xc3d0fb, 0.18)
        };
        let top = 73. - 65. * (u * 7.7 - 0.66).sin();
        let arc = 455. - 1090. * u + 538. * u * u + 41. * (u * 9.7 - 0.47).sin();
        let d = (y - arc) * 0.66;
        let f = y - top;
        let shade = mix(self.water, self.violet, 0.10 + 0.78 * a);
        let mut c = mix(base, shade, (0.22 + 0.15 * a) * bloom(d / 208.));
        let bend = bloom((d - 5.) / 71.) * smooth((d + 26. + blur) / (32. + blur));
        let pearl = bloom((d + 7.) / (5. + blur)) * (1. - blur * 0.065);
        let line = bloom((d + 12.) / (1.65 + blur)) * (1. - blur * 0.083);
        let side = mix(self.violet, self.water, smooth(0.25 + v * 1.10));
        c = mix(c, side, 0.69 * bend);
        c = mix(c, self.light, 0.53 * pearl + 0.25 * line);
        let corona = 0.9 * bloom((x - 576.) / 219.) + 0.20 * bloom((x - 82.) / 100.);
        let arc_light = bloom(f / (4.8 + blur)) * smooth((f + 5. + blur) / (8. + blur));
        let ridge = bloom((f + 4.) / (1.5 + blur)) * (1. - 0.085 * blur);
        let ocean = mix(self.water, self.violet, smooth((x - 504.) / 346.));
        c = mix(
            c,
            ocean,
            corona * (0.66 * bloom((f + 16.) / 54.) + 0.23 * arc_light),
        );
        c = mix(c, self.light, corona * (0.32 * arc_light + 0.4 * ridge));
        let lower = 0.38 * bloom((x - 110.) / 122.) * bloom((y - 525.) / 95.);
        c = mix(c, self.violet, lower);
        // Keep the title, link status and footer low-frequency and legible.
        let title = (1. - smooth((y - 24.) / 33.)) * (1. - smooth((x - 334.) / 103.));
        let bottom = smooth((y - 635.) / 32.);
        mix(c, base, 0.91 * title.max(bottom))
    }

    fn backdrop(&self, x: f32, y: f32) -> u32 {
        let mut c = self.fabric(x, y, 0.);
        let a = f32::from(self.k.opacity) * 2.55;
        let title = (1. - smooth((y - 34.) / 23.)) * (1. - smooth((x - 350.) / 74.));
        let footer = smooth((y - 645.) / 20.);
        let mut opacity = a + (255. - a) * title.max(footer);
        // Soft contact shadow remains visible against either desktop tone.
        let navigation = y < 109.;
        let radius = if navigation { 25. } else { 26. };
        if !navigation && y < 124. {
            let (nav_d, _, _) = field(self.nav, 25., x - 0.7, y - 4.);
            let weight = 0.46 * smooth((nav_d + 11.) / 13.)
                + 0.14 * bloom(nav_d / 11.) * smooth((nav_d + 16.) / 6.);
            c = mix(c, 0, if self.dark { weight } else { weight * 0.53 });
            opacity += (255. - opacity) * weight;
        }
        let pane = if navigation {
            self.nav
        } else if self.k.side && x <= 286. {
            self.side
        } else {
            return alpha(c, opacity);
        };
        let (depth, _, _) = field(pane, radius, x, y);
        if depth < 0.7 {
            let (under, _, _) = field(pane, radius, x - 0.7, y - 4.);
            let shade = 0.46 * smooth((under + 11.) / 13.)
                + 0.14 * bloom(under / 11.) * smooth((under + 16.) / 6.);
            c = mix(c, 0, if self.dark { shade } else { shade * 0.53 });
            opacity += (255. - opacity) * shade;
            if depth < -0.6 {
                return alpha(c, opacity);
            }
        }
        let sample = self.glass(pane, radius, x, y, false);
        let coverage = (depth * self.k.scale + 0.5).clamp(0., 1.);
        alpha(
            mix(c, sample, coverage),
            opacity + ((sample >> 24) as f32 - opacity) * coverage,
        )
    }

    fn glass(&self, r: Rect, rad: f32, x: f32, y: f32, selected: bool) -> u32 {
        let (d, nx, ny) = field(r, rad, x, y);
        let depth = d.max(0.);
        let t = (1. - depth / if selected { 7. } else { 12. }).clamp(0., 1.);
        // Reverse ray lookup. The inward sample reaches through the fold and
        // bends most strongly where the local surface normal turns away.
        let shift = t * t * (if selected { 16. } else { 24. });
        let sx = x - nx * shift;
        let sy = y - ny * shift;
        let blur = (1. - t) * if selected { 3. } else { 6. };
        let under = self.fabric(sx, sy, blur);
        let crest = (r.y + r.h * 0.5 - y) / (r.h * 0.5);
        let skylight = 0.5 + crest * 0.5;
        let from_top = (-ny * 0.82 - nx * 0.58).clamp(-1., 1.);
        let grazing = from_top.abs();
        let key = if from_top >= 0. { 1. } else { 0.52 };
        let thin = (1.34 - depth).clamp(0., 1.);
        let shell = (1. - depth / 4.3).clamp(0., 1.);
        let horizon = if selected { 0.49 } else { 0.24 };
        let lobe = bloom((x - (r.x + r.w * horizon)) / (0.14 * r.w + 8.));
        let other = bloom((x - (r.x + r.w * 0.89)) / (0.12 * r.w + 7.));
        let spec = (0.10
            + 0.47 * grazing * grazing * key
            + if ny < 0. { 0.47 * lobe } else { 0.42 * other })
        .min(1.);
        let mut c = if selected {
            let cold = mix(self.k.tint, 0xe6faff, if self.dark { 0.63 } else { 0.72 });
            mix(under, cold, if self.dark { 0.74 } else { 0.67 })
        } else if self.dark {
            mix(
                mix(under, self.k.base, 0.37),
                0xe8f4ff,
                0.056 + 0.051 * skylight * skylight,
            )
        } else {
            mix(mix(under, 0xeaf0ff, 0.24), 0xffffff, 0.22 + 0.31 * skylight)
        };
        if !selected && self.dark {
            // Reserve enough luminance separation for white navigation ink
            // even over the brightest possible desktop.
            let hi = ((c >> 16) & 255).max((c >> 8) & 255).max(c & 255) as f32;
            if hi > 83. {
                c = mix(c, 0, 1. - 83. / hi);
            }
        }
        if !self.dark && !selected {
            c = mix(c, 0xffffff, 0.24);
        }
        let edge = if self.dark { 0x08121e } else { 0x26345d };
        c = mix(
            c,
            edge,
            0.34 * bloom((depth - 1.6) / 1.32) * (1. - 0.52 * spec),
        );
        c = mix(c, self.light, shell * shell * (0.16 + 0.28 * spec));
        c = mix(c, 0xffffff, thin * spec);
        let distance = (depth - 4.).abs();
        if distance < 4. {
            let caustic =
                (1. - distance * 0.25).powi(2) * grazing * if ny > 0. { 0.12 } else { 0.055 };
            c = mix(c, self.light, caustic);
        }
        let a = f32::from(self.k.opacity) * 2.55;
        let floor = if selected {
            237.
        } else if self.dark {
            230.
        } else {
            217.
        };
        alpha(c, floor + (255. - floor) * (a / 255. + thin * 0.53).min(1.))
    }
}

impl Canvas {
    pub fn backdrop(&mut self, bg: u32, base: u32, tint: u32, opacity: u8, side: bool) {
        let k = Key {
            width: self.w,
            height: self.h,
            scale: self.scale,
            bg,
            base,
            tint,
            opacity,
            side,
        };
        if self.optics.key != k {
            let scene = Scene::new(k);
            let (w, h) = self.logical_size();
            let top = 146.;
            let footer = 76.;
            let inner = h - top - footer;
            let left = if side { 306. } else { 46. };
            let strips = [
                Rect::new(0., 0., w, top),
                Rect::new(0., top, left, inner),
                Rect::new(w - 47., top, 47., inner),
                Rect::new(0., h - footer, w, footer),
            ]
            .into_iter()
            .map(|r| {
                Tile::new(k, r, |x, y| {
                    let c = scene.backdrop(x, y);
                    if side {
                        return c;
                    }
                    // Non-sidebar pages have visible gaps between their sheets.
                    // Feather out the bounded cache instead of leaving vertical seams.
                    let d = (x - 16.).min(w - 16. - x).min(y - 114.).min(h - 44. - y);
                    let fade = smooth(d / 28.);
                    let a = (c >> 24) as f32;
                    alpha(mix(c, k.bg, fade), a + (255. - a) * fade)
                })
            })
            .collect();
            self.optics = Cache {
                key: k,
                strips,
                ..Default::default()
            };
        }
        for area in &self.optics.strips {
            area.draw(&mut self.pixels, self.w as usize, false);
        }
    }

    /// The pressurised part of a navigation surface. Source is the exact
    /// same scene as the outer part; no glass-on-glass or captured desktop.
    pub fn lens(&mut self, mut r: Rect, nav: bool) {
        let k = self.optics.key;
        r.x = (r.x * self.scale).round() / self.scale;
        let slot = if nav {
            &mut self.optics.nav
        } else {
            &mut self.optics.selected
        };
        if slot.as_ref().is_none_or(|t| t.bounds != r) {
            let scene = Scene::new(k);
            let radius = r.h.min(r.w) * 0.5;
            *slot = Some(Tile::new(k, r, |x, y| {
                let (d, _, _) = field(r, radius, x, y);
                let aa = (d * k.scale + 0.5).clamp(0., 1.);
                if aa == 0. {
                    return 0;
                }
                let c = scene.glass(r, radius, x, y, true);
                if aa >= 1. {
                    return c;
                }
                let back = scene.backdrop(x, y);
                alpha(
                    mix(back, c, aa),
                    ((c >> 24) as f32) * aa + ((back >> 24) as f32) * (1. - aa),
                )
            }));
        }
        if let Some(tile) = slot {
            tile.draw(&mut self.pixels, self.w as usize, true);
        }
    }
}
