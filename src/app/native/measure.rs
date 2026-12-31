//! Native compositor verification tests (hidden non-activating GPU surface).
//! No runtime, watch I/O, desktop readback, or OS input injection.

use super::*;
use crate::{config, runtime::AppSnapshot, ui::Page};
use std::sync::atomic::Ordering;

#[cfg(not(feature = "study"))]
mod history_fixture;
#[cfg(not(feature = "study"))]
mod studio_fixture;
#[cfg(not(feature = "study"))]
mod touch_fixture;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
}

const NO_REDIRECTION: u32 = 0x0020_0000;

#[test]
fn desktop_material_accepts_the_native_contract_or_is_fully_opaque() -> Result<(), String> {
    let s = Surface::new(true)?;
    assert_eq!(unsafe { GetWindowLongW(s.hwnd, -20) } & 0x80000, 0);
    assert_eq!(unsafe { IsWindowVisible(s.hwnd) }, 0);
    assert_eq!(
        (unsafe { GetWindowLongW(s.hwnd, -20) } as u32 & NO_REDIRECTION) != 0,
        s.material_ready()
    );
    Ok(())
}

#[test]
#[ignore = "Requires D3D11. Hidden GPU surface benchmark only."]
fn hidden_gpu_frame_smoke() -> Result<(), String> {
    config::AUDIT.store(true, Ordering::Relaxed);
    let mut s = Surface::new(true)?;
    let (w, h) = s.size();
    let scale = s.scale();
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(crate::config::Settings::default(), false);
    let snap = AppSnapshot::default();
    let inp = InputState {
        mx: -312.0,
        my: -22.0,
        down: false,
        pressed: false,
        clicked: false,
        wheel: 0.0,
        now: std::time::Instant::now(),
    };
    for page in [Page::Pulse, Page::Contacts, Page::Output, Page::Studio] {
        ui.page = page;
        cv.begin(w as u32, h as u32, scale, ui.settings.theme.palette()[0]);
        cv.start_workspace(true);
        let _ = ui.render_and_update(&mut cv, &snap, inp);
        let px = s.probe(&cv, true)?;
        assert_eq!(px.len(), w * h);
    }
    assert_eq!(unsafe { IsWindowVisible(s.hwnd) }, 0);
    Ok(())
}
