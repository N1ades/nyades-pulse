//! Single-process Windows tray + true borderless `HiDPI` `minifb` window thread (Stillmirror standard).

use crate::canvas::Canvas;
use crate::config::{self, Settings};
use crate::runtime::Runtime;
use crate::theme;
use crate::ui::{InputState, Key, LOGICAL_H, LOGICAL_W, UiAction, UiState};
use crate::watch::WatchCmd;
use crate::win;
use minifb::{CursorStyle, InputCallback, Key as MKey, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::process::Command;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

type H = isize;
const CLASS: &str = "NyadesPulse.Tray";
const WM_TRAY: u32 = 0x8001;
const WM_REOPEN: u32 = 0x8003;
const WM_TIP: u32 = 0x8008;
const WM_QUIT_APP: u32 = 0x8009;
const WM_SHOW_TRAY_MENU: u32 = 0x800A;
const WM_TIMER: u32 = 0x0113;
const TRAY_RETRY_TIMER: usize = 1;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETFOCUS: u32 = 3;
const IDM_OPEN: u32 = 1001;
const IDM_STARTUP: u32 = 1002;
const IDM_QUIT: u32 = 1003;

const GWL_STYLE: i32 = -16;
const WS_CAPTION: i32 = 0x00C0_0000;
const WS_THICKFRAME: i32 = 0x0004_0000;
const WS_MINIMIZEBOX: i32 = 0x0002_0000;
const WS_MAXIMIZEBOX: i32 = 0x0001_0000;
const WS_SYSMENU: i32 = 0x0008_0000;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const HTCAPTION: usize = 2;

static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static WIN_OPEN: AtomicBool = AtomicBool::new(false);
static WIN_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TrayAction {
    Open,
    Menu,
    Refresh { recreate: bool },
}

type TrayHandler = dyn Fn(H, TrayAction);
thread_local! {
    static TRAY_HANDLER: RefCell<Option<Rc<TrayHandler>>> = const { RefCell::new(None) };
}

fn dispatch_tray_action(hwnd: H, action: TrayAction) {
    // Clone outside the RefCell borrow: TrackPopupMenu can run a nested message pump.
    let handler = TRAY_HANDLER.with(|slot| slot.borrow().clone());
    if let Some(handler) = handler {
        handler(hwnd, action);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

type WndProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

#[repr(C)]
struct WndClassW {
    style: u32,
    proc: WndProc,
    cls_extra: i32,
    wnd_extra: i32,
    inst: H,
    icon: H,
    cursor: H,
    bg: H,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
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

struct MutexGuard(H);
impl Drop for MutexGuard {
    fn drop(&mut self) {
        unsafe { let _ = CloseHandle(self.0); }
    }
}

#[repr(C)]
struct NotifyIconDataW {
    size: u32,
    hwnd: H,
    id: u32,
    flags: u32,
    cb: u32,
    icon: H,
    tip: [u16; 128],
    state: u32,
    mask: u32,
    info: [u16; 256],
    ver: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon: H,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
    fn CreateMutexW(attr: usize, owner: i32, name: *const u16) -> H;
    fn GetLastError() -> u32;
    fn CloseHandle(h: H) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn GetDpiForSystem() -> u32;
    fn SystemParametersInfoW(action:u32, param:u32, value:*mut WorkArea,flags:u32)->i32;
    fn RegisterClassW(c: *const WndClassW) -> u16;
    fn FindWindowW(cls: *const u16, title: *const u16) -> H;
    fn CreateWindowExW(ex: u32, cls: *const u16, title: *const u16, st: u32, x: i32, y: i32, w: i32, h: i32, par: H, menu: H, inst: H, param: usize) -> H;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn DefWindowProcW(hwnd: H, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, w: H, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostMessageW(hwnd: H, msg: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(hwnd: H, msg: u32, w: usize, l: isize) -> isize;
    fn PostQuitMessage(code: i32);
    fn SetTimer(hwnd: H, id: usize, interval: u32, callback: usize) -> usize;
    fn KillTimer(hwnd: H, id: usize) -> i32;
    fn SetForegroundWindow(hwnd: H) -> i32;
    fn ShowWindow(hwnd: H, cmd: i32) -> i32;
    fn ShowWindowAsync(hwnd: H, cmd: i32) -> i32;
    fn DestroyWindow(hwnd: H) -> i32;
    fn ReleaseCapture() -> i32;
    fn GetWindowLongW(hwnd: H, idx: i32) -> i32;
    fn SetWindowLongW(hwnd: H, idx: i32, val: i32) -> i32;
    fn SetWindowPos(hwnd: H, after: H, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn LoadImageW(inst: H, name: *const u16, ty: u32, cx: i32, cy: i32, flags: u32) -> H;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn CreatePopupMenu() -> H;
    fn AppendMenuW(menu: H, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenuEx(menu: H, flags: u32, x: i32, y: i32, hwnd: H, params: usize) -> u32;
    fn DestroyMenu(menu: H) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(action: u32, data: *const NotifyIconDataW) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: H, attr: u32, val: *const std::ffi::c_void, sz: u32) -> i32;
}

pub fn log_error(msg: &str) {
    if let Ok(dir) = config::data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("last-error.txt"), msg);
    }
}

unsafe extern "system" fn tray_proc(hwnd: H, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_TRAY => {
            // Sent shell callbacks can enter this WndProc without appearing in GetMessage.
            // Defer the UI action to the queue so a synchronous sender need not wait for a menu.
            let action = match (l & 0xFFFF) as u32 {
                0x0202 | 0x0203 | 0x0400 | 0x0401 => Some(WM_REOPEN),
                0x0205 | 0x007B => Some(WM_SHOW_TRAY_MENU),
                _ => None,
            };
            if let Some(action) = action {
                unsafe { let _ = PostMessageW(hwnd, action, 0, 0); }
            }
        }
        WM_REOPEN => dispatch_tray_action(hwnd, TrayAction::Open),
        WM_SHOW_TRAY_MENU => dispatch_tray_action(hwnd, TrayAction::Menu),
        WM_TIP => dispatch_tray_action(hwnd, TrayAction::Refresh { recreate: w == 1 }),
        WM_TIMER if w == TRAY_RETRY_TIMER => {
            dispatch_tray_action(hwnd, TrayAction::Refresh { recreate: false });
        }
        WM_QUIT_APP | 0x0010 => unsafe { PostQuitMessage(0); },
        0x0016 if w != 0 => unsafe { PostQuitMessage(0); },
        _ if msg >= 0xC000 && msg == TASKBAR_MSG.load(Ordering::Relaxed) => {
            // Explorer broadcasts this before the shell RPC has necessarily settled.
            unsafe { let _ = PostMessageW(hwnd, WM_TIP, 1, 0); }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    0
}

fn set_tray_icon(hwnd: H, icon: H, action: u32, tip: &str) -> bool {
    let mut n: NotifyIconDataW = unsafe { zeroed() };
    n.size = size_of::<NotifyIconDataW>() as u32;
    n.hwnd = hwnd;
    n.id = 1;
    n.icon = icon;
    n.cb = WM_TRAY;
    n.flags = match action { NIM_ADD => 7, NIM_MODIFY => 4, _ => 0 };
    for (dst, ch) in n.tip.iter_mut().take(127).zip(tip.encode_utf16()) {
        *dst = ch;
    }
    unsafe { Shell_NotifyIconW(action, &raw const n) != 0 }
}

fn refresh_tray_icon(hwnd: H, icon: H, recreate: bool, tip: &str) -> bool {
    // (HWND, uID) is stable: fall back to ADD for a missing icon and to MODIFY
    // when a redundant TaskbarCreated arrived after the icon had already been restored.
    let (first, second) = if recreate { (NIM_ADD, NIM_MODIFY) } else { (NIM_MODIFY, NIM_ADD) };
    let registered = set_tray_icon(hwnd, icon, first, tip) || set_tray_icon(hwnd, icon, second, tip);
    unsafe {
        if registered {
            let _ = KillTimer(hwnd, TRAY_RETRY_TIMER);
        } else {
            let _ = SetTimer(hwnd, TRAY_RETRY_TIMER, 750, 0);
        }
    }
    registered
}

fn make_true_borderless(hwnd: H) {
    unsafe {
        let st = GetWindowLongW(hwnd, GWL_STYLE);
        let stripped = st & !(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU);
        let _ = SetWindowLongW(hwnd, GWL_STYLE, stripped);
        let _ = SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x0027);
    }
}

fn style_frameless_dwm(hwnd: H, th: theme::Theme) {
    let [bg, panel, fg, _] = th.palette();
    let border_rgb = theme::blend(panel, fg, 0.18);
    let dark: u32 = u32::from(theme::is_dark(bg));
    let to_cr = |rgb: u32| -> u32 { ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF) };
    let cap_cr = to_cr(bg);
    let brd_cr = to_cr(border_rgb);
    let rounded: u32 = 2; // DWMWCP_ROUND where supported by DWM
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, 20, (&raw const dark).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, 33, (&raw const rounded).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, 34, (&raw const brd_cr).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, 35, (&raw const cap_cr).cast(), 4);
    }
}

pub fn run(background: bool) -> Result<(), String> {
    unsafe { let _ = SetProcessDpiAwarenessContext(-4); } // PerMonitorV2 BEFORE any window!

    let cls = wide(CLASS);
    let mtx = unsafe { CreateMutexW(0, 0, wide("Local\\Nyades.Pulse").as_ptr()) };
    if mtx == 0 {
        return Err("Failed to create single-instance mutex".into());
    }
    let already = unsafe { GetLastError() } == 183;
    let _guard = MutexGuard(mtx);
    if already {
        let prev = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
        if prev != 0 {
            unsafe { let _ = PostMessageW(prev, WM_REOPEN, 0, 0); }
        }
        return Ok(());
    }

    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WndClassW {
        style: 0, proc: tray_proc, cls_extra: 0, wnd_extra: 0,
        inst, icon: 0, cursor: 0, bg: 0, menu: std::ptr::null(), name: cls.as_ptr(),
    };
    unsafe { let _ = RegisterClassW(&raw const wc); }
    TASKBAR_MSG.store(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }, Ordering::Relaxed);
    let hwnd = unsafe { CreateWindowExW(0, cls.as_ptr(), wide("Nyades Pulse Tray").as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, 0) };
    if hwnd == 0 {
        return Err("Failed to create tray window".into());
    }
    TRAY_HWND.store(hwnd, Ordering::Relaxed);

    let icon = unsafe { LoadImageW(inst, std::ptr::dangling::<u16>().with_addr(1), 1, 16, 16, 0x8000) };
    let settings = Settings::load();
    let rt = Runtime::start(settings, Arc::new(move || {
        let h = TRAY_HWND.load(Ordering::Relaxed);
        if h != 0 { unsafe { let _ = PostMessageW(h, WM_TIP, 0, 0); } }
    }));
    let rt3 = rt.clone();
    let menu_open = Cell::new(false);
    TRAY_HANDLER.with(|slot| {
        slot.replace(Some(Rc::new(move |h, action| match action {
            TrayAction::Open => open_or_focus_window(&rt3),
            TrayAction::Menu => {
                if !menu_open.replace(true) {
                    show_tray_menu(h, &rt3);
                    menu_open.set(false);
                }
            }
            TrayAction::Refresh { recreate } => {
                let _ = refresh_tray_icon(h, icon, recreate, &rt3.snapshot().tray_tooltip());
            }
        })));
    });
    let _ = refresh_tray_icon(hwnd, icon, true, &rt.snapshot().tray_tooltip());

    if !background {
        open_or_focus_window(&rt);
    }

    let mut msg: Msg = unsafe { zeroed() };
    let loop_result = loop {
        let status = unsafe { GetMessageW(&raw mut msg, 0, 0, 0) };
        if status == 0 {
            break Ok(());
        }
        if status < 0 {
            break Err(format!("Tray message loop failed: {}", unsafe { GetLastError() }));
        }
        unsafe {
            let _ = TranslateMessage(&raw const msg);
            let _ = DispatchMessageW(&raw const msg);
        }
    };

    TRAY_HWND.store(0, Ordering::Relaxed);
    TRAY_HANDLER.with(|slot| { slot.replace(None); });
    unsafe { let _ = KillTimer(hwnd, TRAY_RETRY_TIMER); }
    let _ = set_tray_icon(hwnd, icon, NIM_DELETE, "");
    unsafe { let _ = DestroyWindow(hwnd); }
    rt.shutdown();
    // A tray quit may bypass the UI window. Only persist applied settings;
    // uncommitted editor drafts never reach Runtime.
    if let Err(e)=rt.settings().save() {log_error(&format!("Settings not saved on exit: {e}"));}
    loop_result
}

fn show_tray_menu(hwnd: H, rt: &Arc<Runtime>) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu == 0 { return; }
        let _ = AppendMenuW(menu, 0, IDM_OPEN as usize, wide("Open Nyades Pulse").as_ptr());
        let st_flags = if win::startup_enabled() { 0x0008 } else { 0 };
        let _ = AppendMenuW(menu, st_flags, IDM_STARTUP as usize, wide("Start with Windows").as_ptr());
        let _ = AppendMenuW(menu, 0x0800, 0, std::ptr::null());
        let _ = AppendMenuW(menu, 0, IDM_QUIT as usize, wide("Quit").as_ptr());
        let mut pt = Point::default();
        let _ = GetCursorPos(&raw mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(menu, 0x0100 | 0x0002, pt.x, pt.y, hwnd, 0);
        // The shell expects a benign posted message after a notification-icon menu.
        let _ = PostMessageW(hwnd, 0, 0, 0);
        let _ = DestroyMenu(menu);
        match cmd {
            IDM_OPEN => open_or_focus_window(rt),
            IDM_STARTUP => { let _ = win::set_startup(!win::startup_enabled()); }
            IDM_QUIT => PostQuitMessage(0),
            _ => { let _ = set_tray_icon(hwnd, 0, NIM_SETFOCUS, ""); }
        }
    }
}

