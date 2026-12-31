//! The contour, glass bevel and soft studio light are generated at the current
//! display scale. Selection, input and focus are drawn separately every frame.
use super::{Canvas, Paint, Rect, theme};

pub(super) const CENTER: f32 = 34. + super::MAP_WIDTH * 0.5;
const FRAME: Rect = Rect::new(CENTER - 214., 106., 428., 506.);
const TOP: f32 = 123.;

// The supplied drawing is 1152 × 2048. Mirror it about the button grid.
fn project(x: f32, y: f32, back: bool) -> (f32, f32) {
    let dx = (x - 567.) * 0.235;
    (
        CENTER + if back { -dx } else { dx },
        TOP + (y - 61.) * 0.235,
    )
}

fn outline(back: bool) -> Vec<(f32, f32)> {
    const OUTLINE: &[[f32; 6]] = &[
        // Trace clockwise from the crown. The tilt and stance are asymmetric.
        [597., 62., 630., 80., 651., 101.],
        [678., 126., 694., 171., 676., 220.],
        [707., 234., 676., 300., 646., 290.],
        [638., 304., 627., 313., 609., 325.],
        [606., 368., 600., 389., 687., 411.],
        [730., 416., 725., 458., 748., 550.],
        [768., 635., 779., 674., 788., 704.],
        [833., 784., 857., 868., 902., 952.],
        // Open left hand.
        [918., 982., 993., 1039., 1029., 1056.],
        [1042., 1062., 1026., 1069., 992., 1048.],
        [1008., 1060., 1051., 1072., 1036., 1077.],
        [1019., 1084., 991., 1064., 961., 1051.],
        [984., 1063., 1017., 1082., 1002., 1081.],
        [976., 1076., 944., 1043., 930., 1040.],
        [918., 1043., 917., 1056., 917., 1071.],
        [918., 1096., 893., 1116., 894., 1089.],
        [893., 1054., 884., 1045., 879., 1010.],
        [859., 929., 810., 898., 770., 817.],
        [758., 789., 753., 767., 746., 750.],
        [723., 732., 697., 623., 674., 549.],
        // Waist, outside of the extended leg and heel.
        [658., 593., 628., 638., 612., 670.],
        [614., 683., 609., 687., 608., 696.],
        [630., 757., 664., 818., 687., 898.],
        [724., 1037., 683., 1208., 702., 1344.],
        [709., 1398., 753., 1425., 768., 1525.],
        [779., 1603., 777., 1745., 802., 1817.],
        [837., 1897., 799., 1868., 803., 1980.],
        [803., 2014., 802., 2020., 748., 2031.],
        [704., 2039., 688., 2026., 706., 1991.],
        [726., 1956., 730., 1913., 736., 1844.],
        [738., 1701., 676., 1558., 651., 1492.],
        [640., 1451., 638., 1429., 620., 1391.],
        [611., 1372., 616., 1354., 603., 1301.],
        [584., 1201., 546., 1085., 526., 956.],
        [515., 955., 504., 955., 495., 952.],
        // Supporting leg and front foot.
        [494., 1129., 462., 1231., 477., 1347.],
        [477., 1369., 466., 1390., 470., 1428.],
        [479., 1519., 456., 1545., 460., 1659.],
        [462., 1825., 490., 1842., 480., 1885.],
        [474., 1910., 480., 1954., 488., 1989.],
        [491., 2006., 473., 2019., 441., 2032.],
        [425., 2032., 405., 2019., 395., 2007.],
        [381., 1993., 412., 1934., 409., 1847.],
        [406., 1833., 413., 1820., 410., 1781.],
        [404., 1685., 358., 1555., 368., 1464.],
        [372., 1423., 395., 1380., 383., 1299.],
        [357., 1130., 302., 992., 353., 853.],
        [373., 784., 409., 737., 431., 690.],
        [433., 674., 431., 651., 433., 631.],
        // Open right hand and outer arm.
        [416., 667., 386., 729., 372., 740.],
        [350., 831., 285., 884., 248., 960.],
        [240., 978., 239., 994., 228., 1014.],
        [213., 1040., 218., 1081., 206., 1078.],
        [192., 1076., 199., 1045., 199., 1038.],
        [199., 1030., 196., 1024., 191., 1020.],
        [168., 1037., 141., 1081., 133., 1067.],
        [139., 1059., 152., 1044., 163., 1029.],
        [137., 1046., 106., 1064., 104., 1053.],
        [102., 1051., 106., 1049., 111., 1046.],
        [99., 1049., 89., 1045., 97., 1040.],
        [107., 1034., 123., 1023., 136., 1013.],
        [119., 1006., 136., 1005., 159., 992.],
        [193., 963., 207., 948., 217., 926.],
        [251., 862., 280., 760., 321., 709.],
        [339., 679., 339., 676., 344., 668.],
        [362., 618., 398., 533., 418., 465.],
        [430., 429., 439., 424., 461., 420.],
        [498., 407., 532., 394., 540., 376.],
        [540., 366., 540., 356., 538., 346.],
        [501., 328., 486., 322., 474., 298.],
        [448., 309., 415., 242., 448., 230.],
        [428., 184., 437., 135., 473., 102.],
        [500., 78., 532., 61., 560., 61.],
    ];
    let mut pts = Vec::with_capacity(1 + 12 * OUTLINE.len());
    pts.push((560., 61.));
    for &[a, b, c, d, x, y] in OUTLINE {
        let (x0, y0) = pts.last().copied().unwrap_or_default();
        for j in 1..=12 {
            let t = j as f32 / 12.;
            let s = 1. - t;
            let at =
                |v0, v1, v2, v3| s * s * s * v0 + 3. * s * t * (s * v1 + t * v2) + t * t * t * v3;
            pts.push((at(x0, a, c, x), at(y0, b, d, y)));
        }
    }
    pts.into_iter().map(|(x, y)| project(x, y, back)).collect()
}

