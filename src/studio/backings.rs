//! These are pixels in the editor and pushed background, not new D3 descriptor fields.
//! All geometry is in the same 238 × 280 coordinate space used by the native-clock preview.
use super::{GalleryWidget, ScreenDesign, blend_bgra_over};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackStyle {
    #[default]
    None,
    Shadow,
    Plate,
    Glass,
}
impl BackStyle {
    pub const ALL: [Self; 4] = [Self::None, Self::Shadow, Self::Plate, Self::Glass];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Shadow => "Shadow only",
            Self::Plate => "Soft tint",
            Self::Glass => "Glass · 2026",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Shadow => "shadow",
            Self::Plate => "plate",
            Self::Glass => "glass",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Backdrop {
    pub style: BackStyle,
    pub opacity: u8,
    pub tint: u32,
}
impl Default for Backdrop {
    fn default() -> Self {
        Self {
            style: BackStyle::None,
            opacity: 48,
            tint: 0x172334,
        }
    }
}
impl Backdrop {
    pub(super) fn active(self) -> bool {
        self.opacity > 0 && self.style != BackStyle::None
    }
    pub(super) fn encode(self) -> String {
        format!(
            "{},{},{:06X}",
            self.style.key(),
            self.opacity,
            self.tint & 0xffffff
        )
    }
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut it = text.split(',');
        let k = it.next()?;
        let style = BackStyle::ALL.into_iter().find(|s| s.key() == k)?;
        let opacity = it.next()?.parse::<u8>().ok()?.min(100);
        let hex = it.next()?;
        if hex.len() != 6 || it.next().is_some() {
            return None;
        }
        Some(Self {
            style,
            opacity,
            tint: u32::from_str_radix(hex, 16).ok()?,
        })
    }
}
pub const CORNERS: [[f32; 4]; 4] = [
    [8., 8., 96., 26.],
    [134., 8., 96., 26.],
    [8., 246., 96., 26.],
    [134., 246., 96., 26.],
];

pub fn clock_box(d: &ScreenDesign) -> ([f32; 4], f32) {
    let l = d.layout.normalized();
    let size = match l.size {
        1 => 30.,
        2 => 38.,
        _ => 46.,
    };
    let rect = match l.style {
        1 | 8 | 9 => [
            if l.pos == 4 { 152. } else { 12. },
            140. - size * 0.96,
            74.,
            size * 1.92 + 2.,
        ],
        3 | 4 => {
            let h = if l.style == 4 { size * 1.75 } else { size + 8. };
            [
                if matches!(l.pos, 7 | 9) { 116. } else { 10. },
                if matches!(l.pos, 8 | 9) {
                    242. - h
                } else {
                    38.
                },
                112.,
                h,
            ]
        }
        _ => {
            let h = size + 10.;
            let w = (size * if l.style == 5 { 4.3 } else { 3.75 } + 12f32).min(222.);
            [
                (238. - w) * 0.5,
                if l.pos == 2 { 238. - h } else { 42. },
                w,
                h,
            ]
        }
    };
    (rect, size)
}

pub(super) fn bake(d: &ScreenDesign, buf: &mut [u8], w: u32, h: u32) {
    if d.clock_back.active() {
        paint(buf, w, h, d.clock_back, clock_box(d).0);
    }
    if d.widgets_back.active() {
        for (rect, widget) in CORNERS.into_iter().zip(d.layout.widgets) {
            if widget != GalleryWidget::None {
                paint(buf, w, h, d.widgets_back, rect);
            }
        }
    }
}

// Smooth SDF silhouette. "Glass" is a static, translucent optical treatment suitable
// for a PNG overlay, not a live OS material. Shadow never freezes sample digits.
fn paint(buf: &mut [u8], w: u32, h: u32, b: Backdrop, [x, y, rw, rh]: [f32; 4]) {
    let cx = x + rw * 0.5;
    let cy = y + rh * 0.5;
    let rx = rw * 0.5;
    let ry = rh * 0.5;
    let r = if b.style == BackStyle::Plate {
        ry.min(10.)
    } else {
        ry.min(23.)
    };
    let tx = w as f32 / 238.;
    let ty = h as f32 / 280.;
    let density = f32::from(b.opacity) / 100.;
    let rgb = [b.tint as u8, (b.tint >> 8) as u8, (b.tint >> 16) as u8];
    let shadow = b.style == BackStyle::Shadow;
    let bound = if shadow { 13. } else { 4. };
    for j in (((y - bound) * ty).max(0.) as u32)..(((y + rh + bound) * ty).ceil() as u32).min(h) {
        let v = (j as f32 + 0.5) / ty - cy;
        for i in (((x - bound) * tx).max(0.) as u32)..(((x + rw + bound) * tx).ceil() as u32).min(w)
        {
            let u = (i as f32 + 0.5) / tx - cx;
            let a = u.abs() - rx + r;
            let q = (v - if shadow { 1.8 } else { 0. }).abs() - ry + r;
            let sd = a.max(0.).hypot(q.max(0.)) + a.max(q).min(0.) - r;
            let coverage = (0.5 - sd * tx).clamp(0., 1.);
            let mut color = rgb;
            let alpha = match b.style {
                BackStyle::None => 0.,
                BackStyle::Shadow => {
                    let edge = (sd + ry * 0.62).max(0.) / (ry * 0.38 + 3.2);
                    (-edge * edge * 0.95).exp() * 0.92
                }
                BackStyle::Plate => coverage * 0.96,
                BackStyle::Glass => {
                    let nx = u / rx;
                    let ny = v / ry;
                    let light = (0.48 - 0.31 * ny - 0.22 * nx).clamp(0., 1.);
                    let rim = (1. - (sd + 0.63).abs() * 0.88).max(0.) * light;
                    color = color.map(|c| {
                        (c as f32 + (255. - c as f32) * (0.035 + 0.18 * light * light + 0.66 * rim))
                            as u8
                    });
                    let shadow = (1. - sd.max(0.) * 0.30).max(0.) * (ny + 0.3).max(0.) * 0.08;
                    (coverage * (0.78 + 0.16 * rim) + shadow * (1. - coverage)).min(0.96)
                }
            };
            let alpha = (255. * density * alpha).round() as u8;
            let k = ((j * w + i) * 4) as usize;
            if alpha > 0 {
                blend_bgra_over(&mut buf[k..k + 4], color[0], color[1], color[2], alpha);
            }
        }
    }
}
