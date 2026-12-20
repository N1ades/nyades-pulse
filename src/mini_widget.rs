//! Compact always-on-top Liquid Glass Mini-Widget (`228 × 56` DIP floating capsule).
//!
//! Renders with Nyades Pulse's own `Canvas` (same theme, hue shift, opacity, and fonts)
//! onto a per-pixel-alpha `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW` surface via
//! `UpdateLayeredWindow`. Left-drag moves anywhere on screen, double-click opens the main
//! window, and right-click closes the Mini-Widget.

use crate::canvas::{Canvas, Font, Rect};
use crate::runtime::Runtime;
use crate::theme;
use std::mem::zeroed;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicIsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

type H = isize;
const W_DIP: f32 = 228.0;
const H_DIP: f32 = 56.0;
const WM_CLOSE_MINI: u32 = 0x8021;

static MINI_OPEN: AtomicBool = AtomicBool::new(false);
static MINI_HWND: AtomicIsize = AtomicIsize::new(0);
static MINI_REOPEN_FLAG: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_open() -> bool {
    MINI_OPEN.load(Ordering::Acquire)
}

pub(crate) fn close() {
    let h = MINI_HWND.load(Ordering::Acquire);
    if h != 0 {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostMessageW(hwnd: H, msg: u32, w: usize, l: isize) -> i32;
        }
        unsafe {
            let _ = PostMessageW(h, WM_CLOSE_MINI, 0, 0);
        }
    }
}

pub(crate) fn toggle(rt: &Arc<Runtime>, on_open_main: Arc<dyn Fn() + Send + Sync>) {
    if is_open() {
        close();
        return;
    }
    if MINI_OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let rt2 = Arc::clone(rt);
    if thread::Builder::new()
        .name("pulse-mini-widget".into())
        .spawn(move || {
            let _ = run_mini_loop(&rt2, &on_open_main);
            MINI_HWND.store(0, Ordering::Release);
            MINI_OPEN.store(false, Ordering::Release);
        })
        .is_err()
    {
        MINI_OPEN.store(false, Ordering::Release);
    }
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}
#[repr(C)]
struct BlendFunction {
    op: u8,
    flags: u8,
    alpha: u8,
    format: u8,
}
#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    image_size: u32,
    xpels: i32,
    ypels: i32,
    clr_used: u32,
    clr_important: u32,
}
#[repr(C)]
struct Msg {
    hwnd: H,
    code: u32,
    w: usize,
    l: isize,
    time: u32,
    pt: Point,
    priv_: u32,
}
#[repr(C)]
struct WndClassW {
    style: u32,
    proc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    inst: H,
    icon: H,
    cursor: H,
    bg: H,
    menu: *const u16,
    name: *const u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetDpiForSystem() -> u32;
    fn RegisterClassW(c: *const WndClassW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        cls: *const u16,
        title: *const u16,
        st: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        par: H,
        menu: H,
        inst: H,
        param: usize,
    ) -> H;
    fn DefWindowProcW(hwnd: H, msg: u32, w: usize, l: isize) -> isize;
    fn PeekMessageW(m: *mut Msg, w: H, min: u32, max: u32, rem: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn DestroyWindow(hwnd: H) -> i32;
    fn ShowWindow(hwnd: H, cmd: i32) -> i32;
    fn ReleaseCapture() -> i32;
    fn SendMessageW(hwnd: H, msg: u32, w: usize, l: isize) -> isize;
    fn PostQuitMessage(code: i32);
    fn GetSystemMetrics(index: i32) -> i32;
    fn UpdateLayeredWindow(
        hwnd: H,
        hdc_dst: H,
        ppt_dst: *const Point,
        psize: *const Size,
        hdc_src: H,
        ppt_src: *const Point,
        cr_key: u32,
        pblend: *const BlendFunction,
        flags: u32,
    ) -> i32;
    fn GetDC(hwnd: H) -> H;
    fn ReleaseDC(hwnd: H, hdc: H) -> i32;
}
#[link(name = "gdi32")]
#[allow(clashing_extern_declarations)]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: H) -> H;
    fn DeleteDC(hdc: H) -> i32;
    fn CreateDIBSection(
        hdc: H,
        bmi: *const BitmapInfoHeader,
        usage: u32,
        bits: *mut *mut u32,
        sec: H,
        off: u32,
    ) -> H;
    fn SelectObject(hdc: H, obj: H) -> H;
    fn DeleteObject(obj: H) -> i32;
}

