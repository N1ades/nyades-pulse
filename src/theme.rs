//! Theme system backed directly by `liquid-glass-win`, preserving Nyades Pulse's
//! signature default dark-emerald glass palette and legacy INI migration seed.

pub use liquid_glass_win::theme::{
    IniKeyStyle, NAMES, PRESETS, Paint as LgPaint, Theme, blend, ink, is_dark, legible, ratio,
};

/// Default Nyades Pulse Liquid Glass theme (fresh installs and Reset Appearance).
#[must_use]
pub fn pulse_default() -> Theme {
    Theme {
        index: 6,
        custom: [0x00_0500, 0x2c_2c2c, 0xff_ffff, 0xff_ffff],
        hue_shift: 10,
        background_opacity: 9,
        background_blur: 69,
        ..Theme::default()
    }
}

/// Legacy migration seed used only when parsing incomplete older `settings.ini` files
/// that predate `background_blur` and extended Liquid Glass optical fields.
#[must_use]
pub(crate) fn pulse_legacy() -> Theme {
    Theme {
        index: 0,
        custom: PRESETS[0],
        hue_shift: 0,
        background_opacity: 70,
        background_blur: 60,
        ..Theme::default()
    }
}
