//! Thin Nyades Pulse canvas adapter over `liquid_glass_win::Canvas`.
//!
//! Preserves Pulse's workspace-local coordinate origin (`origin = RAIL`), watch-face preview
//! custom font slots (`Thin`, `Serif`, `Condensed`, `Slanted`, `Typewriter`), and page-level
//! drawing helpers while routing all rasterization, dirty-tile tracking, and GPU `GlassElement`
//! submission directly through `liquid-glass-win`.

pub use liquid_glass_win::canvas::{
    FrameUniforms, GlassCorner, GlassKind, Rect, blend_bgra_over, draw_text_onto_bgra,
    load_windows_font_bytes,
};
pub use liquid_glass_win::theme::Accessibility;

use liquid_glass_win::canvas::Font as LgFont;
use std::path::Path;
use std::sync::OnceLock;

/// Nyades Pulse typography faces, including 5 OS watch-face preview faces registered
/// in `liquid_glass_win::Canvas` custom font slots `0..=4`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Regular,
    Semibold,
    Brand,
    Thin,
    Mono,
    Serif,
    Condensed,
    Slanted,
    Typewriter,
}

fn watch_preview_font(slot: u8) -> Option<&'static [u8]> {
    static THIN: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static SERIF: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static CONDENSED: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static SLANTED: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static TYPEWRITER: OnceLock<Option<Vec<u8>>> = OnceLock::new();

    let (lock, names): (&OnceLock<Option<Vec<u8>>>, &[&str]) = match slot {
        0 => (&THIN, &["segoeuil.ttf", "segoeuisl.ttf"]),
        1 => (&SERIF, &["georgia.ttf", "times.ttf"]),
        2 => (&CONDENSED, &["impact.ttf", "bahnschrift.ttf", "segoeuib.ttf"]),
        3 => (&SLANTED, &["ariali.ttf", "segoeuii.ttf"]),
        4 => (&TYPEWRITER, &["courbd.ttf", "consolab.ttf"]),
        _ => return None,
    };
    lock.get_or_init(|| load_windows_font_bytes(names)).as_deref()
}

/// Nyades Pulse canvas backed directly by `liquid_glass_win::Canvas`.
pub struct Canvas {
    pub inner: liquid_glass_win::Canvas,
    /// Workspace-local horizontal origin offset (`RAIL` in expanded sidebar layout).
    pub origin: f32,
    /// Interactive controls in workspace-local DIPs (consumed by `ui::focus::Focus`).
    pub controls: Vec<Rect>,
    /// True when the GPU Liquid Glass compositor is offline and solid GDI fallback is active.
    pub rg_fallback: bool,
    /// True while painting inside a floating glass modal/overlay.
    pub in_popup: bool,
    /// True when the host window is currently focused.
    pub window_active: bool,
    /// Cached OS accessibility constraints mirrored from Windows.
    pub accessibility: Accessibility,
    /// When true, records rendered text runs for audit checks.
    pub audit_labels: bool,
    /// Recorded text labels for automated audits.
    pub audit_text: Vec<(Rect, u32, String)>,
}

impl Canvas {
    pub fn new() -> Result<Self, String> {
        let mut inner = liquid_glass_win::Canvas::new().map_err(|e| e.to_string())?;
        for slot in 0..5u8 {
            if let Some(bytes) = watch_preview_font(slot) {
                let _ = inner.register_custom_font(slot, bytes);
            }
        }
        Ok(Self {
            inner,
            origin: 0.0,
            controls: Vec::new(),
            rg_fallback: false,
            in_popup: false,
            window_active: true,
            accessibility: Accessibility::default(),
            audit_labels: false,
            audit_text: Vec::new(),
        })
    }

    #[inline]
    pub const fn map_font(font: Font) -> LgFont {
        match font {
            Font::Regular => LgFont::Regular,
            Font::Semibold => LgFont::Semibold,
            Font::Brand => LgFont::Bold,
            Font::Mono => LgFont::Mono,
            Font::Thin => LgFont::Custom(0),
            Font::Serif => LgFont::Custom(1),
            Font::Condensed => LgFont::Custom(2),
            Font::Slanted => LgFont::Custom(3),
            Font::Typewriter => LgFont::Custom(4),
        }
    }

