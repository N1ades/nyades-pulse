//! Smoke-only. Source is a generated, app-owned Pulse trend, not any screen capture.
//! Run the study --audit first, then cargo run --example glass_probe --profile study
//! --offline --locked --features rust-glass-study. No host window or input events.
use rust_glass::{headless::Headless, prelude::*};
use std::time::Instant;

struct Scene {
    id: ImageId,
    x: f32,
}
impl App for Scene {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        let area = ctx.screen;
        let mut p = ctx.background();
        p.image(area, 0., self.id, rect(0., 0., 1., 1.), Color::WHITE);
        p.glass(&Glass::new(
            rect(14., 14., 220., 672.),
            32.,
            Material::REGULAR,
        ));
        p.glass(&Glass::new(
            rect(908., 16., 200., 38.),
            Corner::Capsule,
            Material::REGULAR,
        ));
        p.glass(&Glass::new(
            rect(self.x, 267., 64., 64.),
            Corner::Capsule,
            Material::LENS,
        ));
    }
}
fn main() -> Result<(), String> {
    let now = Instant::now();
    const W: u32 = 1830;
    const H: u32 = 1050;
    let mut px = std::fs::read("target/full-audit/source.bgra").map_err(|e| e.to_string())?;
    if px.len() != (W * H * 4) as usize {
        return Err("Unexpected test raster dimensions".into());
    }
    for b in px.chunks_exact_mut(4) {
        b.swap(0, 2);
        b[3] = 255;
    }
    let mut h = Headless::new(W, H, 1.5)?;
    let id = h.ctx.add_image(W, H, px);
    let mut app = Scene { id, x: 315. };
    app.setup(&mut h.ctx);
    println!("adapter={} init={:?}", h.describe(), now.elapsed());
    let mut samples = Vec::new();
    for i in 0..45 {
        let at = Instant::now();
        app.x += 4.;
        h.step(&mut app, 1. / 60., &[]);
        let rgba = h.pixels();
        if rgba.len() != (W * H * 4) as usize {
            return Err("GPU readback failed".into());
        }
        let ms = at.elapsed().as_secs_f32() * 1000.;
        if i >= 5 {
            samples.push(ms);
        }
        if i == 44 {
            std::fs::write("target/full-audit/rust-glass-smoke.rgba", rgba)
                .map_err(|e| e.to_string())?;
        }
    }
    samples.sort_by(f32::total_cmp);
    println!(
        "rust-glass 0.4.0 headless + readback p50={:.3} p95={:.3} ms; {:?}",
        samples[19], samples[37], h.info.gpu
    );
    Ok(())
}