#[derive(Default)]
pub(super) struct Figure {
    stamp: Option<(u32, u32, u32, u32, u32, bool, bool, bool)>,
    bgra: Vec<u8>,
}
impl Figure {
    pub(super) fn draw(&mut self, cv: &mut Canvas, p: Paint, back: bool) {
        let scale = cv.size().1 as f32 / cv.logical_size().1;
        let w = (FRAME.w * scale).round() as u32;
        let h = (FRAME.h * scale).round() as u32;
        let dark = theme::is_dark(p.bg);
        let clear = !p.solid && cv.opacity() < 0.24;
        let key = (w, h, p.accent, p.bg, p.fg, p.solid, back, clear);
        if self.stamp != Some(key) {
            self.bgra = shade(&outline(back), w, h, scale, p, dark, clear);
            self.stamp = Some(key);
        }
        // Media/figure silhouette stays crisp in the foreground ink layer across all glass opacities;
        // ZoneButtons cut ink cleanly beneath their own Liquid Glass pills.
        cv.blit_plane(FRAME, w, h, &self.bgra);
    }
}

// Approximate distance inside the antialiased path. The two sweeps are linear
// in the number of pixels; the bevel width stays constant in logical units.
fn bevel(mask: &[u8], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<_> = mask
        .chunks_exact(4)
        .map(|px| {
            if px[3] == 255 {
                100.
            } else {
                f32::from(px[3]) / 255.
            }
        })
        .collect();
    for reverse in [false, true] {
        for j in w + 1..(h - 1) * w - 1 {
            let i = if reverse { d.len() - 1 - j } else { j };
            if d[i] < 1. {
                continue;
            }
            let up = if reverse { i + w } else { i - w };
            let side = if reverse { i + 1 } else { i - 1 };
            d[i] = d[i]
                .min(1. + d[up].min(d[side]))
                .min(std::f32::consts::SQRT_2 + d[up - 1].min(d[up + 1]));
        }
    }
    d
}

