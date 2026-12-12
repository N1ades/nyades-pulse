pub const NAMES: [&str; 7] = [
    "Dark", "Light", "Violet", "Rose", "Ocean", "Forest", "Custom",
];

pub const PRESETS: [[u32; 4]; 6] = [
    [0x08_080a, 0x18_181c, 0xf6_f6f8, 0x78_b7ff], // Dark · ink, graphite, cool action blue
    [0xfa_fafd, 0xff_ffff, 0x18_1920, 0x06_63cd], // Light
    [0x14_0e21, 0x21_172f, 0xf2_eaff, 0xb8_9aff], // Violet
    [0x21_1018, 0x32_1a26, 0xff_eaf2, 0xff_9ac4], // Rose
    [0x0b_1724, 0x14_283b, 0xe6_f4ff, 0x73_caff], // Ocean
    [0x0d_1c16, 0x19_2e24, 0xe8_fff0, 0x89_dbac], // Forest
];

pub const SECONDARY: [u32; 6] = [
    0xff_9f5a, 0xd9_683f, 0xff_a873, 0x7f_d4ff, 0xff_a86b, 0xff_a86b,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub index: u8,
    pub hue_shift: i16,
    pub background_opacity: u8,
    pub background_blur: u8,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub custom: [u32; 4],
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            index: 6,
            custom: [0x00_0500, 0x2c_2c2c, 0xff_ffff, 0xff_ffff],
            hue_shift: 10,
            background_opacity: 9,
            background_blur: 69,
            reduce_motion: false,
            reduce_transparency: false,
        }
    }
}

impl Theme {
    /// Preserve the previous interpretation of incomplete appearance profiles.
    /// New profiles and the explicit reset use Default, not this migration seed.
    pub(crate) fn legacy() -> Self {
        Self {
            index: 0,
            custom: PRESETS[0],
            hue_shift: 0,
            background_opacity: 70,
            background_blur: 60,
            ..Self::default()
        }
    }

    pub fn palette(self) -> [u32; 4] {
        let [bg, panel, fg, accent] = self.original();
        let dark = is_dark(bg);
        let normalize = |c| {
            let ink = if dark { 0xffffff } else { 0 };
            let anchor = if dark { 0x0b111d } else { 0xf6f8fb };
            let mut out = c;
            if self.index == 6 {
                for step in 1..=16 {
                    if ratio(out, ink) > 8.5 {
                        break;
                    }
                    out = blend(c, anchor, step as f32 / 16.);
                }
            }
            out
        };
        let bg = normalize(bg);
        let panel = normalize(panel);
        [
            bg,
            panel,
            legible(fg, &[panel, bg]),
            hue(accent, self.hue_shift),
        ]
    }

    pub fn original(self) -> [u32; 4] {
        if self.index == 6 {
            self.custom
        } else {
            PRESETS
                .get(usize::from(self.index))
                .copied()
                .unwrap_or(PRESETS[0])
        }
    }

    pub fn secondary(self) -> u32 {
        if self.index == 6 {
            if is_dark(self.custom[1]) {
                0xff_9f5a
            } else {
                0xd9_683f
            }
        } else {
            SECONDARY
                .get(usize::from(self.index))
                .copied()
                .unwrap_or(SECONDARY[0])
        }
    }

    pub fn name(self) -> &'static str {
        NAMES
            .get(usize::from(self.index))
            .copied()
            .unwrap_or(NAMES[0])
    }
}

pub fn ratio(a: u32, b: u32) -> f32 {
    let light = |c: u32| {
        let ch = |n: u32| {
            let x = f32::from(((c >> n) & 255) as u8) / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0) + 0.05
    };
    let x = light(a);
    let y = light(b);
    x.max(y) / x.min(y)
}

pub fn ink(fill: u32) -> u32 {
    if ratio(fill, 0) > ratio(fill, 0xffffff) {
        0
    } else {
        0xffffff
    }
}

/// Select the smallest tone adjustment that is readable on every supplied layer.
/// Raw custom swatches are never overwritten.
pub fn legible(color: u32, layers: &[u32]) -> u32 {
    let Some(&first) = layers.first() else {
        return color;
    };
    let text = ink(first);
    for n in 0..=32 {
        let c = blend(color, text, n as f32 / 32.);
        if layers.iter().all(|bg| ratio(*bg, c) >= 4.6) {
            return c;
        }
    }
    text
}

pub fn hue(color: u32, degrees: i16) -> u32 {
    if degrees % 360 == 0 {
        return color;
    }
    let c = |shift: u32| f32::from(((color >> shift) & 255) as u8);
    let (r, g, b) = (c(16), c(8), c(0));
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let delta = hi - lo;
    // A neutral custom swatch still gets a useful preview.
    if delta < 1. {
        return hue(0x6ddbd9, degrees);
    }
    let h = if hi == r {
        (g - b) / delta
    } else if hi == g {
        (b - r) / delta + 2.
    } else {
        (r - g) / delta + 4.
    };
    let wheel = (h + f32::from(degrees) / 60.).rem_euclid(6.);
    let x = lo + delta * (1. - (wheel % 2. - 1.).abs());
    let (r, g, b) = match wheel as u8 {
        0 => (hi, x, lo),
        1 => (x, hi, lo),
        2 => (lo, hi, x),
        3 => (lo, x, hi),
        4 => (x, lo, hi),
        _ => (hi, lo, x),
    };
    ((r.round() as u32) << 16) | ((g.round() as u32) << 8) | b.round() as u32
}

pub fn is_dark(rgb: u32) -> bool {
    let r = f32::from(((rgb >> 16) & 0xFF) as u8);
    let g = f32::from(((rgb >> 8) & 0xFF) as u8);
    let b = f32::from((rgb & 0xFF) as u8);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) < 128.0
}

pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let av = f32::from(((a >> shift) & 0xFF) as u8);
        let bv = f32::from(((b >> shift) & 0xFF) as u8);
        (av + (bv - av) * t).round().clamp(0.0, 255.0) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
