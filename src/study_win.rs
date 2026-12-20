//! Study fixtures only. There are deliberately no Bluetooth bindings or registry APIs.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
static STARTUP: AtomicBool = AtomicBool::new(false);
pub fn startup_enabled() -> bool {
    STARTUP.load(Ordering::Relaxed)
}
pub fn set_startup(on: bool) -> Result<(), String> {
    STARTUP.store(on, Ordering::Relaxed);
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropSpec {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for CropSpec {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

pub fn compute_crop_box(
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    crop: CropSpec,
) -> (u32, u32, u32, u32) {
    let target_ar = f64::from(tw.max(1)) / f64::from(th.max(1));
    let src_ar = f64::from(sw.max(1)) / f64::from(sh.max(1));
    let (base_w, base_h) = if src_ar > target_ar {
        ((f64::from(sh) * target_ar).round().max(1.0), f64::from(sh))
    } else {
        (f64::from(sw), (f64::from(sw) / target_ar).round().max(1.0))
    };
    let z = f64::from(crop.zoom.clamp(1.0, 4.0));
    let cw = ((base_w / z).round() as u32).clamp(1, sw.max(1));
    let ch = ((base_h / z).round() as u32).clamp(1, sh.max(1));
    let max_x = sw.saturating_sub(cw);
    let max_y = sh.saturating_sub(ch);
    let fx = f64::from(f32::midpoint(crop.pan_x.clamp(-1.0, 1.0), 1.0));
    let fy = f64::from(f32::midpoint(crop.pan_y.clamp(-1.0, 1.0), 1.0));
    let cx = ((f64::from(max_x) * fx).round() as u32).min(max_x);
    let cy = ((f64::from(max_y) * fy).round() as u32).min(max_y);
    (cx, cy, cw, ch)
}
/// Fast crop+resample from an in-memory BGRA source buffer for live interactive pan/zoom preview.
pub fn crop_resample_bgra(
    sw: u32,
    sh: u32,
    src: &[u8],
    tw: u32,
    th: u32,
    crop: CropSpec,
) -> Vec<u8> {
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
    if sw == 0 || sh == 0 || tw == 0 || th == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
        return out;
    }
    let (cx, cy, cw, ch) = compute_crop_box(sw, sh, tw, th, crop);
    let sw_u = sw as usize;
    let tw_u = tw as usize;
    for dy in 0..th {
        let sy =
            (cy + ((u64::from(dy) * u64::from(ch)) / u64::from(th)) as u32).min(sh - 1) as usize;
        for dx in 0..tw {
            let sx = (cx + ((u64::from(dx) * u64::from(cw)) / u64::from(tw)) as u32).min(sw - 1)
                as usize;
            let si = (sy * sw_u + sx) * 4;
            let di = (dy as usize * tw_u + dx as usize) * 4;
            if let (Some(sp), Some(dp)) = (src.get(si..si + 4), out.get_mut(di..di + 4)) {
                dp.copy_from_slice(sp);
            }
        }
    }
    out
}

pub fn generate_nyades_bgra(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0u8; (width * height * 4) as usize];
    let (cx, cy) = (width as f32 * 0.5, height as f32 * 0.52);
    for y in 0..height {
        let fy = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let fx = x as f32 / width.max(1) as f32;
            let dx = (x as f32 - cx) / (width as f32 * 0.5);
            let dy = (y as f32 - cy) / (height as f32 * 0.5);
            let glow = (1.0 - (dx * dx + dy * dy).sqrt().min(1.0)).powf(2.0);
            let red = (14.0 + 46.0 * fy + 165.0 * glow).min(255.0) as u8;
            let green = (10.0 + 18.0 * fx + 85.0 * glow).min(255.0) as u8;
            let blue = (28.0 + 54.0 * (1.0 - fy) + 195.0 * glow).min(255.0) as u8;
            let off = ((y * width + x) * 4) as usize;
            if let Some(px) = out.get_mut(off..off + 4) {
                px.copy_from_slice(&[blue, green, red, 255]);
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct HwtPreview {
    pub title: String,
    pub screen: String,
    pub bgra: Vec<u8>,
}
pub fn extract_hwt_preview(_: &Path) -> Option<HwtPreview> {
    Some(HwtPreview {
        title: "Aurora study".into(),
        screen: "408 x 480".into(),
        bgra: generate_nyades_bgra(68, 80),
    })
}

pub fn latest_vrchat_photo() -> Option<String> {
    None
}

pub fn list_paired_huawei_watches() -> Vec<(u64, String)> {
    Vec::new()
}
pub fn load_image_bgra_source(p: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let mut px = generate_nyades_bgra(600, 540);
    for (i, c) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % 600) as i32 - 300, (i / 600) as i32 - 270);
        if p.to_string_lossy().contains("mark") {
            c[3] = if x * x + y * y < 16900 && x * x + y * y > 9000 {
                240
            } else {
                0
            };
        } else if x * x + (y + 32) * (y + 32) < 14400 {
            c.copy_from_slice(&[172, 221, 255, 255]);
        }
    }
    Ok((600, 540, px))
}
pub fn extract_animated_frames_bgra(p: &Path) -> Result<(u32, u32, Vec<Vec<u8>>), String> {
    let (w, h, px) = load_image_bgra_source(p)?;
    let mut next = px.clone();
    for pix in next.chunks_exact_mut(4) {
        pix.swap(0, 2);
    }
    Ok((w, h, vec![px, next]))
}
