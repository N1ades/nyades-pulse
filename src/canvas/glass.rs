//! Draw just the material's ink. Windows.UI.Composition supplies the
//! independent, hardware-composed light behind it. Nothing is captured.
use super::{Canvas, Rect, blend_px};
use crate::theme::{blend, is_dark};

#[derive(Default)]
pub(super) struct Cache {
    dark: bool,
    tint: u32,
    alpha: u8,
    aperture: Option<Rect>,
}
impl Canvas {
    pub fn backdrop(&mut self, bg: u32, panel: u32, tint: u32, opacity: u8, side: bool) {
        let dark = is_dark(bg);
        let alpha = ((u32::from(opacity.clamp(20, 100)) * 255 + 50) / 100) as u8;
        self.optics = Cache {
            dark,
            tint,
            alpha,
            aperture: None,
        };
        self.pixels.fill((u32::from(alpha) << 24) | bg);
        // Keep the window controls stable without a boxed title bar.
        if alpha < 185 {
            let width = self.w as usize;
            for (i, line) in self.pixels.chunks_exact_mut(width).enumerate() {
                let t = ((i as f32 / self.scale - 103.) / 94.).clamp(0., 1.);
                if t >= 1. {
                    break;
                }
                let f = 1. - t * t * (3. - 2. * t);
                let a = alpha + ((185 - alpha) as f32 * f).round() as u8;
                line.fill((u32::from(a) << 24) | bg);
            }
        }
        if side {
            let (_, h) = self.logical_size();
            self.rounded(
                Rect::new(16., 114., 254., h - 158.),
                23.,
                panel,
                if dark { 186 } else { 199 },
            );
        }
    }

    /// Feather coverage around the text, not around the outline of a panel.
    /// No solid rectangle or chromatic wallpaper behind an idle watch.
    pub fn protect(&mut self, r: Rect) {
        let a = self.optics.alpha;
        if a >= 185 {
            return;
        }
        let sc = self.scale;
        let cx = (r.x + r.w * 0.5) * sc;
        let cy = (r.y + r.h * 0.5) * sc;
        let rx = (r.w * 0.55).max(228.) * sc;
        let ry = (r.h * 0.84).max(125.) * sc;
        let top = (cy - ry * 1.93).floor().max(0.) as usize;
        let end = (cy + ry * 1.93).ceil().min(self.h as f32) as usize;
        let left = (cx - rx * 1.93).floor().max(0.) as usize;
        let right = (cx + rx * 1.93).ceil().min(self.w as f32) as usize;
        if left >= right || top >= end {
            return;
        }
        let dx: Vec<f32> = (left..right)
            .map(|x| ((x as f32 - cx) / rx).powi(2))
            .collect();
        let stride = self.w as usize;
        let range = f32::from(185 - a);
        let offset = u32::from(a);
        for y in top..end {
            let dy = ((y as f32 - cy) / ry).powi(2);
            let start = y * stride;
            for (pixel, &x) in self.pixels[start + left..start + right].iter_mut().zip(&dx) {
                let f = ((3.65 - x - dy) / 2.65).clamp(0., 1.);
                let alpha = offset + (range * f * f * (3. - 2. * f) + 0.5) as u32;
                *pixel = (*pixel).max((alpha << 24) | (*pixel & 0xFFFFFF));
            }
        }
    }

    pub(crate) fn aperture(&self) -> Option<Rect> {
        self.optics.aperture
    }

    pub fn toolbar(&mut self, r: Rect) {
        let dark = self.optics.dark;
        let mut shadow = r;
        shadow.y += 2.2;
        self.rect_layer(
            shadow.inflate(1.),
            r.h * 0.5 + 1.,
            2.,
            0,
            if dark { 23 } else { 14 },
        );
        self.rounded(
            r,
            r.h * 0.5,
            if dark { 0x292a2e } else { 0xf6f7fa },
            if dark { 91 } else { 124 },
        );
        self.shoulder(r, false);
    }