fn smooth_depths(depths: &[f32], stride: usize, scale: f32) -> Vec<f32> {
    // A broad gradient keeps the nearest-edge seam off the middle of the
    // torso. The narrower field below retains the sharp outer reflection.
    let mut normals = depths.to_vec();
    let mut temp = vec![0.; depths.len()];
    let radius = (4.5 * scale).round().max(1.) as usize;
    for _ in 0..2 {
        for (src, dst) in normals
            .chunks_exact(stride)
            .zip(temp.chunks_exact_mut(stride))
        {
            let mut sum = 0.;
            for j in 0..stride {
                sum += src[j];
                if j > 2 * radius {
                    sum -= src[j - 2 * radius - 1];
                }
                if j >= radius {
                    dst[j - radius] = sum / (2 * radius + 1) as f32;
                }
            }
        }
        let mut sum = vec![0.; stride];
        for (j, row) in temp.chunks_exact(stride).enumerate() {
            for (k, v) in sum.iter_mut().enumerate() {
                *v += row[k];
                if j > 2 * radius {
                    *v -= temp[(j - 2 * radius - 1) * stride + k];
                }
                if j >= radius {
                    normals[(j - radius) * stride + k] = *v / (2 * radius + 1) as f32;
                }
            }
        }
    }
    normals
}

// Orthographic light through a rounded face and a flat back. The normal's
// horizontal projection points outwards. Return the inward sample offset
// and the reflected fraction at the rim.
fn optics(nx: f32, ny: f32, cosine: f32, depth: f32, index: f32) -> (f32, f32, f32) {
    if index == 1. {
        return (0., 0., 0.);
    }
    let sin2 = 1. - cosine * cosine;
    let through = (1. - sin2 / (index * index)).sqrt();
    let bend = through - cosine / index;
    let exit = (1. - index * index * bend * bend * sin2).max(0.).sqrt();
    let r = ((index - 1.) / (index + 1.)).powi(2);
    let fresnel = r + (1. - r) * (1. - cosine).powi(5);
    let shift = if exit > 0. {
        bend * (depth / through + 32. * index / exit)
    } else {
        return (0., 0., 1.);
    };
    let shift = shift.min(90.);
    (nx * shift, ny * shift, fresnel)
}

fn bell(t: f32) -> f32 {
    (-t * t).exp()
}

// Use the same curved lights for the background and the refracted view.
fn ribbons(x: f32, y: f32) -> (f32, f32) {
    let a = y - 133. + x * 0.57 - x * x * 0.0026;
    let b = y - 302. - x * 0.64 + x * x * 0.0032;
    (
        0.62 * bell((a + 15.) / 68.) + 0.38 * bell(a / 10.),
        0.71 * bell((b - 12.) / 78.) + 0.29 * bell(b / 13.),
    )
}