fn open_or_focus_window(rt: &Arc<Runtime>) {
    if WIN_OPEN.swap(true, Ordering::SeqCst) {
        let h = WIN_HWND.load(Ordering::Relaxed);
        if h != 0 {
            unsafe {
                let _ = ShowWindowAsync(h, 9);
                let _ = SetForegroundWindow(h);
            }
        }
        return;
    }
    let rt2 = rt.clone();
    if let Err(e) = thread::Builder::new().name("ui-window".into()).spawn(move || {
        if let Err(e) = run_window(&rt2) {
            log_error(&e);
        }
        WIN_HWND.store(0, Ordering::Relaxed);
        WIN_OPEN.store(false, Ordering::SeqCst);
    }) {
        WIN_OPEN.store(false, Ordering::SeqCst);
        log_error(&format!("Create UI thread: {e}"));
    }
}

struct CharSink(Rc<RefCell<Vec<char>>>);
impl InputCallback for CharSink {
    fn add_char(&mut self, ch: u32) {
        if let Some(c) = char::from_u32(ch) {
            self.0.borrow_mut().push(c);
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct WorkArea { left:i32, top:i32, right:i32, bottom:i32 }

fn fit_scale(dpi:f32, w:i32,h:i32)->f32{
    let max_w=(w-20).max(1) as f32/LOGICAL_W;
    let max_h=(h-20).max(1) as f32/LOGICAL_H;
    (dpi/96.).clamp(1.,2.5).min(max_w).min(max_h).max(0.5)
}

#[test]
fn footer_fits_the_desktop_at_high_dpi(){
    assert_eq!(fit_scale(144.,2560,1390),1.5);
    assert_eq!(fit_scale(120.,1920,1040),1.25);
    for (w,h) in [(1920,1020),(1366,720),(1280,650),(1024,572)] {
        let s=fit_scale(144.,w,h);
        assert!(LOGICAL_H*s<=h as f32-19. && LOGICAL_W*s<=w as f32-19.);
    }
}

fn run_window(rt: &Arc<Runtime>) -> Result<(), String> {
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(rt.settings(), win::startup_enabled());

    // Size physical window cleanly by real Windows DPI (Stillmirror standard!)
    let sys_dpi = unsafe { GetDpiForSystem() }.max(96) as f32;
    let mut area=WorkArea::default();
    let init_scale=if unsafe{SystemParametersInfoW(0x0030,0,&raw mut area,0)}!=0 {
        fit_scale(sys_dpi,area.right-area.left,area.bottom-area.top)
    }else{ (sys_dpi / 96.0).clamp(1.0, 2.5) };
    let init_w = (LOGICAL_W * init_scale).round() as usize;
    let init_h = (LOGICAL_H * init_scale).round() as usize;

    let mut win = Window::new(
        "Nyades Pulse",
        init_w,
        init_h,
        WindowOptions { borderless: true, title: false, resize: false, ..WindowOptions::default() },
    )
    .map_err(|e| format!("Window create: {e}"))?;
    win.set_target_fps(60);

    let hwnd = win.get_window_handle() as H;
    WIN_HWND.store(hwnd, Ordering::Relaxed);
    make_true_borderless(hwnd);
    let mut last_theme = ui.settings.theme;
    style_frameless_dwm(hwnd, last_theme);

    // Set taskbar/Alt-Tab app icon (WM_SETICON)
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let big_ico = unsafe { LoadImageW(inst, std::ptr::dangling::<u16>().with_addr(1), 1, 32, 32, 0x8000) };
    let sm_ico = unsafe { LoadImageW(inst, std::ptr::dangling::<u16>().with_addr(1), 1, 16, 16, 0x8000) };
    unsafe {
        if big_ico != 0 { let _ = SendMessageW(hwnd, 0x0080, 1, big_ico); }
        if sm_ico != 0 { let _ = SendMessageW(hwnd, 0x0080, 0, sm_ico); }
    }

    let chars = Rc::new(RefCell::new(Vec::new()));
    win.set_input_callback(Box::new(CharSink(chars.clone())));
    let mut prev_down = false;

    while win.is_open() {
        let snap = rt.snapshot();
        ui.sync(&snap);

        let (pw, ph) = win.get_size();
        let scale = (pw as f32 / LOGICAL_W).min(ph as f32 / LOGICAL_H).max(0.5);

        let (mx, my) = win.get_mouse_pos(MouseMode::Discard).map_or((-1.0, -1.0), |(x, y)| (x / scale, y / scale));
        // Snapshot before chars and shortcuts, not after Enter: keyboard commits
        // must reach the same live settings path as pointer commits.
        let before = ui.settings.clone();
        let focused=win.is_active();
        if !focused {ui.window_blur();}
        let down = focused && win.get_mouse_down(MouseButton::Left);
        let pressed = down && !prev_down;
        let clicked = focused && !down && prev_down;
        prev_down = down;
        let wheel = win.get_scroll_wheel().map_or(0.0, |(_, wy)| wy);
        let ctrl = win.is_key_down(MKey::LeftCtrl) || win.is_key_down(MKey::RightCtrl);
        let shift = win.is_key_down(MKey::LeftShift) || win.is_key_down(MKey::RightShift);
        for ch in chars.borrow_mut().drain(..) {
            if focused && !ctrl { ui.on_char(ch); }
        }
        let mut key_act = UiAction::None;
        if focused && ctrl && win.is_key_pressed(MKey::V, KeyRepeat::No) {
            let clip = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok());
            key_act = ui.on_key(Key::Paste, clip.as_deref());
        } else if focused && ctrl && win.is_key_pressed(MKey::A,KeyRepeat::No) {
            key_act=ui.on_key(Key::SelectAll,None);
        } else if focused {
            let tab=match (ctrl,shift) {
                (true,true)=>Key::PreviousPage,(true,false)=>Key::NextPage,
                (false,true)=>Key::BackTab,(false,false)=>Key::Tab,
            };
            for (mk, k) in [(MKey::Backspace, Key::Backspace), (MKey::Enter, Key::Enter),
                (MKey::Escape, Key::Escape), (MKey::Tab,tab), (MKey::Space,Key::Space),
                (MKey::Left,Key::Left),(MKey::Right,Key::Right),
                (MKey::Key1, Key::AudioSpeaker), (MKey::Key2, Key::AudioMic), (MKey::R, Key::AudioRefresh)] {
                if win.is_key_pressed(mk, if matches!(mk,MKey::Backspace|MKey::Left|MKey::Right) { KeyRepeat::Yes } else { KeyRepeat::No }) {
                    key_act = ui.on_key(k, None);
                    break;
                }
            }
        }

        cv.begin(pw as u32, ph as u32, scale, ui.settings.theme.palette()[0]);
        let inp = InputState { mx, my, down, pressed, clicked, wheel, now: Instant::now() };
        let ui_act = ui.render_and_update(&mut cv, &snap, inp);
        let act = if matches!(ui_act, UiAction::None) { key_act } else { ui_act };

        win.set_cursor_style(if ui.hover_input { CursorStyle::Ibeam } else if ui.hover_button {CursorStyle::OpenHand} else { CursorStyle::Arrow });

        if ui.settings != before {
            rt.update_settings(ui.settings.clone());
            if ui.settings.theme != last_theme {
                last_theme = ui.settings.theme;
                style_frameless_dwm(hwnd, last_theme);
            }
        }

        if handle_ui_action(act, hwnd, &mut ui, rt) {
            return Ok(());
        }

        let (bw, bh) = cv.size();
        win.update_with_buffer(cv.pixels(), bw, bh).map_err(|e| format!("Present: {e}"))?;
        thread::sleep(Duration::from_millis(8));
    }
    if let Err(e)=ui.settings.save(){log_error(&format!("Settings not saved on close: {e}"));}
    Ok(())
}

fn handle_ui_action(act: UiAction, hwnd: H, ui: &mut UiState, rt: &Arc<Runtime>) -> bool {
    match act {
        UiAction::None => {}
        UiAction::DragWindow => unsafe {
            let _ = ReleaseCapture();
            let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
        },
        UiAction::Minimize => unsafe {
            let _ = ShowWindow(hwnd, 6);
        },
        UiAction::Hide => {
            if let Err(e)=ui.settings.save(){
                if ui.settings.rules.invalid_file {log_error(&e);}
                else {ui.set_err(format!("Save failed: {e}"));return false;}
            }
            return true;
        }
        UiAction::Quit => {
            if let Err(e)=ui.settings.save(){log_error(&format!("Settings not saved on stop: {e}"));}
            let th = TRAY_HWND.load(Ordering::Relaxed);
            if th != 0 { unsafe { let _ = PostMessageW(th, WM_QUIT_APP, 0, 0); } }
            return true;
        }
        UiAction::RepairRules=>{
            match ui.settings.repair_rules(){
                Ok(())=>{rt.update_settings(ui.settings.clone());ui.set_ok("Original backed up in the data folder. Review remaining rules. Output is off.");},
                Err(e)=>ui.set_err(format!("Backup or repair failed: {e}")),
            }
        }
        UiAction::Save => {
            match ui.settings.save() {
                Ok(()) => ui.set_ok("Settings saved."),
                Err(e) => ui.set_err(format!("Save failed: {e}")),
            }
        }
        UiAction::ToggleStartup => {
            let next = !ui.startup;
            match win::set_startup(next) {
                Ok(()) => {
                    ui.startup = next;
                    ui.set_ok(if next { "Enabled Start with Windows." } else { "Disabled Start with Windows." });
                }
                Err(e) => ui.set_err(e),
            }
        }
        UiAction::ResetStats => {
            rt.reset_stats();
            ui.set_info("Session HR stats cleared.");
        }
        UiAction::OpenFolder => {
            if let Ok(dir) = config::data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = Command::new("explorer.exe").arg(&dir).spawn();
            }
        }
        UiAction::PickStudioImage => {
            if let Some(p) = win::pick_file(hwnd, "Choose Background Image", &[("Images & GIF", "*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif"), ("All", "*.*")]) {
                ui.set_studio_image(p);
                ui.set_info("Background image loaded · drag watch preview to crop or scroll to zoom.");
            }
        }
        UiAction::PickStudioVideo => {
            if let Some(p) = win::pick_file(hwnd, "Choose Background Video / GIF", &[("Videos & GIF", "*.mp4;*.gif;*.webm;*.mov;*.mkv;*.avi"), ("All", "*.*")]) {
                ui.set_studio_video(p);
                ui.set_info("Video loaded in Screen Studio · drag preview to crop & push to Watch D3.");
            }
        }
        UiAction::PickStudioSticker => {
            if let Some(p) = win::pick_file(hwnd, "Choose PNG Sticker / Logo", &[("PNG & Images", "*.png;*.webp;*.jpg;*.bmp"), ("All", "*.*")]) {
                ui.set_studio_sticker(p);
                ui.set_info("Sticker added · drag preview in Layers tab or adjust scale/position.");
            }
        }
        UiAction::PickHwt => {
            if let Some(p) = win::pick_file(hwnd, "Choose .hwt Watch Face", &[("Watch Face", "*.hwt;*.bin"), ("All", "*.*")]) {
                ui.hwt_path = p;
                ui.set_info("Watch face selected · preview loaded.");
            }
        }
        UiAction::PickMusic => {
            if let Some(p) = win::pick_file(hwnd, "Upload Audio to Watch D3", &[("Audio", "*.mp3;*.wav;*.aac;*.m4a;*.flac;*.opus"), ("All", "*.*")]) {
                rt.watch_cmd(WatchCmd::UploadMusic(p));
            }
        }
        UiAction::PickApp => {
            if let Some(p) = win::pick_file(hwnd, "Install Watch App", &[("Watch App", "*.hap;*.bin"), ("All", "*.*")]) {
                rt.watch_cmd(WatchCmd::InstallApp(p));
            }
        }
        UiAction::TestTouch(zone) => match rt.test_touch(zone) {
            Ok(()) => ui.set_info("Test requested. Waiting for the Watch D3 reply."),
            Err(reason) => ui.set_err(reason),
        },
        UiAction::Watch(cmd) => rt.watch_cmd(cmd),
    }
    false
}

#[cfg(test)]
mod tray_regression {
    use super::*;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn PeekMessageW(msg: *mut Msg, hwnd: H, min: u32, max: u32, remove: u32) -> i32;
    }

