//! Frameless Windows 11 Liquid Glass host for Nyades Pulse, backed directly by
//! `liquid_glass_win::WindowSurface` (DirectComposition + D3D11 + capture-safe WGC live
//! desktop refraction + `DwmFlush` VBlank zero-lag drag + Per-Monitor V2 DPI + Explorer drop).

use crate::canvas::Canvas;
use crate::theme::Theme;
use crate::ui::{InputState, Key, LOGICAL_H, OUTER_W, Overlay, UiAction, UiState};
use liquid_glass_win::theme::Accessibility;
use liquid_glass_win::window::{Key as LgKey, WindowConfig, WindowSurface};
use std::time::Duration;

#[cfg(test)]
mod measure;

pub(super) struct Surface {
    inner: WindowSurface,
    pub(super) hwnd: isize,
    pub(super) dirty: bool,
    pub(super) constraints: Accessibility,
    pub(super) last_hover_sig: u64,
    pub(super) last_ptr: (f32, f32),
}

impl Surface {
    pub(super) fn new(hidden: bool) -> Result<Self, String> {
        let title = if cfg!(feature = "study") {
            "Nyades Pulse · Simulation"
        } else {
            "Nyades Pulse"
        };
        let class = if hidden {
            "NyadesPulse.AuditWindow"
        } else if cfg!(feature = "study") {
            "NyadesPulse.StudyWindow"
        } else {
            "NyadesPulse.Window"
        };
        let mut cfg = WindowConfig::fixed(title, class, OUTER_W, LOGICAL_H);
        cfg.header_h = 65.0;
        cfg.allow_file_drop = !hidden;
        cfg.enable_power_events = !hidden;
        cfg.icon_resource_id = if hidden { None } else { Some(1) };
        cfg.hidden_audit = hidden;
        #[cfg(not(feature = "study"))]
        {
            cfg.shader_cache_dir = crate::config::data_dir().ok().map(|d| d.join("shader-cache"));
        }
        let inner = WindowSurface::new(cfg).map_err(|e| e.to_string())?;
        let hwnd = inner.hwnd;
        let constraints = inner.accessibility();
        Ok(Self {
            inner,
            hwnd,
            dirty: true,
            constraints,
            last_hover_sig: 0,
            last_ptr: (-999.0, -999.0),
        })
    }

    pub(super) fn size(&self) -> (usize, usize) {
        self.inner.size()
    }

    pub(super) fn scale(&self) -> f32 {
        self.inner.scale()
    }

    pub(super) fn focused(&self) -> bool {
        self.inner.focused()
    }

    pub(super) fn minimized(&self) -> bool {
        self.inner.minimized()
    }

    pub(super) fn material_ready(&self) -> bool {
        self.inner.layered
    }

    pub(super) fn apply_chrome(&mut self, theme: &Theme) {
        self.inner.apply_frame_chrome(theme);
    }

    pub(super) fn begin_drag(&mut self) {
        self.inner.begin_drag();
        self.dirty = true;
    }

    pub(super) fn minimize(&mut self) {
        self.inner.minimize();
        self.dirty = true;
    }

    pub(super) fn cursor(&self, ibeam: bool, hand: bool) {
        self.inner.set_cursor(ibeam, hand);
    }

    pub(super) fn wait(&self, timeout: Duration) {
        self.inner.wait(timeout);
    }

    pub(super) fn poll_desktop_dirty(&mut self, want_live: bool) -> bool {
        self.inner.poll_desktop_dirty(want_live)
    }

    pub(super) fn present_backdrop_only(&mut self) -> bool {
        self.inner.present_backdrop_only()
    }

    pub(super) fn present_pointer_only(&mut self, mx: f32, my: f32) -> bool {
        self.inner.present_pointer_only(mx, my)
    }

    pub(super) fn present(
        &mut self,
        cv: &Canvas,
        fallback_bg: u32,
        live_desktop_refraction: bool,
    ) -> Result<(), String> {
        self.inner
            .present(&cv.inner, fallback_bg, live_desktop_refraction)
            .map_err(|e| e.to_string())
    }

    /// Presents `cv` into the hidden GPU audit surface and optionally reads back premultiplied ARGB pixels.
    pub(super) fn probe(&mut self, cv: &Canvas, readback: bool) -> Result<Vec<u32>, String> {
        let fallback_bg = cv.inner.content.first().copied().unwrap_or(0xFF08_080a) & 0x00FF_FFFF;
        self.inner
            .present(&cv.inner, fallback_bg, false)
            .map_err(|e| e.to_string())?;
        if !readback {
            return Ok(Vec::new());
        }
        let (_, _, bgra) = self
            .inner
            .readback_last_frame()
            .map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(bgra.len() / 4);
        for px in bgra.chunks_exact(4) {
            out.push(u32::from_le_bytes([px[0], px[1], px[2], px[3]]));
        }
        Ok(out)
    }

