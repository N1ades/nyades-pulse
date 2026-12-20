//! Watch D3 Custom Screen Constructor ("Screen Studio"):
//! 408×480 procedural + photo/video + HUD frame + alpha PNG sticker + Cyrillic/Latin text compositor,
//! pure-Rust PNG overlay encoder for ffmpeg video compositing, and one local working copy.

use crate::canvas::{blend_bgra_over, draw_text_onto_bgra};
#[cfg(not(feature = "study"))]
use crate::config;
use crate::diagnostics::{Operation, Outcome, Subsystem, record as diagnose};
use crate::proto::{GalleryWidget, WatchFaceLayout};
use crate::win::{self, CropSpec};
use std::fmt::Write as _;
#[cfg(not(feature = "study"))]
use std::fs;
use std::path::Path;

mod backings;
pub mod preview;
pub mod layout_auto;
pub mod thumbs;
pub use backings::{BackStyle, Backdrop, clock_box, CORNERS};

// Existing photo crop, FFmpeg and preview limits, not firmware capabilities.
pub(crate) const MAX_CROP_ZOOM: f32 = 4.;
pub(crate) const VIDEO_CAPS: std::ops::RangeInclusive<u8> = 2..=10;

pub const COLOR_SWATCHES: [u32; 12] = [
    0xFF_FFFF, // Pure White
    0xE8_ECF4, // Ice Silver
    0x6C_B8FF, // Studio Cyan
    0xB9_A2FF, // Nyades Violet
    0xFF_6B9D, // Neon Rose
    0x4A_DE80, // Pulse Mint
    0xFF_B554, // Warm Amber
    0xFF_6B4A, // Coral Red
    0x16_2447, // Deep Indigo
    0x24_1136, // Dark Plum
    0x12_141A, // Carbon Slate
    0x00_0000, // True Black
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenMode {
    #[default]
    Photo,
    Video,
}

impl ScreenMode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Video => "video",
        }
    }
    pub fn parse(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("video") { Self::Video } else { Self::Photo }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BgKind {
    #[default]
    StudioGrid,
    Solid,
    LinearGrad,
    RadialGlow,
    Synthwave,
    DiagonalStripes,
    HorizonRings,
    Image,
    Video,
}

impl BgKind {
    pub const PROCEDURAL: [Self; 7] = [
        Self::StudioGrid,
        Self::Solid,
        Self::LinearGrad,
        Self::RadialGlow,
        Self::Synthwave,
        Self::DiagonalStripes,
        Self::HorizonRings,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::StudioGrid => "grid",
            Self::Solid => "solid",
            Self::LinearGrad => "linear",
            Self::RadialGlow => "radial",
            Self::Synthwave => "synth",
            Self::DiagonalStripes => "stripes",
            Self::HorizonRings => "rings",
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::StudioGrid => "Studio Grid",
            Self::Solid => "Solid",
            Self::LinearGrad => "Gradient",
            Self::RadialGlow => "Radial Glow",
            Self::Synthwave => "Synthwave",
            Self::DiagonalStripes => "Stripes",
            Self::HorizonRings => "Radar Rings",
            Self::Image => "Custom Photo",
            Self::Video => "Video / GIF",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "solid" => Self::Solid,
            "linear" => Self::LinearGrad,
            "radial" => Self::RadialGlow,
            "synth" => Self::Synthwave,
            "stripes" => Self::DiagonalStripes,
            "rings" => Self::HorizonRings,
            "image" => Self::Image,
            "video" => Self::Video,
            _ => Self::StudioGrid,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameKind {
    Brackets,
    None,
    Hairline,
    Reticle,
    #[default]
    Scrim,
    SplitCard,
}

impl FrameKind {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Hairline,
        Self::Brackets,
        Self::Reticle,
        Self::Scrim,
        Self::SplitCard,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Hairline => "hairline",
            Self::Brackets => "brackets",
            Self::Reticle => "reticle",
            Self::Scrim => "scrim",
            Self::SplitCard => "split",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Hairline => "Hairline",
            Self::Brackets => "Brackets",
            Self::Reticle => "HUD Reticle",
            Self::Scrim => "Edge Scrim",
            Self::SplitCard => "Split Rule",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "none" => Self::None,
            "hairline" => Self::Hairline,
            "reticle" => Self::Reticle,
            "scrim" => Self::Scrim,
            "split" => Self::SplitCard,
            "brackets" => Self::Brackets,
            _ => Self::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLayer {
    pub text: String,
    pub brand_font: bool,
    pub size: u16,  // 12..=56 px on 408×480 watch canvas
    pub x_pct: i8,  // -100..=100; center to edge
    pub y_pct: i8,  // -100..=100; center to edge
    pub color: u32, // 0xRRGGBB
    pub shadow: bool,
}

impl Default for TextLayer {
    fn default() -> Self {
        Self {
            text: String::new(),
            brand_font: true,
            size: 24,
            x_pct: 0,
            y_pct: 48,
            color: 0xFF_FFFF,
            shadow: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickerLayer {
    pub path: String,
    pub scale_pct: u8, // 0..=100; zero hides the sticker but keeps its source
    pub x_pct: i8,     // -100..=100; center to edge
    pub y_pct: i8,     // -100..=100; center to edge
}

impl StickerLayer {
    pub fn visible(&self) -> bool {
        self.scale_pct != 0 && !self.path.is_empty()
    }
}

impl Default for StickerLayer {
    fn default() -> Self {
        Self { path: String::new(), scale_pct: 42, x_pct: 0, y_pct: 12 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenDesign {
    pub name: String,
    pub mode: ScreenMode,
    pub bg_kind: BgKind,
    pub bg_path: String,
    pub bg_color_a: u32,
    pub bg_color_b: u32,
    pub bg_dim: u8, // 0..=100%
    pub crop: CropSpec,
    pub clip_secs: u8, // output cap, not padding
    pub speed_pct: u16,
    pub clock_back: Backdrop,
    pub widgets_back: Backdrop,
    pub frame_kind: FrameKind,
    pub frame_color: u32,
    pub layout: WatchFaceLayout,
    pub text: TextLayer,
    pub sticker: StickerLayer,
}

impl Default for ScreenDesign {
    fn default() -> Self {
        Self {
            name: "Screen".into(),
            mode: ScreenMode::Photo,
            bg_kind: BgKind::StudioGrid,
            bg_path: String::new(),
            bg_color_a: 0x08_0B12,
            bg_color_b: 0x6C_B8FF,
            bg_dim: 0,
            crop: CropSpec::default(),
            clip_secs: 4,
            speed_pct: 100,
            clock_back: Backdrop::default(),
            widgets_back: Backdrop::default(),
            frame_kind: FrameKind::default(),
            frame_color: 0x6C_B8FF,
            layout: WatchFaceLayout { size: 2, ..Default::default() },
            text: TextLayer::default(),
            sticker: StickerLayer::default(),
        }
    }
}

impl ScreenDesign {
    pub fn has_overlay(&self) -> bool {
        self.bg_dim > 0
            || self.clock_back.active()
            || (self.widgets_back.active() && self.layout.widgets.iter().any(|w|*w!=GalleryWidget::None))
            || self.frame_kind != FrameKind::None
            || !self.text.text.trim().is_empty()
            || self.sticker.visible()
    }

    pub fn clock_rgb(&self) -> u32 {
        let hex = self.layout.color.trim_start_matches('#');
        let rgb_hex = if hex.len() == 8 { hex.get(2..8).unwrap_or("FFFFFF") } else { hex };
        u32::from_str_radix(rgb_hex, 16).unwrap_or(0xFF_FFFF)
    }

    pub fn set_clock_rgb(&mut self, rgb: u32) {
        self.layout.color = format!("#FF{:06X}", rgb & 0xFF_FFFF);
    }
}

/// Curated 1-click Screen Studio style presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioPreset {
    Minimal,
    LiquidGlass,
    NeonHud,
    PhotoCard,
}

impl StudioPreset {
    pub const ALL: [Self; 4] = [
        Self::Minimal,
        Self::LiquidGlass,
        Self::NeonHud,
        Self::PhotoCard,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Minimal => "Minimal",
            Self::LiquidGlass => "Liquid Glass",
            Self::NeonHud => "Neon HUD",
            Self::PhotoCard => "Photo Card",
        }
    }

    /// Applies this visual preset to `design`. When custom media (photo or video) is already
    /// loaded, preserves the user's media path and crop while updating typography, widgets,
    /// backings, framing, and dim.
    pub fn apply(self, design: &mut ScreenDesign) {
        let has_media =
            matches!(design.bg_kind, BgKind::Image | BgKind::Video) && !design.bg_path.is_empty();
        match self {
            Self::Minimal => {
                design.name = "Minimal".into();
                if !has_media {
                    design.mode = ScreenMode::Photo;
                    design.bg_kind = BgKind::RadialGlow;
                    design.bg_color_a = 0x0B_0E14;
                    design.bg_color_b = 0x47_5569;
                }
                design.bg_dim = if has_media { 18 } else { 0 };
                design.frame_kind = FrameKind::Hairline;
                design.frame_color = 0xE8_ECF4;
                design.clock_back = Backdrop {
                    style: BackStyle::Shadow,
                    opacity: 44,
                    tint: 0x00_0000,
                };
                design.widgets_back = Backdrop::default();
                design.layout = WatchFaceLayout {
                    style: 6,
                    font: 1,
                    size: 2,
                    pos: 1,
                    color: "#FFFFFFFF".into(),
                    wrist_switch: design.layout.wrist_switch,
                    widgets: [
                        GalleryWidget::Date,
                        GalleryWidget::Battery,
                        GalleryWidget::None,
                        GalleryWidget::None,
                    ],
                }
                .normalized();
            }
            Self::LiquidGlass => {
                design.name = "Liquid Glass".into();
                if !has_media {
                    design.mode = ScreenMode::Photo;
                    design.bg_kind = BgKind::LinearGrad;
                    design.bg_color_a = 0x08_121E;
                    design.bg_color_b = 0x1E_4B6B;
                }
                design.bg_dim = if has_media { 14 } else { 0 };
                design.frame_kind = FrameKind::Scrim;
                design.frame_color = 0x6C_B8FF;
                design.clock_back = Backdrop {
                    style: BackStyle::Glass,
                    opacity: 54,
                    tint: 0x17_2334,
                };
                design.widgets_back = Backdrop {
                    style: BackStyle::Glass,
                    opacity: 48,
                    tint: 0x17_2334,
                };
                design.layout = WatchFaceLayout {
                    style: 2,
                    font: 1,
                    size: 2,
                    pos: 1,
                    color: "#FFF4F8FF".into(),
                    wrist_switch: design.layout.wrist_switch,
                    widgets: [
                        GalleryWidget::HeartRate,
                        GalleryWidget::Battery,
                        GalleryWidget::Steps,
                        GalleryWidget::Weather,
                    ],
                }
                .normalized();
            }
            Self::NeonHud => {
                design.name = "Neon HUD".into();
                if !has_media {
                    design.mode = ScreenMode::Photo;
                    design.bg_kind = BgKind::Synthwave;
                    design.bg_color_a = 0x16_0A28;
                    design.bg_color_b = 0xFF_4D94;
                }
                design.bg_dim = if has_media { 22 } else { 10 };
                design.frame_kind = FrameKind::Reticle;
                design.frame_color = 0xFF_6B9D;
                design.clock_back = Backdrop {
                    style: BackStyle::Plate,
                    opacity: 46,
                    tint: 0x50_4460,
                };
                design.widgets_back = Backdrop {
                    style: BackStyle::Shadow,
                    opacity: 52,
                    tint: 0x00_0000,
                };
                design.layout = WatchFaceLayout {
                    style: 4,
                    font: 4,
                    size: 2,
                    pos: 6,
                    color: "#FFFFE6F0".into(),
                    wrist_switch: design.layout.wrist_switch,
                    widgets: [
                        GalleryWidget::HeartRate,
                        GalleryWidget::SpO2,
                        GalleryWidget::BloodPressure,
                        GalleryWidget::Stress,
                    ],
                }
                .normalized();
            }
            Self::PhotoCard => {
                design.name = "Photo Card".into();
                if !has_media {
                    design.mode = ScreenMode::Photo;
                    design.bg_kind = BgKind::RadialGlow;
                    design.bg_color_a = 0x11_0E1A;
                    design.bg_color_b = 0xB9_A2FF;
                }
                design.bg_dim = if has_media { 16 } else { 8 };
                design.frame_kind = FrameKind::Scrim;
                design.frame_color = 0xFF_FFFF;
                design.clock_back = Backdrop {
                    style: BackStyle::Glass,
                    opacity: 52,
                    tint: 0x00_0000,
                };
                design.widgets_back = Backdrop {
                    style: BackStyle::Shadow,
                    opacity: 48,
                    tint: 0x00_0000,
                };
                design.layout = WatchFaceLayout {
                    style: 6,
                    font: 2,
                    size: 2,
                    pos: 3,
                    color: "#FFFFFFFF".into(),
                    wrist_switch: design.layout.wrist_switch,
                    widgets: [
                        GalleryWidget::None,
                        GalleryWidget::None,
                        GalleryWidget::HeartRate,
                        GalleryWidget::Battery,
                    ],
                }
                .normalized();
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PulseFaceFile {
    format: String,
    name: String,
    mode: String,
    bg_kind: String,
    #[serde(default)]
    bg_color_a: String,
    #[serde(default)]
    bg_color_b: String,
    #[serde(default)]
    bg_dim: u8,
    #[serde(default = "default_zoom")]
    crop_zoom: f32,
    #[serde(default)]
    crop_pan_x: f32,
    #[serde(default)]
    crop_pan_y: f32,
    #[serde(default = "default_clip")]
    clip_secs: u8,
    #[serde(default = "default_speed")]
    speed_pct: u16,
    #[serde(default)]
    clock_back: String,
    #[serde(default)]
    widgets_back: String,
    #[serde(default)]
    frame_kind: String,
    #[serde(default)]
    frame_color: String,
    #[serde(default = "default_one")]
    style: u8,
    #[serde(default = "default_one")]
    font: u8,
    #[serde(default = "default_two")]
    size: u8,
    #[serde(default = "default_one")]
    pos: u8,
    #[serde(default = "default_white_hex")]
    clock_color: String,
    #[serde(default)]
    wrist_switch: bool,
    #[serde(default)]
    widgets: Vec<String>,
    #[serde(default)]
    text: String,
    #[serde(default = "default_true")]
    text_brand: bool,
    #[serde(default = "default_text_size")]
    text_size: u16,
    #[serde(default)]
    text_x: i8,
    #[serde(default = "default_text_y")]
    text_y: i8,
    #[serde(default)]
    text_color: String,
    #[serde(default = "default_true")]
    text_shadow: bool,
    #[serde(default = "default_sticker_scale")]
    sticker_scale: u8,
    #[serde(default)]
    sticker_x: i8,
    #[serde(default = "default_sticker_y")]
    sticker_y: i8,
}

const fn default_zoom() -> f32 { 1.0 }
const fn default_clip() -> u8 { 4 }
const fn default_speed() -> u16 { 100 }
const fn default_one() -> u8 { 1 }
const fn default_two() -> u8 { 2 }
const fn default_true() -> bool { true }
const fn default_text_size() -> u16 { 24 }
const fn default_text_y() -> i8 { 48 }
const fn default_sticker_scale() -> u8 { 42 }
const fn default_sticker_y() -> i8 { 12 }
fn default_white_hex() -> String { "#FFFFFFFF".to_owned() }

/// Exports a Screen Studio design to portable `.pulseface` JSON without leaking private local file paths.
pub fn export_pulseface_json(d: &ScreenDesign) -> Result<String, String> {
    let l = d.layout.normalized();
    let doc = PulseFaceFile {
        format: "nyades-pulseface-v1".into(),
        name: d.name.clone(),
        mode: d.mode.key().into(),
        bg_kind: d.bg_kind.key().into(),
        bg_color_a: format!("{:06X}", d.bg_color_a & 0xFF_FFFF),
        bg_color_b: format!("{:06X}", d.bg_color_b & 0xFF_FFFF),
        bg_dim: d.bg_dim.min(100),
        crop_zoom: d.crop.zoom.clamp(1.0, MAX_CROP_ZOOM),
        crop_pan_x: d.crop.pan_x.clamp(-1.0, 1.0),
        crop_pan_y: d.crop.pan_y.clamp(-1.0, 1.0),
        clip_secs: d.clip_secs.clamp(*VIDEO_CAPS.start(), *VIDEO_CAPS.end()),
        speed_pct: d.speed_pct.clamp(25, 300),
        clock_back: d.clock_back.encode(),
        widgets_back: d.widgets_back.encode(),
        frame_kind: d.frame_kind.key().into(),
        frame_color: format!("{:06X}", d.frame_color & 0xFF_FFFF),
        style: l.style,
        font: l.font,
        size: l.size,
        pos: l.pos,
        clock_color: l.color,
        wrist_switch: l.wrist_switch,
        widgets: l.widgets.iter().map(|w| w.key().to_owned()).collect(),
        text: d.text.text.clone(),
        text_brand: d.text.brand_font,
        text_size: d.text.size.clamp(12, 56),
        text_x: d.text.x_pct.clamp(-100, 100),
        text_y: d.text.y_pct.clamp(-100, 100),
        text_color: format!("{:06X}", d.text.color & 0xFF_FFFF),
        text_shadow: d.text.shadow,
        sticker_scale: d.sticker.scale_pct.min(100),
        sticker_x: d.sticker.x_pct.clamp(-100, 100),
        sticker_y: d.sticker.y_pct.clamp(-100, 100),
    };
    serde_json::to_string_pretty(&doc).map_err(|e| format!("Serialize .pulseface: {e}"))
}

/// Imports a `.pulseface` JSON project, preserving any currently loaded local background media
/// when the imported preset expects a photo or video backdrop.
pub fn import_pulseface_json(raw: &str, existing: &ScreenDesign) -> Result<ScreenDesign, String> {
    let doc: PulseFaceFile =
        serde_json::from_str(raw).map_err(|e| format!("Invalid .pulseface JSON: {e}"))?;
    if doc.format != "nyades-pulseface-v1" {
        return Err(format!("Unsupported .pulseface format: {}", doc.format));
    }
    let parse_hex = |s: &str, fallback: u32| -> u32 {
        u32::from_str_radix(s.trim().trim_start_matches('#'), 16)
            .map_or(fallback, |c| c & 0xFF_FFFF)
    };
    let mut d = ScreenDesign::default();
    if !doc.name.trim().is_empty() {
        d.name = doc.name.trim().chars().take(48).collect();
    }
    d.mode = ScreenMode::parse(&doc.mode);
    let parsed_bg = BgKind::parse(&doc.bg_kind);
    d.bg_color_a = parse_hex(&doc.bg_color_a, d.bg_color_a);
    d.bg_color_b = parse_hex(&doc.bg_color_b, d.bg_color_b);
    d.bg_dim = doc.bg_dim.min(100);
    if matches!(parsed_bg, BgKind::Image | BgKind::Video) {
        if !existing.bg_path.is_empty() {
            d.bg_kind = parsed_bg;
            d.bg_path = existing.bg_path.clone();
        } else {
            d.bg_kind = BgKind::RadialGlow;
            d.mode = ScreenMode::Photo;
        }
    } else {
        d.bg_kind = parsed_bg;
    }
    d.crop = CropSpec {
        zoom: if doc.crop_zoom.is_finite() { doc.crop_zoom.clamp(1.0, MAX_CROP_ZOOM) } else { 1.0 },
        pan_x: if doc.crop_pan_x.is_finite() { doc.crop_pan_x.clamp(-1.0, 1.0) } else { 0.0 },
        pan_y: if doc.crop_pan_y.is_finite() { doc.crop_pan_y.clamp(-1.0, 1.0) } else { 0.0 },
    };
    d.clip_secs = doc.clip_secs.clamp(*VIDEO_CAPS.start(), *VIDEO_CAPS.end());
    d.speed_pct = doc.speed_pct.clamp(25, 300);
    d.clock_back = Backdrop::parse(&doc.clock_back).unwrap_or_default();
    d.widgets_back = Backdrop::parse(&doc.widgets_back).unwrap_or_default();
    d.frame_kind = FrameKind::parse(&doc.frame_kind);
    d.frame_color = parse_hex(&doc.frame_color, d.frame_color);
    let mut widgets = [GalleryWidget::None; 4];
    for (slot, kw) in widgets.iter_mut().zip(doc.widgets.iter()) {
        *slot = GalleryWidget::from_key(kw);
    }
    let clock_color = if doc.clock_color.starts_with('#') && doc.clock_color.len() == 9 {
        doc.clock_color
    } else {
        "#FFFFFFFF".to_owned()
    };
    d.layout = WatchFaceLayout {
        style: doc.style,
        font: doc.font,
        size: doc.size,
        pos: doc.pos,
        color: clock_color,
        wrist_switch: doc.wrist_switch,
        widgets,
    }
    .normalized();
    d.text = TextLayer {
        text: doc.text.chars().take(64).collect(),
        brand_font: doc.text_brand,
        size: doc.text_size.clamp(12, 56),
        x_pct: doc.text_x.clamp(-100, 100),
        y_pct: doc.text_y.clamp(-100, 100),
        color: parse_hex(&doc.text_color, 0xFF_FFFF),
        shadow: doc.text_shadow,
    };
    d.sticker = StickerLayer {
        path: existing.sticker.path.clone(),
        scale_pct: doc.sticker_scale.min(100),
        x_pct: doc.sticker_x.clamp(-100, 100),
        y_pct: doc.sticker_y.clamp(-100, 100),
    };
    Ok(d)
}

/// Frozen input for the native export regression test. Never load these into the app.
#[cfg(test)]
#[allow(clippy::too_many_lines)]
pub fn builtin_presets() -> Vec<ScreenDesign> {
    vec![
        ScreenDesign {
            name: "Nyades Studio".into(),
            mode: ScreenMode::Photo,
            bg_kind: BgKind::StudioGrid,
            bg_path: String::new(),
            bg_color_a: 0x08_0B12,
            bg_color_b: 0x6C_B8FF,
            bg_dim: 0,
            crop: CropSpec::default(),
            clip_secs: 4,
            speed_pct: 100,
            clock_back: Backdrop::default(),
            widgets_back: Backdrop::default(),
            frame_kind: FrameKind::Brackets,
            frame_color: 0x6C_B8FF,
            layout: WatchFaceLayout {
                style: 2,
                font: 1,
                size: 2,
                pos: 1,
                color: "#FFFFFFFF".into(),
                wrist_switch: false,
                widgets: [GalleryWidget::HeartRate, GalleryWidget::Battery, GalleryWidget::Steps, GalleryWidget::Weather],
            },
            text: TextLayer {
                text: "NYADES".into(),
                brand_font: true,
                size: 26,
                x_pct: 0,
                y_pct: 46,
                color: 0x6C_B8FF,
                shadow: true,
            },
            sticker: StickerLayer::default(),
        },
        ScreenDesign {
            name: "Cyber HUD".into(),
            mode: ScreenMode::Photo,
            bg_kind: BgKind::Synthwave,
            bg_path: String::new(),
            bg_color_a: 0x1A_0A2E,
            bg_color_b: 0xFF_4D94,
            bg_dim: 15,
            crop: CropSpec::default(),
            clip_secs: 4,
            speed_pct: 100,
            clock_back: Backdrop::default(),
            widgets_back: Backdrop::default(),
            frame_kind: FrameKind::Reticle,
            frame_color: 0xFF_6B9D,
            layout: WatchFaceLayout {
                style: 4,
                font: 4,
                size: 2,
                pos: 6,
                color: "#FFFFE6F0".into(),
                wrist_switch: true,
                widgets: [GalleryWidget::None, GalleryWidget::Battery, GalleryWidget::HeartRate, GalleryWidget::SpO2],
            },
            text: TextLayer {
                text: "WATCH D3".into(),
                brand_font: true,
                size: 22,
                x_pct: 0,
                y_pct: 52,
                color: 0xFF_FFFF,
                shadow: true,
            },
            sticker: StickerLayer::default(),
        },
        ScreenDesign {
            name: "Horizon Radar".into(),
            mode: ScreenMode::Photo,
            bg_kind: BgKind::HorizonRings,
            bg_path: String::new(),
            bg_color_a: 0x05_0B0A,
            bg_color_b: 0x4A_DE80,
            bg_dim: 0,
            crop: CropSpec::default(),
            clip_secs: 4,
            speed_pct: 100,
            clock_back: Backdrop::default(),
            widgets_back: Backdrop::default(),
            frame_kind: FrameKind::Hairline,
            frame_color: 0x4A_DE80,
            layout: WatchFaceLayout {
                style: 7,
                font: 2,
                size: 2,
                pos: 2,
                color: "#FF4ADE80".into(),
                wrist_switch: false,
                widgets: [GalleryWidget::HeartRate, GalleryWidget::BloodPressure, GalleryWidget::None, GalleryWidget::None],
            },
            text: TextLayer {
                text: "PULSE LINK".into(),
                brand_font: false,
                size: 18,
                x_pct: 0,
                y_pct: -40,
                color: 0x4A_DE80,
                shadow: true,
            },
            sticker: StickerLayer::default(),
        },
        ScreenDesign {
            name: "Photo Showcase".into(),
            mode: ScreenMode::Photo,
            bg_kind: BgKind::RadialGlow,
            bg_path: String::new(),
            bg_color_a: 0x0F_111A,
            bg_color_b: 0xB9_A2FF,
            bg_dim: 10,
            crop: CropSpec::default(),
            clip_secs: 4,
            speed_pct: 100,
            clock_back: Backdrop::default(),
            widgets_back: Backdrop::default(),
            frame_kind: FrameKind::Scrim,
            frame_color: 0xFF_FFFF,
            layout: WatchFaceLayout {
                style: 6,
                font: 1,
                size: 2,
                pos: 1,
                color: "#FFFFFFFF".into(),
                wrist_switch: false,
                widgets: [GalleryWidget::None, GalleryWidget::None, GalleryWidget::Weather, GalleryWidget::HeartRate],
            },
            text: TextLayer {
                text: String::new(),
                brand_font: true,
                size: 22,
                x_pct: 0,
                y_pct: 48,
                color: 0xFF_FFFF,
                shadow: true,
            },
            sticker: StickerLayer::default(),
        },
    ]
}

// A working copy contains one design. Do not read the previous preset library.
fn esc(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn write_fields(out: &mut String, d: &ScreenDesign, coordinate: impl Fn(f32) -> String) {
    let l = d.layout.normalized();
    let _ = writeln!(
        out,
        "name={}\nmode={}\nbg_kind={}\nbg_path={}\nbg_a={:06X}\nbg_b={:06X}\nbg_dim={}\nzoom={}\npan_x={}\npan_y={}\nclip={}\nframe={}\nframe_col={:06X}\nstyle={}\nfont={}\nsize={}\npos={}\nclock_col={}\nwrist={}\nwidgets={},{},{},{}\ntext={}\ntext_brand={}\ntext_size={}\ntext_xy={},{}\ntext_col={:06X}\ntext_sh={}\nsticker={}\nsticker_sc={}\nsticker_xy={},{}\n",
        esc(&d.name),
        d.mode.key(),
        d.bg_kind.key(),
        esc(&d.bg_path),
        d.bg_color_a & 0xFF_FFFF,
        d.bg_color_b & 0xFF_FFFF,
        d.bg_dim,
        coordinate(d.crop.zoom),
        coordinate(d.crop.pan_x),
        coordinate(d.crop.pan_y),
        d.clip_secs,
        d.frame_kind.key(),
        d.frame_color & 0xFF_FFFF,
        l.style,
        l.font,
        l.size,
        l.pos,
        esc(&l.color),
        u8::from(l.wrist_switch),
        l.widgets[0].key(),
        l.widgets[1].key(),
        l.widgets[2].key(),
        l.widgets[3].key(),
        esc(&d.text.text),
        u8::from(d.text.brand_font),
        d.text.size,
        d.text.x_pct,
        d.text.y_pct,
        d.text.color & 0xFF_FFFF,
        u8::from(d.text.shadow),
        esc(&d.sticker.path),
        d.sticker.scale_pct,
        d.sticker.x_pct,
        d.sticker.y_pct,
    );
    if d.speed_pct!=100 { let _=writeln!(out, "speed={}",d.speed_pct); }
    for (key,value) in [("clock_back",d.clock_back),("widgets_back",d.widgets_back)] {
        if value!=Backdrop::default() { let _=writeln!(out,"{key}={}",value.encode()); }
    }
}

// The native compositor's regression fixture compares the previous export byte for byte.
#[cfg(test)]
pub fn serialize_presets(list: &[ScreenDesign]) -> String {
    let mut out = String::new();
    for d in list {
        out.push_str("[screen]\n");
        write_fields(&mut out, d, |v| format!("{v:.3}"));
    }
    out
}

pub(crate) fn serialize_draft(d: &ScreenDesign) -> String {
    let mut out = String::from("[screen-draft-v1]\n");
    write_fields(&mut out, d, |v| v.to_string());
    out.push_str("end=1\n");
    out
}

#[allow(clippy::cognitive_complexity)]
pub(crate) fn parse_draft(raw: &str) -> Option<ScreenDesign> {
    let body = raw.strip_prefix("[screen-draft-v1]\n")?.strip_suffix("end=1\n")?;
    let mut d = ScreenDesign::default();
    for t in body.lines().filter(|line| !line.is_empty()) {
        let (k, v) = t.split_once('=')?;
        match k {
            "end" => return None,
            "name" if !v.is_empty() => v.clone_into(&mut d.name),
            "mode" => d.mode = ScreenMode::parse(v),
            "bg_kind" => d.bg_kind = BgKind::parse(v),
            "bg_path" => v.clone_into(&mut d.bg_path),
            "bg_a" => { if let Ok(c) = u32::from_str_radix(v, 16) { d.bg_color_a = c & 0xFF_FFFF; } }
            "bg_b" => { if let Ok(c) = u32::from_str_radix(v, 16) { d.bg_color_b = c & 0xFF_FFFF; } }
            "bg_dim" => { if let Ok(n) = v.parse::<u8>() { d.bg_dim = n.min(100); } }
            "zoom" => { if let Ok(z) = v.parse::<f32>() && z.is_finite() { d.crop.zoom = z.clamp(1.0, MAX_CROP_ZOOM); } }
            "pan_x" => { if let Ok(x) = v.parse::<f32>() && x.is_finite() { d.crop.pan_x = x.clamp(-1.0, 1.0); } }
            "pan_y" => { if let Ok(y) = v.parse::<f32>() && y.is_finite() { d.crop.pan_y = y.clamp(-1.0, 1.0); } }
            "clip" => { if let Ok(c) = v.parse::<u8>() { d.clip_secs = c.clamp(*VIDEO_CAPS.start(), *VIDEO_CAPS.end()); } }
            "speed" => d.speed_pct=v.parse::<u16>().unwrap_or(100).clamp(25,300),
            "clock_back" => d.clock_back=Backdrop::parse(v).unwrap_or_default(),
            "widgets_back" => d.widgets_back=Backdrop::parse(v).unwrap_or_default(),
            "frame" => d.frame_kind = FrameKind::parse(v),
            "frame_col" => { if let Ok(c) = u32::from_str_radix(v, 16) { d.frame_color = c & 0xFF_FFFF; } }
            "style" => { if let Ok(n) = v.parse::<u8>() { d.layout.style = n; } }
            "font" => { if let Ok(n) = v.parse::<u8>() { d.layout.font = n; } }
            "size" => { if let Ok(n) = v.parse::<u8>() { d.layout.size = n; } }
            "pos" => { if let Ok(n) = v.parse::<u8>() { d.layout.pos = n; } }
            "clock_col" if v.starts_with('#') && v.len() == 9 => v.clone_into(&mut d.layout.color),
            "wrist" => d.layout.wrist_switch = v == "1",
            "widgets" => {
                let parts: Vec<&str> = v.split(',').collect();
                for i in 0..4 {
                    if let (Some(slot), Some(&kw)) = (d.layout.widgets.get_mut(i), parts.get(i)) {
                        *slot = GalleryWidget::from_key(kw);
                    }
                }
            }
            "text" => v.clone_into(&mut d.text.text),
            "text_brand" => d.text.brand_font = v == "1",
            "text_size" => { if let Ok(n) = v.parse::<u16>() { d.text.size = n.clamp(12, 56); } }
            "text_xy" => {
                if let Some((xs, ys)) = v.split_once(',') {
                    if let Ok(x) = xs.parse::<i8>() { d.text.x_pct = x.clamp(-100, 100); }
                    if let Ok(y) = ys.parse::<i8>() { d.text.y_pct = y.clamp(-100, 100); }
                }
            }
            "text_col" => { if let Ok(c) = u32::from_str_radix(v, 16) { d.text.color = c & 0xFF_FFFF; } }
            "text_sh" => d.text.shadow = v == "1",
            "sticker" => v.clone_into(&mut d.sticker.path),
            "sticker_sc" => { if let Ok(n) = v.parse::<u8>() { d.sticker.scale_pct = n.min(100); } }
            "sticker_xy" => {
                if let Some((xs, ys)) = v.split_once(',') {
                    if let Ok(x) = xs.parse::<i8>() { d.sticker.x_pct = x.clamp(-100, 100); }
                    if let Ok(y) = ys.parse::<i8>() { d.sticker.y_pct = y.clamp(-100, 100); }
                }
            }
            _ => {}
        }
    }
    d.layout = d.layout.normalized();
    Some(d)
}

#[cfg(feature = "study")]
static STUDY_DRAFT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(feature = "study")]
pub fn load_draft() -> ScreenDesign {
    STUDY_DRAFT.lock().ok()
        .and_then(|v| v.as_deref().and_then(parse_draft))
        .unwrap_or_default()
}

#[cfg(feature = "study")]
pub fn save_draft(d: &ScreenDesign) -> Result<(), String> {
    *STUDY_DRAFT.lock().map_err(|_| "Study draft unavailable")? = Some(serialize_draft(d));
    Ok(())
}

#[cfg(not(feature = "study"))]
const DRAFT_FILE: &str = "screen-draft.ini";

#[cfg(not(feature = "study"))]
pub fn load_draft() -> ScreenDesign {
    let Ok(dir) = config::data_dir() else {
        diagnose(Subsystem::Studio, Operation::Load, Outcome::Unavailable);
        return ScreenDesign::default();
    };
    let (draft, outcome) = match fs::read_to_string(dir.join(DRAFT_FILE)) {
        Ok(raw) => match parse_draft(&raw) {
            Some(draft) => (Some(draft), Outcome::Ok),
            None => (None, Outcome::Invalid),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (None, Outcome::Defaulted),
        Err(_) => (None, Outcome::Failed),
    };
    diagnose(Subsystem::Studio, Operation::Load, outcome);
    draft.unwrap_or_default()
}

#[cfg(not(feature = "study"))]
pub fn save_draft(d: &ScreenDesign) -> Result<(), String> {
    let written = write_draft(d);
    diagnose(Subsystem::Studio, Operation::Save,
        if written.is_ok() { Outcome::Ok } else { Outcome::Failed });
    written
}

#[cfg(not(feature = "study"))]
fn write_draft(d: &ScreenDesign) -> Result<(), String> {
    use std::io::Write;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "Studio draft locked")?;
    let dir = config::data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("screen-draft.ini.tmp");
    let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(serialize_draft(d).as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(tmp, dir.join(DRAFT_FILE)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// High-Quality Watch D3 408×480 Compositor (BGRA8)
// ---------------------------------------------------------------------------

fn rgb_parts(rgb: u32) -> (f32, f32, f32) {
    (((rgb >> 16) & 0xFF) as f32, ((rgb >> 8) & 0xFF) as f32, (rgb & 0xFF) as f32)
}

fn lerp_u8(a: f32, b: f32, t: f32) -> u8 {
    (a + (b - a) * t.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u8
}

/// Renders procedural background or cropped user photo/video frame into opaque `width × height` `BGRA8`.
pub fn render_background_bgra(
    design: &ScreenDesign,
    media_src: Option<(u32, u32, &[u8])>,
    width: u32,
    height: u32,
) -> Vec<u8> {
    if matches!(design.bg_kind, BgKind::Image | BgKind::Video)
        && let Some((sw, sh, src)) = media_src
        && !src.is_empty()
    {
        return win::crop_resample_bgra(sw, sh, src, width, height, design.crop);
    }

    let (ra, ga, ba) = rgb_parts(design.bg_color_a);
    let (rb, gb, bb) = rgb_parts(design.bg_color_b);
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    let wf = width.max(1) as f32;
    let hf = height.max(1) as f32;
    let step = (width / 10).max(12);

    for py in 0..height {
        let ny = py as f32 / hf;
        for px in 0..width {
            let nx = px as f32 / wf;
            let (cr, cg, cb) = match design.bg_kind {
                BgKind::Solid => (ra as u8, ga as u8, ba as u8),
                BgKind::LinearGrad | BgKind::Image | BgKind::Video => {
                    let frac = (ny * 0.85 + nx * 0.15).clamp(0.0, 1.0);
                    (lerp_u8(ra, rb, frac), lerp_u8(ga, gb, frac), lerp_u8(ba, bb, frac))
                }
                BgKind::RadialGlow => {
                    let dx = (nx - 0.5) * 1.3;
                    let dy = (ny - 0.42) * 1.1;
                    let rad = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    let glow = rad * rad * 0.72;
                    (lerp_u8(ra, rb, glow), lerp_u8(ga, gb, glow), lerp_u8(ba, bb, glow))
                }
                BgKind::Synthwave => {
                    let horizon = 0.58;
                    let base_t = if ny < horizon {
                        (ny / horizon).powf(1.5) * 0.75
                    } else {
                        ((1.0 - (ny - horizon) / (1.0 - horizon)).clamp(0.0, 1.0)).powf(1.2) * 0.55
                    };
                    let mut sr = lerp_u8(ra, rb, base_t);
                    let mut sg = lerp_u8(ga, gb, base_t);
                    let mut sb = lerp_u8(ba, bb, base_t);
                    if ny >= horizon {
                        let depth = ((ny - horizon) * 18.0).powf(0.7);
                        let line_h = (depth.fract() < 0.09) || ((nx - 0.5) * (1.0 + depth * 1.5)).abs().fract() < 0.03;
                        if line_h {
                            sr = lerp_u8(f32::from(sr), rb, 0.48);
                            sg = lerp_u8(f32::from(sg), gb, 0.48);
                            sb = lerp_u8(f32::from(sb), bb, 0.48);
                        }
                    }
                    (sr, sg, sb)
                }
                BgKind::StudioGrid => {
                    let gx = px % step == 0;
                    let gy = py % step == 0;
                    let major = (px % (step * 4) == 0) || (py % (step * 4) == 0);
                    let glow = (1.0 - ((nx - 0.5).hypot(ny - 0.5) * 1.25)).clamp(0.0, 1.0) * 0.14;
                    let mix = if gx || gy { if major { 0.34 } else { 0.16 } } else { glow };
                    (lerp_u8(ra, rb, mix), lerp_u8(ga, gb, mix), lerp_u8(ba, bb, mix))
                }
                BgKind::DiagonalStripes => {
                    let band = ((px + py) / (step / 2).max(4)).is_multiple_of(2);
                    let mix = if band { 0.18 + ny * 0.22 } else { ny * 0.10 };
                    (lerp_u8(ra, rb, mix), lerp_u8(ga, gb, mix), lerp_u8(ba, bb, mix))
                }
                BgKind::HorizonRings => {
                    let dist = ((px as f32 - wf * 0.5).hypot(py as f32 - hf * 0.5)) / (wf * 0.11).max(8.0);
                    let ring = (dist.fract() - 0.5).abs() < 0.045;
                    let cross = (px as i32 - (width / 2) as i32).abs() <= 1 || (py as i32 - (height / 2) as i32).abs() <= 1;
                    let mix = if ring { 0.42 } else if cross { 0.14 } else { (1.0 - dist * 0.15).clamp(0.0, 0.18) };
                    (lerp_u8(ra, rb, mix), lerp_u8(ga, gb, mix), lerp_u8(ba, bb, mix))
                }
            };
            let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
            if let Some(dst) = out.get_mut(idx..idx + 4) {
                dst.copy_from_slice(&[cb, cg, cr, 255]);
            }
        }
    }
    out
}

fn fill_rect_bgra(bgra: &mut [u8], size: (u32, u32), rect: [i32; 4], rgb: u32, alpha: u8) {
    let (width, height) = size;
    let [x0, y0, rw, rh] = rect;
    if alpha == 0 || rw <= 0 || rh <= 0 {
        return;
    }
    let sx = x0.clamp(0, width as i32) as usize;
    let sy = y0.clamp(0, height as i32) as usize;
    let ex = (x0 + rw).clamp(0, width as i32) as usize;
    let ey = (y0 + rh).clamp(0, height as i32) as usize;
    let (cr, cg, cb) = (((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8);
    for py in sy..ey {
        let row = py * (width as usize) * 4;
        for px in sx..ex {
            let idx = row + px * 4;
            if let Some(dst) = bgra.get_mut(idx..idx + 4) {
                blend_bgra_over(dst, cb, cg, cr, alpha);
            }
        }
    }
}

/// Renders transparent straight-alpha `BGRA8` overlay (dim scrim + HUD frame + PNG sticker + custom text).
/// Used both for compositing onto Photo screens AND encoding as a PNG overlay for Video screens!
pub fn render_overlay_bgra(
    design: &ScreenDesign,
    sticker_src: Option<(u32, u32, &[u8])>,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut ov = vec![0u8; (width as usize) * (height as usize) * 4];
    let sc = (width as f32 / 408.0).max(0.25);
    let sz = (width, height);

    // 1. Uniform background dim layer (for crisp clock contrast)
    if design.bg_dim > 0 {
        let alpha = ((u16::from(design.bg_dim.min(100)) * 255) / 100) as u8;
        fill_rect_bgra(&mut ov, sz, [0, 0, width as i32, height as i32], 0x00_0000, alpha);
    }

    // 2. HUD Frame Layer
    let fc = design.frame_color;
    let pad = (12.0 * sc).round() as i32;
    let th = (2.0 * sc).round().max(1.0) as i32;
    let blen = (34.0 * sc).round().max(8.0) as i32;
    let wi = width as i32;
    let hi = height as i32;
    match design.frame_kind {
        FrameKind::None => {}
        FrameKind::Hairline => {
            fill_rect_bgra(&mut ov, sz, [pad, pad, wi - pad * 2, th], fc, 210);
            fill_rect_bgra(&mut ov, sz, [pad, hi - pad - th, wi - pad * 2, th], fc, 210);
            fill_rect_bgra(&mut ov, sz, [pad, pad, th, hi - pad * 2], fc, 210);
            fill_rect_bgra(&mut ov, sz, [wi - pad - th, pad, th, hi - pad * 2], fc, 210);
        }
        FrameKind::Brackets | FrameKind::Reticle => {
            let alpha = 235;
            fill_rect_bgra(&mut ov, sz, [pad, pad, blen, th], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [pad, pad, th, blen], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [wi - pad - blen, pad, blen, th], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [wi - pad - th, pad, th, blen], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [pad, hi - pad - th, blen, th], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [pad, hi - pad - blen, th, blen], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [wi - pad - blen, hi - pad - th, blen, th], fc, alpha);
            fill_rect_bgra(&mut ov, sz, [wi - pad - th, hi - pad - blen, th, blen], fc, alpha);
            if design.frame_kind == FrameKind::Reticle {
                let tick = (14.0 * sc).round().max(4.0) as i32;
                fill_rect_bgra(&mut ov, sz, [wi / 2 - tick, pad, tick * 2, th], fc, 165);
                fill_rect_bgra(&mut ov, sz, [wi / 2 - tick, hi - pad - th, tick * 2, th], fc, 165);
                fill_rect_bgra(&mut ov, sz, [pad, hi / 2 - tick, th, tick * 2], fc, 165);
                fill_rect_bgra(&mut ov, sz, [wi - pad - th, hi / 2 - tick, th, tick * 2], fc, 165);
            }
        }
        FrameKind::Scrim => {
            let band = ((height as f32) * 0.24).round() as usize;
            for row_i in 0..band {
                let frac = 1.0 - (row_i as f32 / band.max(1) as f32);
                let alpha = (frac * frac * 185.0).round() as u8;
                fill_rect_bgra(&mut ov, sz, [0, row_i as i32, wi, 1], 0x00_0000, alpha);
                fill_rect_bgra(&mut ov, sz, [0, hi - 1 - row_i as i32, wi, 1], 0x00_0000, alpha);
            }
        }
        FrameKind::SplitCard => {
            let mid_y = hi / 2;
            fill_rect_bgra(&mut ov, sz, [pad * 2, mid_y, wi - pad * 4, th], fc, 210);
            fill_rect_bgra(&mut ov, sz, [0, mid_y + th, wi, hi - mid_y - th], 0x00_0000, 68);
        }
    }

    // 3. Optional PNG Sticker / Logo Layer (alpha-blended)
    if design.sticker.visible()
        && let Some((sw, sh, sbytes)) = sticker_src
        && sw > 0
        && sh > 0
    {
        let frac = f32::from(design.sticker.scale_pct.min(100)) / 100.0;
        let max_dim = (width as f32) * frac;
        let aspect = (sw as f32) / (sh as f32);
        let (dw, dh) = if aspect >= 1.0 {
            (max_dim.round() as i32, (max_dim / aspect).round() as i32)
        } else {
            ((max_dim * aspect).round() as i32, max_dim.round() as i32)
        };
        // A nonzero percentage can round down to zero on a small canvas or a narrow sticker.
        let (dw, dh) = (dw.max(1), dh.max(1));
        let cx = (width as f32) * (0.5 + f32::from(design.sticker.x_pct) / 200.0);
        let cy = (height as f32) * (0.5 + f32::from(design.sticker.y_pct) / 200.0);
        let ox = (cx - dw as f32 * 0.5).round() as i32;
        let oy = (cy - dh as f32 * 0.5).round() as i32;
        if dw > 0 && dh > 0 {
            for dy in 0..dh {
                let py = oy + dy;
                if py < 0 || py >= hi { continue; }
                let sy = ((dy as u64) * u64::from(sh) / (dh as u64)).min(u64::from(sh - 1)) as usize;
                for dx in 0..dw {
                    let px = ox + dx;
                    if px < 0 || px >= wi { continue; }
                    let sx = ((dx as u64) * u64::from(sw) / (dw as u64)).min(u64::from(sw - 1)) as usize;
                    let sidx = (sy * (sw as usize) + sx) * 4;
                    let didx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                    if let (Some(src_px), Some(dst_px)) = (sbytes.get(sidx..sidx + 4), ov.get_mut(didx..didx + 4))
                        && let Some(&[sb, sg, sr, sa]) = src_px.first_chunk::<4>()
                        && sa > 0
                    {
                        blend_bgra_over(dst_px, sb, sg, sr, sa);
                    }
                }
            }
        }
    }

    // 4. Custom Cyrillic/Latin Text Layer
    let txt = design.text.text.trim();
    if !txt.is_empty() {
        let cx = (width as f32) * (0.5 + f32::from(design.text.x_pct) / 200.0);
        let cy = (height as f32) * (0.5 + f32::from(design.text.y_pct) / 200.0);
        let px = (f32::from(design.text.size.clamp(12, 56)) * sc).max(8.0);
        draw_text_onto_bgra(&mut ov, width, height, design.text.brand_font, px, cx, cy, design.text.color, design.text.shadow, txt);
    }

    backings::bake(design,&mut ov,width,height);
    ov
}

/// Renders the complete composited Watch D3 screen (`w × h` opaque `BGRA8`) matching both preview & hardware!
pub fn render_screen_bgra(
    d: &ScreenDesign,
    media_src: Option<(u32, u32, &[u8])>,
    sticker_src: Option<(u32, u32, &[u8])>,
    w: u32,
    h: u32,
) -> Vec<u8> {
    let mut bg = render_background_bgra(d, media_src, w, h);
    if d.has_overlay() {
        let ov = render_overlay_bgra(d, sticker_src, w, h);
        for (dst, &[sb, sg, sr, sa]) in bg.as_chunks_mut::<4>().0.iter_mut().zip(ov.as_chunks::<4>().0.iter()) {
            if sa > 0 {
                blend_bgra_over(dst, sb, sg, sr, sa);
            }
        }
    }
    bg
}

/// Renders full-resolution `408×480` watch screen (loads media & sticker from disk cleanly).
pub fn render_watch_photo_408x480(d: &ScreenDesign, w: u16, h: u16) -> Result<Vec<u8>, String> {
    let media = if d.bg_kind == BgKind::Image && !d.bg_path.is_empty() {
        let (sw, sh, raw) = win::load_image_bgra_source(Path::new(&d.bg_path)).inspect_err(|_| {
            diagnose(Subsystem::Studio, Operation::Render, Outcome::Failed);
        })?;
        Some((sw, sh, raw))
    } else {
        None
    };
    let sticker = if !d.sticker.visible() {
        None
    } else {
        win::load_image_bgra_source(Path::new(&d.sticker.path)).ok()
    };
    let pixels = render_screen_bgra(
        d,
        media.as_ref().map(|(sw, sh, b)| (*sw, *sh, b.as_slice())),
        sticker.as_ref().map(|(sw, sh, b)| (*sw, *sh, b.as_slice())),
        u32::from(w),
        u32::from(h),
    );
    diagnose(Subsystem::Studio, Operation::Render,
        if d.sticker.visible() && sticker.is_none() { Outcome::Skipped } else { Outcome::Ok });
    Ok(pixels)
}

/// Renders full-resolution `408×480` transparent RGBA PNG overlay for ffmpeg video compositing.
pub fn render_video_overlay_png(d: &ScreenDesign, w: u16, h: u16) -> Option<Vec<u8>> {
    if !d.has_overlay() {
        return None;
    }
    let sticker = if !d.sticker.visible() {
        None
    } else {
        win::load_image_bgra_source(Path::new(&d.sticker.path)).ok()
    };
    let ov = render_overlay_bgra(
        d,
        sticker.as_ref().map(|(sw, sh, b)| (*sw, *sh, b.as_slice())),
        u32::from(w),
        u32::from(h),
    );
    let png = encode_png_bgra(u32::from(w), u32::from(h), &ov);
    diagnose(Subsystem::Studio, Operation::Render,
        if d.sticker.visible() && sticker.is_none() { Outcome::Skipped } else { Outcome::Ok });
    Some(png)
}

// ---------------------------------------------------------------------------
// Minimal Zero-Dependency RGBA PNG Encoder (using miniz_oxide already in Cargo.toml)
// ---------------------------------------------------------------------------

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn push_png_chunk(out: &mut Vec<u8>, tag: [u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&tag);
    out.extend_from_slice(payload);
    let crc = crc32_ieee(out.get(start..).unwrap_or(&[]));
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encodes straight-alpha `BGRA8` (`w × h`) into a valid RGBA PNG byte vector.
pub fn encode_png_bgra(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    let row_bytes = (w as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (h as usize));
    for y in 0..h as usize {
        raw.push(0); // Filter type 0 (None)
        if let Some(src_row) = bgra.get(y * row_bytes..(y + 1) * row_bytes) {
            for &[b, g, r, a] in src_row.as_chunks::<4>().0 {
                raw.extend_from_slice(&[r, g, b, a]);
            }
        }
    }
    let zlib = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 4);
    let mut png = Vec::with_capacity(64 + zlib.len());
    png.extend_from_slice(b"\x89PNG\r\n\x1A\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut png, *b"IHDR", &ihdr);
    push_png_chunk(&mut png, *b"IDAT", &zlib);
    push_png_chunk(&mut png, *b"IEND", &[]);
    png
}

#[cfg(test)]
mod local_backdrop_tests {
    use super::*;

    fn blank_design() -> ScreenDesign {
        ScreenDesign {
            bg_dim: 0,
            frame_kind: FrameKind::None,
            text: TextLayer { text: String::new(), ..Default::default() },
            ..Default::default()
        }
    }

    #[test]
    fn numeric_limits_studio_dim_covers_the_entire_alpha_domain() {
        let mut d = blank_design();
        let original = d.layout.clone();
        for n in 0u8..=100 {
            d.bg_dim = n;
            let stored = serialize_draft(&d);
            let read = &parse_draft(&stored).expect("roundtrip");
            assert_eq!(read.bg_dim, n);
            assert_eq!(read.layout, original);
            let pixels = render_overlay_bgra(read, None, 17, 21);
            let expected = (u16::from(n) * 255 / 100) as u8;
            assert!(pixels.chunks_exact(4).all(|p| p == [0, 0, 0, expected]));
        }
    }

    #[test]
    fn numeric_limits_studio_sticker_zero_hides_without_deleting_the_source() {
        let mut d = blank_design();
        d.sticker.path = "synthetic.png".to_owned();
        let image = Some((1, 1, &[7u8, 63, 241, 255][..]));
        for n in [0u8, 1, 2, 14, 15, 99, 100] {
            d.sticker.scale_pct = n;
            d.sticker.y_pct = 0;
            let stored = serialize_draft(&d);
            let read = &parse_draft(&stored).expect("roundtrip");
            assert_eq!(read.sticker, d.sticker);
            assert_eq!(read.has_overlay(), n > 0);
            let pix = render_overlay_bgra(read, image, 100, 120);
            assert_eq!(pix.chunks_exact(4).filter(|p| p[3] > 0).count(), usize::from(n).pow(2));
        }
    }

    #[test]
    fn numeric_limits_studio_edges_roundtrip_and_clip_to_the_canvas() {
        let mut d = blank_design();
        d.sticker.path = "synthetic.png".to_owned();
        d.sticker.scale_pct = 10;
        let image = Some((1, 1, &[17u8, 101, 202, 255][..]));
        for n in -100i8..=100 {
            d.sticker.x_pct = n;
            d.sticker.y_pct = -n;
            d.text.x_pct = -n;
            d.text.y_pct = n;
            let stored = serialize_draft(&d);
            let read = &parse_draft(&stored).expect("roundtrip");
            assert_eq!(read.sticker, d.sticker);
            assert_eq!(read.text, d.text);
            if n.unsigned_abs() == 100 {
                let pix = render_overlay_bgra(read, image, 100, 120);
                assert_eq!(pix.chunks_exact(4).filter(|p| p[3] > 0).count(), 25);
                let corner = if n < 0 { 119 * 100 } else { 99 };
                assert_eq!(pix[corner * 4 + 3], 255);
            }
        }
    }
    #[test]
    fn separate_backdrops_are_local_persistent_and_never_part_of_the_native_descriptor() -> Result<(), String> {
        let d = ScreenDesign { frame_kind: FrameKind::None, ..Default::default() };
        let old = serialize_draft(&d);
        assert!(!d.has_overlay());
        let patch = |fields: &str| {
            parse_draft(&old.replace("end=1\n", &format!("{fields}end=1\n"))).ok_or("missing draft")
        };
        let m = patch("clock_back=glass,46,213344\nwidgets_back=shadow,73,203040\n")?;
        assert_eq!(parse_draft(&old).ok_or("no draft")?.speed_pct, 100);
        for rate in [25, 50, 100, 200, 300] {
            let mut styled = m.clone();
            styled.speed_pct = rate;
            styled.layout.font = 8;
            assert_eq!(parse_draft(&serialize_draft(&styled)), Some(styled));
        }
        assert!(m.has_overlay());
        assert_eq!(m.layout, d.layout);
        let bytes = render_overlay_bgra(&m, None, 408, 480);
        assert!(bytes.chunks_exact(4).any(|p| p[3] > 0));
        assert!(bytes.chunks_exact(4).all(|p| p[3] < 255));
        assert!(bytes[185 * 408 * 4..285 * 408 * 4].iter().all(|&b| b == 0));
        assert_eq!(parse_draft(&serialize_draft(&m)), Some(m));
        assert!(!patch("clock_back=none,56,334455\n")?.has_overlay());
        assert_eq!(serialize_draft(&parse_draft(&old).ok_or("no draft")?), old);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn studio_fresh_screen_has_only_the_edge_scrim() {
        let d = ScreenDesign::default();
        assert_eq!(d.frame_kind, FrameKind::Scrim);
        assert_eq!(FrameKind::default(), FrameKind::Scrim);
        assert_eq!(d.bg_dim, 0);
        assert!(d.text.text.is_empty() && TextLayer::default().text.is_empty());
        let ov = render_overlay_bgra(&d, None, 408, 480);
        assert_eq!(ov.get(..4), Some(&[0, 0, 0, 185][..]));
        assert!(ov.chunks_exact(4).all(|p| p.starts_with(&[0, 0, 0])));
        assert!(ov.chunks_exact(4 * 408).skip(116).take(248).flatten().all(|&b| b == 0));
        let bare = ScreenDesign { frame_kind: FrameKind::None, ..d };
        assert!(!bare.has_overlay());
        assert!(render_overlay_bgra(&bare, None, 408, 480).iter().all(|&b| b == 0));
        assert!(render_video_overlay_png(&bare, 408, 480).is_none());
    }

    #[test]
    fn studio_draft_keeps_user_text_crop_and_explicit_frames() {
        for frame_kind in FrameKind::ALL {
            let mut d = ScreenDesign { frame_kind, mode: ScreenMode::Video, ..Default::default() };
            d.crop = CropSpec { zoom: 1.447931, pan_x: -0.123456, pan_y: 0.998765 };
            d.text.text = "Кадр | Studio = B".into();
            d.bg_path = "demo=frame.mp4".into();
            d.sticker.path = "example.png".into();
            d.sticker.x_pct = -17;
            d.layout.style = 4;
            d.layout.pos = 6;
            d.layout.font = 6;
            let raw = serialize_draft(&d);
            assert_eq!(parse_draft(&raw), Some(d));
            assert!(parse_draft(&format!("{raw}{raw}")).is_none());
            assert!(parse_draft(raw.trim_end_matches("end=1\n")).is_none());
        }
        assert!(parse_draft(&serialize_presets(&builtin_presets())).is_none());
        assert!(parse_draft("").is_none());
    }

    #[test]
    fn studio_draft_roundtrip_and_render_408x480_png() -> Result<(), String> {
        let d = ScreenDesign::default();
        let first = &parse_draft(&serialize_draft(&d)).ok_or("no draft")?;
        assert_eq!(first, &d);
        let frame = render_screen_bgra(first, None, None, 408, 480);
        assert_eq!(frame.len(), 408 * 480 * 4);
        let ov = render_overlay_bgra(first, None, 408, 480);
        let png = encode_png_bgra(408, 480, &ov);
        assert_eq!(png.get(..8), Some(&b"\x89PNG\r\n\x1A\n"[..]));
        Ok(())
    }

    #[test]
    fn studio_presets_preserve_loaded_photo_and_pulseface_strips_private_paths() -> Result<(), String> {
        let mut d = ScreenDesign::default();
        d.mode = ScreenMode::Photo;
        d.bg_kind = BgKind::Image;
        d.bg_path = r"C:\Users\Alice\Pictures\VRChat\shot.png".into();
        d.sticker.path = r"C:\Users\Alice\logo.png".into();
        d.text.text = "PULSE".into();

        StudioPreset::PhotoCard.apply(&mut d);
        assert_eq!(d.bg_kind, BgKind::Image);
        assert_eq!(d.bg_path, r"C:\Users\Alice\Pictures\VRChat\shot.png");
        assert_eq!(d.clock_back.style, BackStyle::Glass);

        let json = export_pulseface_json(&d)?;
        assert!(!json.contains("Alice"));
        assert!(!json.contains("shot.png"));
        assert!(json.contains("nyades-pulseface-v1"));

        // Importing onto an existing design with media keeps that media; onto an empty design falls back to procedural
        let kept = import_pulseface_json(&json, &d)?;
        assert_eq!(kept.bg_kind, BgKind::Image);
        assert_eq!(kept.bg_path, d.bg_path);
        assert_eq!(kept.text.text, "PULSE");
        assert_eq!(kept.clock_back, d.clock_back);

        let fresh = import_pulseface_json(&json, &ScreenDesign::default())?;
        assert_eq!(fresh.bg_kind, BgKind::RadialGlow);
        assert!(fresh.bg_path.is_empty());
        Ok(())
    }
}
