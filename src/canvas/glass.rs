//! Static, low-contrast surface ink. Windows supplies the blurred light
//! behind it; there is no painted wallpaper or captured desktop.
//! Work is scanline based and independent of a tab's position and hue.
use super::{Canvas, Rect};
use crate::theme::{blend, is_dark};

#[derive(Default)]
pub(super) struct Cache {
    dark: bool,
    tint: u32,
    alpha: u8,
}
impl Canvas {
    pub fn backdrop(&mut self, bg: u32, panel: u32, tint: u32, opacity: u8, side: bool) {
        let dark = is_dark(bg);
        let alpha = ((u32::from(opacity.clamp(20, 100)) * 255 + 50) / 100) << 24;
        self.optics = Cache {
            dark,
            tint,
            alpha: (alpha >> 24) as u8,
        };
        self.pixels.fill(alpha | bg);
        self.protect(Rect::new(13., 14., 951., 90.));
        if side {
            // Reserve enough tint for label contrast even above a light backdrop.
            let (_, h) = self.logical_size();
            self.rounded(
                Rect::new(16., 114., 254., h - 158.),
                23.,
                panel,
                if dark { 186 } else { 199 },
            );
        }
    }

    /// A feathered tint is only needed under type at low opacity. Keep open
    /// parts of the window at the exact requested value. A single shared
    /// scanline profile avoids re-running optical math per pixel.
    pub fn protect(&mut self, r: Rect) {
        let start = (self.optics.alpha as u32) << 24;
        if self.optics.alpha >= 182 {
            return;
        }
        let sc = self.scale;
        let outer = 68. * sc;
        let x1 = r.x * sc;
        let y1 = r.y * sc;
        let x2 = (r.x + r.w) * sc;
        let y2 = (r.y + r.h) * sc;
        let x0 = (x1 - outer).floor().max(0.) as usize;
        let y0 = (y1 - outer).floor().max(0.) as usize;
        let xr = (x2 + outer).ceil().min(self.w as f32).max(0.) as usize;
        let yb = (y2 + outer).ceil().min(self.h as f32).max(0.) as usize;
        if xr <= x0 || yb <= y0 {
            return;
        }
        let ramp = |u: f32| {
            let f = (1. - u / outer).clamp(0., 1.);
            (f * f * (3. - 2. * f) * 255.).round() as u32
        };
        let xs: Vec<u32> = (x0..xr)
            .map(|x| ramp((x1 - x as f32).max(x as f32 - x2)))
            .collect();
        for y in y0..yb {
            let fy = ramp((y1 - y as f32).max(y as f32 - y2));
            if fy == 0 {
                continue;
            }
            let base = y * self.w as usize + x0;
            let k = (182 - u32::from(self.optics.alpha)) * fy;
            for (px, x) in self.pixels[base..base + xr - x0].iter_mut().zip(&xs) {
                let a = start + (((x * k + 32512) / 65025) << 24);
                *px = (*px).max(a | (*px & 0xffffff));
            }
        }
    }

    pub fn toolbar(&mut self, r: Rect) {
        let dark = self.optics.dark;
        let rad = r.h * 0.5;
        let mut shadow = r;
        shadow.y += 2.;
        self.rect_layer(
            shadow.inflate(1.),
            rad + 1.,
            2.,
            0,
            if dark { 20 } else { 10 },
        );
        let c = if dark { 0x343436 } else { 0xf9f9fb };
        self.rounded(r, rad, c, if dark { 151 } else { 180 });
        self.edge_light(r, if dark { 92 } else { 175 });
    }

    /// The reflection is a fractional line on the shoulder facing the light,
    /// not two thick contrasting outlines. Nothing underneath gets sampled.
    pub fn edge_light(&mut self, r: Rect, strength: u8) {
        let rad = r.h * 0.5;
        let sc = self.scale;
        let top = r.y * sc;
        let left = r.x * sc;
        let right = (r.x + r.w) * sc;
        let stride = self.w as usize;
        let steps = (rad * sc).ceil().max(1.) as usize;
        for i in 0..steps {
            let sy = top.floor() as i32 + i as i32;
            if sy < 0 || sy >= self.h as i32 {
                continue;
            }
            let radius = rad * sc;
            let dy = radius - (sy as f32 + 0.5 - top);
            let inset = radius - (radius * radius - dy * dy).max(0.).sqrt();
            let dist = (i as f32 / steps as f32).clamp(0., 1.);
            let weight = (1. - dist) * (1. - dist) * strength as f32;
            let a = (left + inset).round().clamp(0., self.w as f32) as usize;
            let b = (right - inset).round().clamp(0., self.w as f32) as usize;
            if b <= a {
                continue;
            }
            let row = (sy as usize) * stride;
            if i == 0 {
                for (j, px) in self.pixels[row + a..row + b].iter_mut().enumerate() {
                    let t = j as f32 / (b - a) as f32;
                    *px = super::blend_px(*px, 0xffffff, (weight * (0.95 - 0.64 * t)) as u8);
                }
            } else {
                let Some(px) = self.pixels.get_mut(row + a) else {
                    continue;
                };
                *px = super::blend_px(*px, 0xffffff, weight as u8);
                if let Some(px) = self.pixels.get_mut(row + b - 1) {
                    *px = super::blend_px(*px, 0xffffff, (weight * 0.45) as u8);
                }
            }
        }
    }

    pub fn lens(&mut self, r: Rect, nav: bool) {
        let dark = self.optics.dark;
        let ink = if dark { 0xffffff } else { 0x101018 };
        let tint = blend(ink, self.optics.tint, if nav { 0.10 } else { 0.46 });
        self.rounded(
            r,
            r.h * 0.5,
            tint,
            if dark { if nav { 43 } else { 35 } } else { 22 },
        );
        if nav {
            self.edge_light(r, if dark { 110 } else { 185 });
        }
    }
}