    pub(super) fn poll(&mut self, ui: &mut UiState) -> Option<(InputState, UiAction)> {
        let editing = ui.active_edit.is_some() || ui.appearance.hex_edit.is_some();
        let frame = self.inner.poll(editing)?;
        if self.inner.dirty {
            self.dirty = true;
            self.inner.dirty = false;
        }
        self.constraints = self.inner.accessibility();
        ui.ime_preedit = frame.ime_preedit.unwrap_or_default();

        if frame.blurred {
            ui.window_blur();
            self.dirty = true;
        }
        if frame.dpi_changed || frame.accessibility_changed {
            self.dirty = true;
        }

        let mut act = UiAction::None;
        if let Some(path) = frame.dropped_files.into_iter().next() {
            act = UiAction::DropFile(path);
            self.dirty = true;
        }

        for ch in frame.chars {
            if ui.overlay == Overlay::ThemeMenu && ui.appearance.hex_edit.is_some() {
                ui.on_appearance_char(ch, frame.input.now);
            } else {
                ui.on_char(ch);
            }
            self.dirty = true;
        }

        for lg_key in frame.keys {
            self.dirty = true;
            if lg_key == LgKey::Screenshot {
                let _ = self.inner.copy_screenshot_to_clipboard();
                ui.set_ok("Copied screenshot to clipboard.");
                continue;
            }
            if ui.overlay == Overlay::ThemeMenu {
                ui.on_appearance_key(lg_key, frame.input.now);
                continue;
            }
            if let Some(k) = map_key(lg_key) {
                let clip = (k == Key::Paste).then(read_clipboard_text).flatten();
                let next = ui.on_key(k, clip.as_deref());
                if matches!(act, UiAction::None) {
                    act = next;
                }
            }
        }

        for (vk, ctrl, shift) in frame.raw_keys {
            if ctrl && shift {
                let k = match vk {
                    0x53 => Some(Key::AudioSpeaker), // Ctrl+Shift+S
                    0x4D => Some(Key::AudioMic),     // Ctrl+Shift+M
                    0x52 => Some(Key::AudioRefresh), // Ctrl+Shift+R
                    _ => None,
                };
                if let Some(k) = k {
                    let next = ui.on_key(k, None);
                    if matches!(act, UiAction::None) {
                        act = next;
                    }
                    self.dirty = true;
                }
            }
        }

        if frame.input.pressed {
            ui.raw_press = (frame.input.mx, frame.input.my);
        }
        let inp = InputState {
            mx: frame.input.mx,
            my: frame.input.my,
            down: frame.input.down,
            pressed: frame.input.pressed,
            clicked: frame.input.clicked,
            wheel: frame.input.wheel,
            now: frame.input.now,
        };
        Some((inp, act))
    }
}

fn read_clipboard_text() -> Option<String> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> isize;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(mem: isize) -> *const u16;
        fn GlobalUnlock(mem: isize) -> i32;
    }
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: Standard Win32 CF_UNICODETEXT read guarded by OpenClipboard / CloseClipboard.
    unsafe {
        if OpenClipboard(0) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let text = if h != 0 {
            let ptr = GlobalLock(h);
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 65_536 {
                    len += 1;
                }
                let out = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                let _ = GlobalUnlock(h);
                Some(out)
            } else {
                None
            }
        } else {
            None
        };
        let _ = CloseClipboard();
        text
    }
}

fn map_key(k: LgKey) -> Option<Key> {
    match k {
        LgKey::Backspace | LgKey::BackspaceWord => Some(Key::Backspace),
        LgKey::Enter => Some(Key::Enter),
        LgKey::Escape => Some(Key::Escape),
        LgKey::Tab => Some(Key::Tab),
        LgKey::BackTab => Some(Key::BackTab),
        LgKey::Paste => Some(Key::Paste),
        LgKey::SelectAll => Some(Key::SelectAll),
        LgKey::Space => Some(Key::Space),
        LgKey::NextPage => Some(Key::NextPage),
        LgKey::PreviousPage => Some(Key::PreviousPage),
        LgKey::Left | LgKey::WordLeft => Some(Key::Left),
        LgKey::Right | LgKey::WordRight => Some(Key::Right),
        LgKey::Home => Some(Key::Home),
        LgKey::End => Some(Key::End),
        _ => None,
    }
}

#[test]
fn negative_monitor_coordinates_keep_all_controls_visible() {
    use liquid_glass_win::window::{WindowSizeMode, WorkArea, fitted_dpi_rect};
    let w = WorkArea {
        left: -1600,
        right: 0,
        top: 65,
        bottom: 925,
    };
    let r = WorkArea {
        left: -1200,
        right: 100,
        top: 80,
        bottom: 1020,
    };
    let (x, y, ww, hh, _) = fitted_dpi_rect(
        &r,
        &w,
        192,
        100,
        WindowSizeMode::FixedAspect {
            width: OUTER_W,
            height: LOGICAL_H,
        },
    );
    assert!(x >= w.left && y >= w.top && x + ww <= w.right && y + hh <= w.bottom);
}