    #[test]
    fn direct_quit_message_is_handled_by_the_tray_window() {
        let class = wide("NyadesPulse.TrayRegression.DirectQuit");
        let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
        let wc = WndClassW {
            style: 0, proc: tray_proc, cls_extra: 0, wnd_extra: 0,
            inst, icon: 0, cursor: 0, bg: 0, menu: std::ptr::null(), name: class.as_ptr(),
        };
        assert_ne!(unsafe { RegisterClassW(&raw const wc) }, 0, "register isolated class");
        let hwnd = unsafe { CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, 0) };
        assert_ne!(hwnd, 0, "create isolated test window");

        let mut msg: Msg = unsafe { zeroed() };
        let _ = unsafe { PeekMessageW(&raw mut msg, 0, 0, 0, 0) };
        let _ = unsafe { SendMessageW(hwnd, WM_QUIT_APP, 0, 0) };
        let mut delivered = false;
        for _ in 0..64 {
            let got = unsafe { PeekMessageW(&raw mut msg, 0, 0, 0, 1) };
            if got == 0 { break; }
            if msg.code == 0x0012 { delivered=true;break; }
            unsafe { let _ = DispatchMessageW(&raw const msg); }
        }
        let _ = unsafe { DestroyWindow(hwnd) };
        assert!(delivered, "a sent quit request must reach the same event handler as a posted one");
    }

    struct TestWindow(H);
    impl TestWindow {
        fn new(name: &str) -> Self {
            let name = wide(name);
            let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
            let class = WndClassW { style: 0, proc: tray_proc, cls_extra: 0, wnd_extra: 0,
                inst, icon: 0, cursor: 0, bg: 0, menu: std::ptr::null(), name: name.as_ptr() };
            assert_ne!(unsafe { RegisterClassW(&raw const class) }, 0);
            let hwnd = unsafe { CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, 0) };
            assert_ne!(hwnd, 0);
            Self(hwnd)
        }
        fn pump(&self) {
            let mut msg: Msg = unsafe { zeroed() };
            for _ in 0..64 {
                if unsafe { PeekMessageW(&raw mut msg, self.0, 0, 0, 1) } == 0 { return; }
                unsafe { let _ = DispatchMessageW(&raw const msg); }
            }
        }
    }
    impl Drop for TestWindow {
        fn drop(&mut self) {
            TRAY_HANDLER.with(|slot| { let _ = slot.replace(None); });
            let _ = set_tray_icon(self.0, 0, NIM_DELETE, "");
            unsafe {
                let _ = KillTimer(self.0, TRAY_RETRY_TIMER);
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn shell_clicks_and_reopen_share_the_native_window_dispatch() {
        let w = TestWindow::new("NyadesPulse.TrayRegression.Clicks");
        let actions = Rc::new(RefCell::new(Vec::new()));
        let received = actions.clone();
        TRAY_HANDLER.with(|slot| {
            let _ = slot.replace(Some(Rc::new(move |_, action| received.borrow_mut().push(action))));
        });
        let _ = unsafe { SendMessageW(w.0, WM_TRAY, 1, 0x0202) };
        w.pump();
        assert_eq!(*actions.borrow(), [TrayAction::Open]);
        assert_ne!(unsafe { PostMessageW(w.0, WM_TRAY, 1, 0x0205) }, 0);
        w.pump();
        assert_eq!(*actions.borrow(), [TrayAction::Open, TrayAction::Menu]);
        let _ = unsafe { SendMessageW(w.0, WM_TRAY, 1, 0x0401) };
        let _ = unsafe { SendMessageW(w.0, WM_TRAY, 1, 0x0200) };
        w.pump();
        assert_eq!(*actions.borrow(), [TrayAction::Open, TrayAction::Menu, TrayAction::Open]);
        assert_ne!(unsafe { PostMessageW(w.0, WM_REOPEN, 0, 0) }, 0);
        w.pump();
        assert_eq!(*actions.borrow(), [TrayAction::Open, TrayAction::Menu, TrayAction::Open, TrayAction::Open]);
    }

    #[repr(C)]
    struct IconIdentifier { size: u32, hwnd: H, id: u32, guid: [u8; 16] }
    #[repr(C)]
    struct IconRect { left: i32, top: i32, right: i32, bottom: i32 }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconGetRect(id: *const IconIdentifier, rect: *mut IconRect) -> i32;
    }
    fn shell_has_icon(hwnd: H) -> bool {
        let id = IconIdentifier { size: size_of::<IconIdentifier>() as u32, hwnd, id: 1, guid: [0; 16] };
        let mut r: IconRect = unsafe { zeroed() };
        (unsafe { Shell_NotifyIconGetRect(&raw const id, &raw mut r) }) == 0
    }

    #[test]
    #[ignore = "requires an interactive Windows Explorer notification area"]
    fn taskbar_created_restores_only_the_isolated_icon() {
        let w = TestWindow::new("NyadesPulse.TrayRegression.Shell");
        let icon = unsafe { LoadImageW(0, std::ptr::dangling::<u16>().with_addr(32512), 1, 16, 16, 0x8000) };
        assert_ne!(icon, 0, "stock test icon");
        let taskbar = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        assert_ne!(taskbar, 0);
        TASKBAR_MSG.store(taskbar, Ordering::Relaxed);
        let restored = Rc::new(Cell::new(0_u32));
        let count = restored.clone();
        TRAY_HANDLER.with(|slot| {
            let _ = slot.replace(Some(Rc::new(move |h, action| {
                if let TrayAction::Refresh { recreate } = action {
                    if refresh_tray_icon(h, icon, recreate, "Nyades Pulse tray QA (isolated)") {
                        count.set(count.get() + 1);
                    }
                }
            })));
        });
        assert!(refresh_tray_icon(w.0, icon, true, "Nyades Pulse tray QA (isolated)"));
        assert!(shell_has_icon(w.0), "real Shell owns the test HWND/id icon");
        assert!(set_tray_icon(w.0, icon, NIM_DELETE, ""), "only delete own QA icon");
        assert!(!shell_has_icon(w.0), "test icon initially absent after own delete");
        for expected in [1, 2] {
            let _ = unsafe { SendMessageW(w.0, taskbar, 0, 0) };
            w.pump();
            assert_eq!(restored.get(), expected, "one re-registration/update for own shell notification");
            assert!(shell_has_icon(w.0), "recovered same HWND/id without restarting Explorer");
        }
        assert!(set_tray_icon(w.0, icon, NIM_DELETE, ""));
        assert!(!shell_has_icon(w.0), "isolated icon is removed after exit");
    }
}
