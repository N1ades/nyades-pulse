pub const NAMES: [&str; 7] = [
    "Dark", "Light", "Violet", "Rose", "Ocean", "Forest", "Custom",
];

pub const PRESETS: [[u32; 4]; 6] = [
    [0x00_0000, 0x0c_0c0c, 0xff_ffff, 0xff_ffff], // Dark
    [0xf2_f3f5, 0xff_ffff, 0x20_232b, 0x49_59aa], // Light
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
    pub custom: [u32; 4],
}

impl Default for Theme {
    fn default() -> Self {
        Self { index: 0, custom: PRESETS[0] }
    }
}

impl Theme {
    pub fn palette(self) -> [u32; 4] {
        if self.index == 6 {
            self.custom
        } else {
            PRESETS.get(usize::from(self.index)).copied().unwrap_or(PRESETS[0])
        }
    }

    pub fn secondary(self) -> u32 {
        if self.index == 6 {
            if is_dark(self.custom[1]) { 0xff_9f5a } else { 0xd9_683f }
        } else {
            SECONDARY.get(usize::from(self.index)).copied().unwrap_or(SECONDARY[0])
        }
    }

    pub fn name(self) -> &'static str {
        NAMES.get(usize::from(self.index)).copied().unwrap_or(NAMES[0])
    }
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