    /// Starts a new frame. Clears backing planes and resets per-frame glass/control state.
    pub fn begin(&mut self, w: u32, h: u32, scale: f32, bg: u32) {
        self.origin = 0.0;
        self.in_popup = false;
        self.controls.clear();
        self.inner.audit_labels = self.audit_labels;
        self.inner.accessibility = self.accessibility;
        self.inner.begin(w, h, scale, bg);
        if self.audit_labels {
            self.audit_text.clear();
        }
    }

    /// Configures Nyades Pulse's expanded sidebar + workspace origin (`origin = RAIL`).
    pub fn start_workspace(&mut self, active: bool) {
        self.origin = crate::ui::RAIL;
        self.inner.origin_x = crate::ui::RAIL;
        self.inner.origin_y = 0.0;
        self.window_active = active;
        self.inner.window_active = active;
    }

    /// Snapshots the underlay (`pixels` -> `content`) and switches to crisp foreground ink + GPU glass.
    pub fn begin_ink(&mut self, split: bool) {
        self.inner.begin_ink_layer(split);
    }

    /// Temporarily switches `origin_x` (e.g. `0.0` for full-window draggable Appearance Studio)
    /// and restores it automatically after `f` completes.
    pub fn with_window_origin<R>(&mut self, f: impl FnOnce(&mut liquid_glass_win::Canvas) -> R) -> R {
        let prev = self.inner.origin_x;
        self.inner.origin_x = 0.0;
        let out = f(&mut self.inner);
        self.inner.origin_x = prev;
        out
    }

    #[cfg(test)]
    pub fn clear_transparent(&mut self) {
        self.inner.clear_transparent();
    }

    pub fn size(&self) -> (usize, usize) {
        self.inner.size()
    }

    pub fn logical_size(&self) -> (f32, f32) {
        let (w, h) = self.inner.size();
        let sc = self.inner.scale().max(0.5);
        ((w as f32 / sc - self.origin).max(1.0), (h as f32 / sc).max(1.0))
    }

    pub fn scale(&self) -> f32 {
        self.inner.scale()
    }

    pub fn opacity(&self) -> f32 {
        self.inner.uniforms.opacity()
    }

    pub fn blur(&self) -> f32 {
        self.inner.uniforms.blur()
    }

    pub fn is_solid(&self) -> bool {
        self.inner.uniforms.is_solid()
    }

    pub fn pixels(&self) -> &[u32] {
        self.inner.pixels()
    }

    #[cfg(test)]
    pub fn content(&self) -> &[u32] {
        &self.inner.content
    }

    pub fn pixel_span(&self, r: Rect) -> (u32, u32) {
        let sc = self.inner.scale().max(0.5);
        (
            (r.w * sc).round().max(1.0) as u32,
            (r.h * sc).round().max(1.0) as u32,
        )
    }