    pub fn lens(&mut self, r: Rect, nav: bool) {
        let dark = self.optics.dark;
        let ink = if dark { 0xffffff } else { 0x101018 };
        if !nav {
            self.rounded(
                r,
                r.h * 0.5,
                blend(ink, self.optics.tint, 0.46),
                if dark { 35 } else { 22 },
            );
            return;
        }
        // Physical geometry follows the same selection as the ink. A stronger
        // host sample is clipped to this exact capsule by the compositor.
        if self.optics.alpha < 255 {
            let s = self.scale;
            self.optics.aperture = Some(Rect::new(r.x * s, r.y * s, r.w * s, r.h * s));
        }
        self.rounded(
            r,
            r.h * 0.5,
            blend(ink, self.optics.tint, 0.12),
            if dark { 36 } else { 27 },
        );
        self.shoulder(r, true);
    }
    /// Capsule signed distance and surface normal, in logical units. Two
    /// asymmetric highlights roll around the ends; neither crosses the labels.
    pub(crate) fn shoulder(&mut self, r: Rect, selected: bool) {
        let s = self.scale;
        let radius = r.h * 0.5;
        let mid = r.y + radius;
        let left = r.x + radius;
        let right = r.x + r.w - radius;
        let dark = self.optics.dark;
        let stride = self.w as usize;
        let y0 = (r.y * s).floor().max(0.) as usize;
        let y1 = ((r.y + r.h) * s).ceil().min(self.h as f32) as usize;
        let x0 = (r.x * s).floor().max(0.) as usize;
        let x1 = ((r.x + r.w) * s).ceil().min(self.w as f32) as usize;
        let polished = if selected { 1. } else { 0.70 };
        let edge = if selected { 3.9 } else { 2.6 };
        for y in y0..y1 {
            let dy = (y as f32 + 0.5) / s - mid;
            for x in x0..x1 {
                let xx = (x as f32 + 0.5) / s;
                let dx = xx - xx.clamp(left, right);
                if dx == 0. && dy.abs() < radius - edge {
                    continue;
                }
                let dist = (dx * dx + dy * dy).sqrt();
                let d = radius - dist;
                if d < -0.3 || d >= edge {
                    continue;
                }
                let n = (-0.73 * dx - 0.69 * dy) / dist.max(1.);
                let axis = ((xx - r.x) / r.w).clamp(0., 1.);
                let key = n.max(0.) * (1. - axis * 0.68);
                let fill = (-n).max(0.) * (0.14 + axis * 0.68);
                let face = (1. - (d - 0.58).abs() / 0.95).max(0.);
                let rim = (1. - (d - 2.).abs() / 2.).max(0.);
                let light = (key + fill) * polished;
                let px = &mut self.pixels[y * stride + x];
                let shadow = (1. - light) * if dark { 55. } else { 99. };
                *px = blend_px(*px, 0, (shadow * face) as u8);
                let peak = if dark { 196. } else { 242. };
                let gain = (peak * face + 47. * rim * rim) * light;
                *px = blend_px(*px, 0xffffff, gain.min(230.) as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lens_tracks_selection_in_physical_pixels_and_solid_frames_drop_it() -> Result<(), String> {
        let mut c = Canvas::new()?;
        for s in [1., 1.25, 1.5] {
            let w = (980. * s) as u32;
            let h = (700. * s) as u32;
            c.begin(w, h, s, 0x141416);
            c.backdrop(0x141416, 0x202023, 0x69dbda, 20, false);
            c.protect(Rect::new(170., 350., 640., 187.));
            let pixel =
                |x: f32, y: f32| c.pixels[((y * s) as usize * w as usize) + (x * s) as usize] >> 24;
            assert_eq!(pixel(42., 680.), 51);
            assert!(pixel(176., 411.) >= 182);
            assert!(pixel(810., 411.) >= 182);
            assert_eq!(pixel(420., 22.), 185);
            let tab = Rect::new(374., 20., 112., 40.);
            c.lens(tab, true);
            assert_eq!(
                c.aperture(),
                Some(Rect::new(374. * s, 20. * s, 112. * s, 40. * s))
            );
            c.begin(w, h, s, 0x141416);
            assert_eq!(c.aperture(), None);
        }
        Ok(())
    }
}