unsafe extern "system" fn mini_proc(hwnd: H, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        0x0201 => {
            // WM_LBUTTONDOWN -> smooth window drag anywhere on the capsule
            unsafe {
                let _ = ReleaseCapture();
                let _ = SendMessageW(hwnd, 0x00A1, 2, 0);
            }
            0
        }
        0x0203 => {
            // WM_LBUTTONDBLCLK -> open/focus main Nyades Pulse window
            MINI_REOPEN_FLAG.store(true, Ordering::Release);
            0
        }
        0x0204 | 0x0205 | WM_CLOSE_MINI | 0x0010 => {
            // Right-click or close -> hide Mini-Widget cleanly
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn run_mini_loop(rt: &Arc<Runtime>, on_open_main: &Arc<dyn Fn() + Send + Sync>) -> Result<(), String> {
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let cls = wide("NyadesPulse.MiniWidget.01");
    let wc = WndClassW {
        style: 0x0008, // CS_DBLCLKS
        proc: mini_proc,
        cls_extra: 0,
        wnd_extra: 0,
        inst,
        icon: 0,
        cursor: 0,
        bg: 0,
        menu: std::ptr::null(),
        name: cls.as_ptr(),
    };
    unsafe {
        let _ = RegisterClassW(&raw const wc);
    }

    let dpi = unsafe { GetDpiForSystem() }.max(96) as f32;
    let scale = (dpi / 96.0).clamp(1.0, 2.5);
    let pw = (W_DIP * scale).round() as i32;
    let ph = (H_DIP * scale).round() as i32;
    let scr_w = unsafe { GetSystemMetrics(0) }.max(640);
    let init_x = (scr_w - pw - 28).max(20);
    let init_y = 28;

    let ex_style = 0x0008_0000 | 0x0000_0008 | 0x0000_0080; // WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW
    let style = 0x8000_0000u32; // WS_POPUP
    let title = wide("Nyades Pulse Mini");
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            title.as_ptr(),
            style,
            init_x,
            init_y,
            pw,
            ph,
            0,
            0,
            inst,
            0,
        )
    };
    if hwnd == 0 {
        return Err("Could not create Mini-Widget window.".into());
    }
    MINI_HWND.store(hwnd, Ordering::Release);
    unsafe {
        let _ = ShowWindow(hwnd, 4); // SW_SHOWNOACTIVATE
    }

    let screen_dc = unsafe { GetDC(0) };
    let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
    let bmi = BitmapInfoHeader {
        size: size_of::<BitmapInfoHeader>() as u32,
        width: pw,
        height: -ph,
        planes: 1,
        bits: 32,
        compression: 0,
        image_size: 0,
        xpels: 0,
        ypels: 0,
        clr_used: 0,
        clr_important: 0,
    };
    let mut bits: *mut u32 = std::ptr::null_mut();
    let dib = unsafe { CreateDIBSection(mem_dc, &raw const bmi, 0, &raw mut bits, 0, 0) };
    let old_obj = if dib != 0 {
        unsafe { SelectObject(mem_dc, dib) }
    } else {
        0
    };

    let mut cv = Canvas::new()?;
    let mut msg: Msg = unsafe { zeroed() };
    let mut last_draw = Instant::now() - Duration::from_secs(1);

    'outer: loop {
        while unsafe { PeekMessageW(&raw mut msg, 0, 0, 0, 1) } != 0 {
            if msg.code == 0x0012 {
                break 'outer;
            }
            unsafe {
                let _ = TranslateMessage(&raw const msg);
                let _ = DispatchMessageW(&raw const msg);
            }
        }
        if MINI_REOPEN_FLAG.swap(false, Ordering::AcqRel) {
            on_open_main();
        }
        if last_draw.elapsed() >= Duration::from_millis(120) && !bits.is_null() {
            last_draw = Instant::now();
            let cfg = rt.settings();
            let snap = rt.snapshot();
            render_mini_capsule(&mut cv, pw as u32, ph as u32, scale, &cfg.theme, &snap);
            let px = cv.pixels();
            let count = (pw as usize).saturating_mul(ph as usize).min(px.len());
            unsafe {
                let dst = std::slice::from_raw_parts_mut(bits, count);
                for (d, &s) in dst.iter_mut().zip(px.iter().take(count)) {
                    let a = (s >> 24) & 0xFF;
                    if a == 255 || a == 0 {
                        *d = if a == 0 { 0 } else { s };
                    } else {
                        let r = (((s >> 16) & 0xFF) * a + 127) / 255;
                        let g = (((s >> 8) & 0xFF) * a + 127) / 255;
                        let b = ((s & 0xFF) * a + 127) / 255;
                        *d = (a << 24) | (r << 16) | (g << 8) | b;
                    }
                }
            }
            let src_pt = Point { x: 0, y: 0 };
            let sz = Size { cx: pw, cy: ph };
            let blend = BlendFunction {
                op: 0,
                flags: 0,
                alpha: 255,
                format: 1, // AC_SRC_ALPHA
            };
            unsafe {
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    std::ptr::null(),
                    &raw const sz,
                    mem_dc,
                    &raw const src_pt,
                    0,
                    &raw const blend,
                    2, // ULW_ALPHA
                );
            }
        }
        thread::sleep(Duration::from_millis(20));
    }

    unsafe {
        if old_obj != 0 {
            let _ = SelectObject(mem_dc, old_obj);
        }
        if dib != 0 {
            let _ = DeleteObject(dib);
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(0, screen_dc);
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}

fn render_mini_capsule(
    cv: &mut Canvas,
    pw: u32,
    ph: u32,
    scale: f32,
    th: &theme::Theme,
    snap: &crate::runtime::AppSnapshot,
) {
    let [bg, panel, fg, accent] = th.palette();
    let dark = theme::is_dark(panel);
    let fg = theme::legible(fg, &[panel, bg]);
    let accent = theme::legible(accent, &[panel, bg]);
    let ok = theme::legible(if dark { 0x69e1_ac } else { 0x0867_42 }, &[panel, bg]);
    let signal = theme::legible(if dark { 0xff6b_82 } else { 0xc925_42 }, &[panel, bg]);
    let muted = theme::legible(theme::blend(panel, fg, 0.76), &[panel, bg]);
    let alpha: u8 = if th.reduce_transparency {
        255
    } else {
        (175.0 + f32::from(th.background_opacity) * 0.72).clamp(175.0, 248.0) as u8
    };

    cv.begin(pw, ph, scale, bg);
    cv.clear_transparent();

    let shell = Rect::new(1.5, 1.5, W_DIP - 3.0, H_DIP - 3.0);
    cv.rounded(shell, 26.5, panel, alpha);
    cv.ring(shell, 26.5, 1.2, theme::blend(panel, fg, 0.28));

    let cw = snap.watch.link.connected();
    let live = snap.hr.live && snap.hr.bpm > 0 && cw.is_some();

    // Pulsing heart / status dot
    let dot_r = if live && snap.hr.beat_pulse && !th.reduce_motion {
        6.0
    } else {
        4.6
    };
    let dot_col = if live {
        signal
    } else if cw.is_some() {
        ok
    } else {
        muted
    };
    cv.dot(22.0, H_DIP * 0.5, dot_r, dot_col);

    // BPM / status readout
    if live {
        let bpm_s = snap.hr.bpm.to_string();
        cv.text(Font::Semibold, 24.0, 35.0, 14.0, fg, &bpm_s);
        let bw = cv.measure(Font::Semibold, 24.0, &bpm_s);
        cv.text(Font::Semibold, 11.0, 38.0 + bw, 24.5, muted, "BPM");
    } else if cw.is_some() {
        cv.text(Font::Semibold, 14.5, 35.0, 19.0, fg, "Watch D3");
    } else {
        cv.text(Font::Semibold, 14.5, 35.0, 19.0, muted, "Offline");
    }

    // Mini sparkline (last 20 samples)
    let hist = &snap.hr.history;
    if hist.len() >= 2 && live {
        let start = hist.len().saturating_sub(20);
        let slice = &hist[start..];
        let min_b = slice.iter().map(|p| p.0).min().unwrap_or(60);
        let max_b = slice.iter().map(|p| p.0).max().unwrap_or(100).max(min_b + 8);
        let span = f32::from(max_b - min_b);
        let mut pts = Vec::with_capacity(slice.len());
        let gx = 114.0f32;
        let gw = 58.0f32;
        let gy = 14.0f32;
        let gh = 28.0f32;
        for (i, &(b, _)) in slice.iter().enumerate() {
            let x = gx + gw * (i as f32 / (slice.len() - 1) as f32);
            let frac = (f32::from(b.saturating_sub(min_b)) / span).clamp(0.0, 1.0);
            let y = gy + gh * (1.0 - frac);
            pts.push((x, y));
        }
        cv.polyline(&pts, 2.0, accent, false);
    }

    // Battery pill right
    if let Some(bat) = cw.and_then(|w| w.battery) {
        let bs = format!("{bat}%");
        let w_txt = cv.measure(Font::Semibold, 12.0, &bs);
        cv.text(Font::Semibold, 12.0, W_DIP - 16.0 - w_txt, 21.0, ok, &bs);
    }
}