/// Pure-Rust 4×4 supersampled non-zero winding polygon rasterizer producing a BGRA alpha mask.
fn rasterize_polygon_mask(path: &[(f32, f32)], w: u32, h: u32, scale: f32) -> Vec<u8> {
    let wu = w as usize;
    let hu = h as usize;
    let mut out = vec![0u8; wu.saturating_mul(hu).saturating_mul(4)];
    if path.len() < 3 || wu == 0 || hu == 0 {
        return out;
    }
    let scaled: Vec<(f32, f32)> = path
        .iter()
        .map(|&(x, y)| ((x - FRAME.x) * scale, (y - FRAME.y) * scale))
        .collect();
    let n = scaled.len();
    let mut edges: Vec<(f32, f32, f32, f32, i32)> = Vec::with_capacity(n);
    for i in 0..n {
        let (x0, y0) = scaled[i];
        let (x1, y1) = scaled[(i + 1) % n];
        if (y1 - y0).abs() > 1e-5 {
            let dir = if y1 > y0 { 1 } else { -1 };
            let (ymin, ymax, x_at_min, inv_slope) = if y1 > y0 {
                (y0, y1, x0, (x1 - x0) / (y1 - y0))
            } else {
                (y1, y0, x1, (x0 - x1) / (y0 - y1))
            };
            edges.push((ymin, ymax, x_at_min, inv_slope, dir));
        }
    }
    let mut xs: Vec<(f32, i32)> = Vec::with_capacity(32);
    let mut row_cov = vec![0u8; wu];
    for py in 0..hu {
        row_cov.fill(0);
        for sy in 0..4u8 {
            let scan_y = py as f32 + (f32::from(sy) + 0.5) * 0.25;
            xs.clear();
            for &(ymin, ymax, x_at_min, inv_slope, dir) in &edges {
                if scan_y >= ymin && scan_y < ymax {
                    xs.push((x_at_min + (scan_y - ymin) * inv_slope, dir));
                }
            }
            if xs.len() < 2 {
                continue;
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            let mut span_start = 0.0f32;
            for &(x, dir) in &xs {
                let prev = winding;
                winding += dir;
                if prev == 0 && winding != 0 {
                    span_start = x;
                } else if prev != 0 && winding == 0 {
                    let x0 = (span_start.floor() as isize).clamp(0, wu as isize) as usize;
                    let x1 = (x.ceil() as isize).clamp(0, wu as isize) as usize;
                    for px in x0..x1 {
                        let base_x = px as f32;
                        for sx in 0..4u8 {
                            let sample_x = base_x + (f32::from(sx) + 0.5) * 0.25;
                            if sample_x >= span_start && sample_x < x {
                                row_cov[px] = row_cov[px].saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
        let row_off = py * wu * 4;
        for (px, &cov) in row_cov.iter().enumerate() {
            if cov > 0 {
                out[row_off + px * 4 + 3] = (u16::from(cov) * 255 / 16) as u8;
            }
        }
    }
    out
}

fn shade(
    path: &[(f32, f32)],
    w: u32,
    h: u32,
    scale: f32,
    p: Paint,
    dark: bool,
    clear: bool,
) -> Vec<u8> {
    let mut out = rasterize_polygon_mask(path, w, h, scale);
    if out.is_empty() {
        return out;
    }
    if clear {
        for px in out.chunks_exact_mut(4) {
            px[..3].copy_from_slice(&p.bg.to_le_bytes()[..3]);
            px[3] = (f32::from(px[3]) * 0.17) as u8;
        }
        return out;
    }
    let stride = w as usize;
    let depths = bevel(&out, stride, h as usize);
    let normals = smooth_depths(&depths, stride, scale);
    let mix = theme::blend;
    let ice = mix(0x5aeaff, p.accent, if dark { 0.32 } else { 0.16 });
    let iris = mix(0x9d87ff, p.accent, 0.10);
    let glass = if dark { 0x121827 } else { 0xe7eefb };
    // Keep the entire pose, including its brightest reflections, in the
    // background. Controls and focus marks are painted above this layer.
    let base = mix(p.bg, p.fg, if p.solid { 0.14 } else { 0.105 });
    let depth = if p.solid {
        0.12
    } else if dark {
        0.26
    } else {
        0.36
    };
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let x = ((i % stride) as f32 + 0.5) / scale + FRAME.x - CENTER;
        let y = ((i / stride) as f32 + 0.5) / scale + FRAME.y - TOP;
        let d = depths[i] / scale;
        if px[3] == 0 {
            if p.solid {
                continue;
            }
            let (a, b) = ribbons(x, y);
            let fade = ((y + 24.) / 58.).clamp(0., 1.) * ((482. - y) / 40.).clamp(0., 1.);
            let foot = bell(x / 65.) * (bell((y - 464.) / 3.) + 0.36 * bell((y - 464.) / 8.));
            let sky = (0.34 + 0.66 * bell((y - 190.) / 175.)) * bell(x / 112.);
            let light = (a + b) * bell(x / 111.);
            let rgb = mix(
                if dark { ice } else { 0x499fe4 },
                iris,
                0.48 + 0.42 * (b - a) + x / 300.,
            );
            let alpha = (fade * (8. * sky + 12. * light + 31. * foot)) as u8;
            px.copy_from_slice(&[rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, alpha]);
            continue;
        }
        let dx = (normals[i + 2] - normals[i - 2]) * 0.25;
        let dy = (normals[i + 2 * stride] - normals[i - 2 * stride]) * 0.25;
        let s = 2.7 / (d + 0.4).sqrt() * (0.38 + 0.62 * bell(d / 10.));
        let nz = (1. + s * s * (dx * dx + dy * dy)).sqrt().recip();
        let (nx, ny) = (dx * s * nz, dy * s * nz);
        let lit = (0.55 + 0.42 * nx + 0.52 * ny).clamp(0., 1.);
        let tint = mix(
            ice,
            iris,
            0.47 + x / 210. + 0.31 * (y * 0.03 - x * 0.02).cos(),
        );
        let mut rgb = mix(glass, tint, 0.19 + 0.48 * lit);
        if !p.solid {
            let (du, dv, fresnel) = optics(nx, ny, nz, 6. + 3.8 * d.sqrt(), 1.44);
            let u = x + du;
            let v = y + dv;
            let (a, b) = ribbons(u, v);
            let glow = bell(u / 115.);
            rgb = mix(glass, ice, a * glow * 0.46);
            rgb = mix(rgb, iris, b * glow * 0.52);
            let edge = bell(d / 10.);
            rgb = mix(rgb, tint, 0.24 * edge + 0.14 * lit);
            // Broad reflections give the figure volume without parallel rims.
            let lx = 2. * nx * nz;
            let ly = 2. * ny * nz;
            let angle = ly + 0.48 * lx + y * 0.002 - 0.65;
            let stripe = lx - 0.36 * ly - 0.72 + x * 0.003;
            let sweep = 0.23
                + 0.77 * bell((y - 112. + 0.35 * x) / 66.)
                + 0.57 * bell((y - 357. - 0.5 * x) / 55.);
            let spec = 0.28 * bell(angle / 0.42) + 0.42 * bell(stripe / 0.45) * sweep;
            rgb = mix(rgb, 0xe9fdff, (spec + fresnel * 0.25) * (0.3 + 0.45 * edge));
            // A narrow strip light grazes the glass as the curvature changes.
            let sheen = v + 0.63 * u - 0.0026 * u * u;
            let reflection = 0.28 * bell((sheen - 86.) / 11.)
                + 0.13 * bell((sheen - 19.) / 23.)
                + 0.19 * bell((v - 0.65 * u - 245.) / 15.);
            rgb = mix(rgb, 0xf2fbff, reflection);
            // The broad face transmits the background. Keep the bevel
            // and highlights legible even when the centre is thin.
            let transmittance = (1. - bell(d / 9.)) * (1. - spec).clamp(0., 1.);
            px[3] = (f32::from(px[3]) * (1. - 0.27 * transmittance)) as u8;
        }
        let surface = mix(base, rgb, depth);
        px[..3].copy_from_slice(&surface.to_le_bytes()[..3]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_is_quieter_than_the_zone_labels() {
        for index in [0, 1] {
            for solid in [false, true] {
                let p = Paint::from(theme::Theme {
                    index,
                    reduce_transparency: solid,
                    ..Default::default()
                });
                let pixels = shade(
                    &outline(false),
                    FRAME.w as u32,
                    FRAME.h as u32,
                    1.,
                    p,
                    index == 0,
                    false,
                );
                let mut peak = 1.0_f32;
                let mut count = 0;
                for px in pixels.chunks_exact(4).filter(|px| px[3] > 128) {
                    let color = u32::from_le_bytes([px[0], px[1], px[2], 0]);
                    let ratio = theme::ratio(p.bg, color);
                    peak = peak.max(ratio);
                    if ratio > 1.1 {
                        count += 1;
                    }
                }
                assert!(count > 10_000, "The pose disappeared");
                assert!(
                    peak < 3.2,
                    "The brightest rim competes with the labels: {peak}"
                );
            }
        }
    }

    #[test]
    fn glass_deflects_both_edges_but_not_a_flat_face() {
        assert_eq!(optics(0.6, 0., 0.8, 18., 1.), (0., 0., 0.));
        let (x, y, _) = optics(0., 0., 1., 18., 1.44);
        assert_eq!((x, y), (0., 0.));
        let (left, _, _) = optics(0.6, 0., 0.8, 18., 1.44);
        let (right, _, _) = optics(-0.6, 0., 0.8, 18., 1.44);
        assert!(left > 0. && right == -left);
        assert_eq!(optics(1., 0., 0., 18., 1.5), (0., 0., 1.));
    }
}