    pub fn register(&mut self, r: Rect) {
        self.inner.origin_x = self.origin;
        self.controls.push(r);
        self.inner.register(r);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_glass(
        &mut self,
        r: Rect,
        radius: f32,
        corner: GlassCorner,
        kind: GlassKind,
        z_layer: u8,
        tint_rgb: u32,
        tint_strength: f32,
        hover: f32,
        pressed: f32,
        active: f32,
        bevel_scale: f32,
    ) {
        self.inner.origin_x = self.origin;
        self.inner.push_glass(
            r,
            radius,
            corner,
            kind,
            z_layer,
            tint_rgb,
            tint_strength,
            hover,
            pressed,
            active,
            bevel_scale,
        );
    }

    pub fn set_uniforms(&mut self, uniforms: FrameUniforms) {
        self.inner.uniforms = uniforms;
    }

    pub fn cut_ink(&mut self, r: Rect, radius: f32) {
        self.inner.origin_x = self.origin;
        self.inner.cut_ink(r, radius);
    }

    pub fn snapshot_overlay_bg(&mut self, r: Rect, radius: f32, _bg_rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.snapshot_and_cut_modal(r, radius, true);
    }

    /// Renders a floating Apple Liquid Glass 2026 modal container at `z = 6`, elevates child
    /// controls above the modal (`glass_z_boost = 7`), and guarantees restoring `glass_z_boost`
    /// and `in_popup` even on early returns.
    #[allow(clippy::too_many_arguments)]
    pub fn with_modal_glass<R>(
        &mut self,
        r: Rect,
        radius: f32,
        panel_rgb: u32,
        border_rgb: u32,
        solid: bool,
        dark: bool,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.in_popup = true;
        if solid || self.rg_fallback {
            self.rounded_ink(
                Rect::new(r.x - 2.0, r.y + 3.0, r.w + 4.0, r.h + 2.0),
                radius + 2.0,
                0,
                36,
            );
            self.cut_ink(r, radius);
            self.rounded_ink(r, radius, panel_rgb, 255);
            self.ring(
                r,
                radius,
                if self.accessibility.high_contrast { 1.5 } else { 1.0 },
                border_rgb,
            );
        } else {
            self.snapshot_overlay_bg(r, radius, panel_rgb);
            self.push_glass(
                r,
                radius,
                GlassCorner::Squircle,
                GlassKind::Modal,
                6,
                panel_rgb,
                if dark { 0.78 } else { 0.84 },
                0.0,
                0.0,
                0.0,
                1.0,
            );
            if self.accessibility.high_contrast {
                self.ring(r, radius, 1.5, border_rgb);
            }
        }
        let prev_boost = self.inner.glass_z_boost;
        self.inner.glass_z_boost = 7;
        let out = f(self);
        self.inner.glass_z_boost = prev_boost;
        self.in_popup = false;
        out
    }

    pub fn fill(&mut self, r: Rect, rgb: u32, alpha: u8) {
        self.inner.origin_x = self.origin;
        self.inner.fill(r, rgb, alpha);
    }

    pub fn rounded(&mut self, r: Rect, radius: f32, rgb: u32, alpha: u8) {
        self.inner.origin_x = self.origin;
        self.inner.rounded(r, radius, rgb, alpha);
    }

    pub fn rounded_ink(&mut self, r: Rect, radius: f32, rgb: u32, alpha: u8) {
        self.inner.origin_x = self.origin;
        self.inner.rounded_ink(r, radius, rgb, alpha);
    }

    pub fn ring(&mut self, r: Rect, radius: f32, width: f32, rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.ring(r, radius, width, rgb);
    }

    pub fn ring_alpha(&mut self, r: Rect, radius: f32, width: f32, rgb: u32, alpha: u8) {
        self.inner.origin_x = self.origin;
        self.inner.ring_alpha(r, radius, width, rgb, alpha);
    }

    pub fn border(&mut self, r: Rect, rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.border(r, rgb);
    }

    /// Renders a card surface: real GPU `GlassKind::Card` squircle when Liquid Glass is active,
    /// or a crisp rounded matte surface in Solid / Reduce Transparency mode.
    pub fn surface(&mut self, r: Rect, fill: u32, border: u32) {
        self.inner.origin_x = self.origin;
        let radius = if r.w.min(r.h) >= 48.0 {
            16.0
        } else {
            (r.h * 0.28).clamp(6.0, 12.0)
        };
        if self.inner.uniforms.is_solid() || self.rg_fallback {
            self.inner.rounded_ink(r, radius, fill, 255);
            self.inner.ring_alpha(r, radius, 1.0, border, 220);
        } else {
            self.inner.rounded(r, radius, fill, 255);
            let tint_s = if self.inner.uniforms.is_dark() {
                0.28
            } else {
                0.42
            };
            self.inner.push_glass(
                r,
                radius,
                GlassCorner::Squircle,
                GlassKind::Card,
                1,
                fill,
                tint_s,
                0.0,
                0.0,
                0.0,
                1.0,
            );
            if self.accessibility.high_contrast {
                self.inner.ring_alpha(r, radius, 1.2, border, 255);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.line(x0, y0, x1, y1, width, rgb);
    }

    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, rgb: u32, dashed: bool) {
        self.inner.origin_x = self.origin;
        self.inner.polyline(pts, width, rgb, dashed);
    }

    pub fn dot(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.dot(cx, cy, radius, rgb);
    }

    pub fn chart_area(&mut self, pts: &[(f32, f32)], baseline_y: f32, rgb: u32) {
        self.inner.origin_x = self.origin;
        self.inner.chart_area(pts, baseline_y, rgb);
    }

    pub fn blit_bgra(&mut self, r: Rect, src_w: u32, src_h: u32, bgra: &[u8]) {
        self.inner.origin_x = self.origin;
        self.inner.blit_bgra(r, src_w, src_h, bgra);
    }

    /// Blits opaque media/thumbnails into the foreground semantic plane so window translucency
    /// never makes preview photography/video or the Touch avatar transparent.
    pub fn blit_plane(&mut self, r: Rect, src_w: u32, src_h: u32, bgra: &[u8]) {
        self.inner.origin_x = self.origin;
        self.inner.blit_plane(r, src_w, src_h, bgra);
    }

    pub fn measure(&self, font: Font, px: f32, text: &str) -> f32 {
        self.inner.measure(Self::map_font(font), px, text)
    }

    pub fn fitting_bytes(&self, font: Font, px: f32, text: &str, max_w: f32, from_end: bool) -> usize {
        self.inner
            .fitting_bytes(Self::map_font(font), px, text, max_w, from_end)
    }

    pub fn text(&mut self, font: Font, px: f32, x: f32, y: f32, rgb: u32, text: &str) {
        self.inner.origin_x = self.origin;
        self.inner.text(Self::map_font(font), px, x, y, rgb, text);
        if self.audit_labels {
            let w = self.inner.measure(Self::map_font(font), px, text);
            self.audit_text
                .push((Rect::new(x, y, w, px * 1.3), rgb, text.to_owned()));
        }
    }

    pub fn text_clip(&mut self, font: Font, px: f32, r: Rect, rgb: u32, text: &str, center: bool) {
        self.inner.origin_x = self.origin;
        self.inner
            .text_clip(Self::map_font(font), px, r, rgb, text, center);
        if self.audit_labels {
            self.audit_text.push((r, rgb, text.to_owned()));
        }
    }

    #[cfg(test)]
    pub fn save_bmp(&self, path: &Path) -> Result<(), String> {
        self.inner.save_bmp(path).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    pub fn save_composite(&self, path: &Path, frame: &[u32]) -> Result<(), String> {
        self.inner
            .save_composite(path, frame)
            .map_err(|e| e.to_string())
    }

    pub fn hover_signature(&self, mx_local: f32, my: f32) -> u64 {
        self.inner
            .hover_signature(mx_local + self.origin, my, crate::ui::RAIL, 65.0)
    }

    /// Legacy no-op helpers retained for compact non-expanded tests.
    pub fn backdrop(&mut self, _bg: u32, _panel: u32, _accent: u32, _opacity: u8, _contacts: bool) {}
    pub fn protect(&mut self, _r: Rect) {}
    pub fn toolbar(&mut self, r: Rect) {
        self.push_glass(
            r,
            r.h * 0.5,
            GlassCorner::Capsule,
            GlassKind::Capsule,
            1,
            0x20_242e,
            0.34,
            0.0,
            0.0,
            0.0,
            1.0,
        );
    }
    pub fn lens(&mut self, r: Rect, active: bool) {
        self.push_glass(
            r,
            r.h * 0.5,
            GlassCorner::Capsule,
            GlassKind::ActiveBlob,
            2,
            0x78_b7ff,
            if active { 0.36 } else { 0.16 },
            0.25,
            0.0,
            if active { 1.0 } else { 0.0 },
            1.15,
        );
    }
}
