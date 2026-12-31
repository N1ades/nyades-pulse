//! Native Windows tray + HiDPI per-pixel-alpha surface.

mod native;
mod draft;
mod frame;
use crate::canvas::Canvas;
use crate::config::{self, Settings};
use crate::runtime::{AppSnapshot, Runtime};
use crate::ui::{InputState, LOGICAL_H, OUTER_W as LOGICAL_W, UiAction, UiState};
use crate::watch::WatchCmd;
use crate::win;
use liquid_glass_win::popup::{PopupIcon, PopupItem, PopupSpec, RowTone, run_popup};
use liquid_glass_win::tray::resolve_tray_popup_placement;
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
#[cfg(not(feature="study"))]
const CLASS:&str="NyadesPulse.Tray";
#[cfg(feature="study")]
const CLASS:&str="NyadesPulse.StudyTray.04";

/// Isolated sample settings. Production still uses Settings::load(), unmodified.
#[cfg(feature="study")]
fn study_settings()->Settings {
    let mut s=Settings::default();
    s.theme.index=1;
    s
}
#[cfg(feature="study")]mod audit;
#[cfg(feature="study")]pub fn audit_study()->Result<(),String>{audit::run()}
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
const IDM_GITHUB: u32 = 1004;
const IDM_MINI: u32 = 1005;
const IDM_LIVE_HR: u32 = 1006;
const IDM_SPEAKER: u32 = 1007;
const IDM_MIC: u32 = 1008;
const IDM_FIND: u32 = 1009;
const IDM_RECONNECT: u32 = 1010;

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
    fn ShowWindowAsync(hwnd: H, cmd: i32) -> i32;
    fn DestroyWindow(hwnd: H) -> i32;
    fn LoadImageW(inst: H, name: *const u16, ty: u32, cx: i32, cy: i32, flags: u32) -> H;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(action: u32, data: *const NotifyIconDataW) -> i32;
    fn ShellExecuteW(parent:H,verb:*const u16,file:*const u16,args:*const u16,dir:*const u16,show:i32)->H;
}

#[cfg(not(feature="study"))]
mod failure;
pub fn log_error(_msg: &str) {
    #[cfg(not(feature="study"))]
    if let Ok(dir) = config::data_dir() { let _=failure::write_to(&dir,_msg); }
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

use crate::diagnostics::{Operation as DiagOp, Outcome as DiagResult, Subsystem as DiagSub, record as diag};
pub fn run(background: bool, health_stage: Option<std::path::PathBuf>) -> Result<(), String> {
    unsafe { let _ = SetProcessDpiAwarenessContext(-4); } // PerMonitorV2 BEFORE any window!

    let cls = wide(CLASS);
    let mtx = unsafe { CreateMutexW(0, 0, wide(if cfg!(feature="study"){"Local\\Nyades.Pulse.FullStudy04"}else{"Local\\Nyades.Pulse"}).as_ptr()) };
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

    diag(DiagSub::App, DiagOp::Startup, DiagResult::Started);
    #[cfg(not(any(test, feature="study")))]
    {
        let original = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            record_panic_location(info);
            diag(DiagSub::App, DiagOp::Panic, DiagResult::Failed);
            let _ = crate::diagnostics::flush(std::time::Duration::from_millis(150));
            original(info);
        }));
    }
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WndClassW {
        style: 0, proc: tray_proc, cls_extra: 0, wnd_extra: 0,
        inst, icon: 0, cursor: 0, bg: 0, menu: std::ptr::null(), name: cls.as_ptr(),
    };
    unsafe { let _ = RegisterClassW(&raw const wc); }
    TASKBAR_MSG.store(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }, Ordering::Relaxed);
    let hwnd = unsafe { CreateWindowExW(0, cls.as_ptr(), wide(if cfg!(feature="study"){"Nyades Pulse · Simulation tray"}else{"Nyades Pulse Tray"}).as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, 0) };
    if hwnd == 0 {
        return Err("Failed to create tray window".into());
    }
    TRAY_HWND.store(hwnd, Ordering::Relaxed);

    let icon = unsafe { LoadImageW(inst, std::ptr::dangling::<u16>().with_addr(1), 1, 16, 16, 0x8000) };
    #[cfg(not(feature="study"))]let settings=Settings::load();
    #[cfg(feature="study")]let settings=study_settings();
    let rt = Runtime::start(settings, Arc::new(move || {
        let h = TRAY_HWND.load(Ordering::Relaxed);
        if h != 0 { unsafe { let _ = PostMessageW(h, WM_TIP, 0, 0); } }
    }));
    let updater = crate::updater::Service::start(Arc::new(move || {
        let h = TRAY_HWND.load(Ordering::Relaxed);
        if h != 0 { unsafe { let _ = PostMessageW(h, WM_TIP, 0, 0); } }
    }));
    let rt3 = rt.clone();
    let upd3 = updater.clone();
    let menu_open = Cell::new(false);
    TRAY_HANDLER.with(|slot| {
        slot.replace(Some(Rc::new(move |h, action| match action {
            TrayAction::Open => open_or_focus_window(&rt3, &upd3),
            TrayAction::Menu => {
                if !menu_open.replace(true) {
                    show_tray_menu(h, &rt3, &upd3);
                    menu_open.set(false);
                }
            }
            TrayAction::Refresh { recreate } => {
                if !WIN_OPEN.load(Ordering::SeqCst) && upd3.is_restart_ready() {
                    unsafe { let _ = PostMessageW(h, WM_QUIT_APP, 0, 0); }
                    return;
                }
                let _ = refresh_tray_icon(h, icon, recreate, &rt3.snapshot().tray_tooltip());
            }
        })));
    });
    let _ = refresh_tray_icon(hwnd, icon, true, &rt.snapshot().tray_tooltip());

    if !background {
        open_or_focus_window(&rt, &updater);
    }

    diag(DiagSub::App, DiagOp::Startup, DiagResult::Ok);
    #[cfg(not(feature = "study"))]
    if let Some(stage) = health_stage
        && let Err(e) = crate::updater::install::report_health(&stage)
    {
        log_error(&format!("Update health handshake failed: {e}"));
    }
    #[cfg(feature = "study")]
    let _ = health_stage;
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
    diag(DiagSub::App, DiagOp::Shutdown, DiagResult::Started);
    crate::mini_widget::close();
    updater.shutdown();
    rt.shutdown();
    // A tray quit may bypass the UI window. Only persist applied settings;
    // uncommitted editor drafts never reach Runtime.
    if let Err(e)=rt.settings().save() {log_error(&format!("Settings not saved on exit: {e}"));}
    if loop_result.is_ok() {
        diag(DiagSub::App, DiagOp::Shutdown, DiagResult::Complete);
        let _ = crate::diagnostics::flush(std::time::Duration::from_millis(150));
    }
    loop_result
}

pub(super) fn build_tray_popup_spec(
    cfg: &Settings,
    snap: &AppSnapshot,
    startup: bool,
) -> PopupSpec {
    let lang = cfg.language;
    let cw = snap.watch.link.connected();
    let connected = cw.is_some();
    let local_bt_audio =
        connected && cfg.watch.device_mode == crate::config::DeviceMode::HuaweiWatch;

    let badge = if snap.hr.live && snap.hr.bpm > 0 {
        let bat = cw
            .and_then(|w| w.battery)
            .map_or_else(String::new, |b| format!(" · {b}%"));
        format!("{} BPM{bat}", snap.hr.bpm)
    } else if let Some(w) = cw {
        w.battery
            .map_or_else(|| crate::i18n::tr(lang, "Connected").to_owned(), |b| format!("{b}%"))
    } else {
        crate::i18n::tr(lang, "Offline").to_owned()
    };

    let open_lbl = crate::i18n::tr(
        lang,
        if cfg!(feature = "study") {
            "Open Pulse simulation"
        } else {
            "Open Nyades Pulse"
        },
    );
    let st_lbl = crate::i18n::tr(
        lang,
        if cfg!(feature = "study") {
            "Simulate startup"
        } else {
            "Start with Windows"
        },
    );

    let mut items = vec![
        PopupItem::ActionRow {
            id: IDM_OPEN as i32,
            label: open_lbl.to_owned(),
            right_label: None,
            icon: PopupIcon::Window,
            tone: RowTone::Highlight,
        },
        PopupItem::ToggleRow {
            id: IDM_MINI as i32,
            label: crate::i18n::tr(lang, "Mini-Widget").to_owned(),
            icon: PopupIcon::Monitor,
            checked: crate::mini_widget::is_open(),
            keep_open: true,
        },
        PopupItem::Separator,
        PopupItem::ToggleRow {
            id: IDM_LIVE_HR as i32,
            label: crate::i18n::tr(lang, "Live HR from watch").to_owned(),
            icon: PopupIcon::Bolt,
            checked: cfg.watch.live_hr,
            keep_open: true,
        },
    ];
    if local_bt_audio {
        items.push(PopupItem::ToggleRow {
            id: IDM_SPEAKER as i32,
            label: crate::i18n::tr(lang, "Sound to watch").to_owned(),
            icon: PopupIcon::None,
            checked: cfg.watch.audio_speaker.unwrap_or(true),
            keep_open: true,
        });
        items.push(PopupItem::ToggleRow {
            id: IDM_MIC as i32,
            label: crate::i18n::tr(lang, "Watch microphone").to_owned(),
            icon: PopupIcon::None,
            checked: cfg.watch.audio_mic.unwrap_or(true),
            keep_open: true,
        });
    }
    if connected {
        items.push(PopupItem::ActionRow {
            id: IDM_FIND as i32,
            label: crate::i18n::tr(lang, "Find watch").to_owned(),
            right_label: None,
            icon: PopupIcon::Radar,
            tone: RowTone::Normal,
        });
    }
    items.push(PopupItem::ActionRow {
        id: IDM_RECONNECT as i32,
        label: crate::i18n::tr(lang, "Reconnect").to_owned(),
        right_label: None,
        icon: PopupIcon::Refresh,
        tone: RowTone::Normal,
    });
    items.push(PopupItem::Separator);
    items.push(PopupItem::ToggleRow {
        id: IDM_STARTUP as i32,
        label: st_lbl.to_owned(),
        icon: PopupIcon::Power,
        checked: startup,
        keep_open: true,
    });
    items.push(PopupItem::ActionRow {
        id: IDM_GITHUB as i32,
        label: crate::i18n::tr(lang, "GitHub").to_owned(),
        right_label: Some("↗".into()),
        icon: PopupIcon::Update,
        tone: RowTone::Normal,
    });
    items.push(PopupItem::Separator);
    items.push(PopupItem::ActionRow {
        id: IDM_QUIT as i32,
        label: crate::i18n::tr(lang, "Quit").to_owned(),
        right_label: None,
        icon: PopupIcon::Quit,
        tone: RowTone::Danger,
    });

    PopupSpec {
        class_name: "NyadesPulse.TrayPopup.LGW".into(),
        title: "Nyades Pulse".into(),
        heading: "Nyades Pulse".into(),
        badge,
        width_dip: 268,
        theme: cfg.theme,
        items,
    }
}

fn show_tray_menu(hwnd: H, rt: &Arc<Runtime>, updater: &Arc<crate::updater::Service>) {
    let cfg = rt.settings();
    let snap = rt.snapshot();
    let spec = build_tray_popup_spec(&cfg, &snap, win::startup_enabled());
    let place = resolve_tray_popup_placement(hwnd, 1, spec.width_dip, spec.logical_height(), 8.0);

    let rt_tog = Arc::clone(rt);
    let snap_tog = snap.clone();
    let chosen = run_popup(
        spec,
        [place.x, place.y],
        place.scale,
        || false,
        move |id, next_checked| {
            match id as u32 {
                IDM_MINI => {
                    crate::mini_widget::toggle(
                        &rt_tog,
                        Arc::new(|| {
                            let h = TRAY_HWND.load(Ordering::Relaxed);
                            if h != 0 {
                                unsafe {
                                    let _ = PostMessageW(h, WM_REOPEN, 0, 0);
                                }
                            }
                        }),
                    );
                    next_checked
                }
                IDM_LIVE_HR => {
                    let mut next = rt_tog.settings();
                    next.watch.live_hr = next_checked;
                    rt_tog.update_settings(next.clone());
                    #[cfg(not(feature = "study"))]
                    let _ = config::save_live_hr(next.watch.live_hr);
                    next_checked
                }
                IDM_SPEAKER | IDM_MIC => {
                    if let Some(w) = snap_tog.watch.link.connected() {
                        let mac = w.mac_str.clone();
                        let dir = if id as u32 == IDM_SPEAKER {
                            crate::audio::Direction::Speaker
                        } else {
                            crate::audio::Direction::Mic
                        };
                        let mut next = rt_tog.settings();
                        let rt_bg = Arc::clone(&rt_tog);
                        let _ = thread::Builder::new()
                            .name("tray-audio-toggle".into())
                            .spawn(move || {
                                if let Ok(confirmed) =
                                    crate::audio::toggle_direct(&mac, dir, next_checked)
                                {
                                    match dir {
                                        crate::audio::Direction::Speaker => {
                                            next.watch.audio_speaker = Some(confirmed);
                                        }
                                        crate::audio::Direction::Mic => {
                                            next.watch.audio_mic = Some(confirmed);
                                        }
                                    }
                                    rt_bg.update_settings(next.clone());
                                    #[cfg(not(feature = "study"))]
                                    let _ = config::save_audio_prefs(
                                        next.watch.audio_speaker,
                                        next.watch.audio_mic,
                                    );
                                }
                            });
                    }
                    next_checked
                }
                IDM_STARTUP => {
                    let _ = win::set_startup(next_checked);
                    win::startup_enabled()
                }
                _ => next_checked,
            }
        },
    );

    match chosen.ok().flatten().map(|v| v as u32) {
        Some(IDM_OPEN) => open_or_focus_window(rt, updater),
        Some(IDM_FIND) => rt.watch_cmd(WatchCmd::FindWatch(true)),
        Some(IDM_RECONNECT) => rt.watch_cmd(WatchCmd::Connect),
        Some(IDM_GITHUB) => {
            #[cfg(not(feature = "study"))]
            unsafe {
                let none = std::ptr::null();
                let _ = ShellExecuteW(
                    hwnd,
                    wide("open").as_ptr(),
                    wide(crate::updater::REPO_WEB).as_ptr(),
                    none,
                    none,
                    1,
                );
            }
        }
        Some(IDM_QUIT) => unsafe {
            PostQuitMessage(0);
        },
        _ => {
            let _ = set_tray_icon(hwnd, 0, NIM_SETFOCUS, "");
        }
    }
}

fn open_or_focus_window(rt: &Arc<Runtime>, updater: &Arc<crate::updater::Service>) {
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
    let upd2 = updater.clone();
    if let Err(e) = thread::Builder::new().name("ui-window".into()).spawn(move || {
        diag(DiagSub::Window, DiagOp::Open, DiagResult::Started);
        if let Err(e) = run_window(&rt2, &upd2) {
            diag(DiagSub::Window, DiagOp::Render, DiagResult::Failed);
            log_error(&e);
        } else {
            diag(DiagSub::Window, DiagOp::Shutdown, DiagResult::Complete);
        }
        WIN_HWND.store(0, Ordering::Relaxed);
        WIN_OPEN.store(false, Ordering::SeqCst);
    }) {
        WIN_OPEN.store(false, Ordering::SeqCst);
        diag(DiagSub::Window, DiagOp::Open, DiagResult::Failed);
        log_error(&format!("Create UI thread: {e}"));
    }
}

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

fn run_window(rt: &Arc<Runtime>, updater: &Arc<crate::updater::Service>) -> Result<(), String> {
    let mut cv = Canvas::new()?;
    let mut ui = UiState::new(rt.settings(), win::startup_enabled());
    let mut surface = native::Surface::new(false)?;
    let hwnd = surface.hwnd;
    WIN_HWND.store(hwnd, Ordering::Relaxed);
    diag(DiagSub::Window, DiagOp::Open, DiagResult::Ok);
    let mut last_theme = ui.settings.theme;
    #[cfg(not(feature="study"))]
    let mut saved_tracker = ui.settings.tracker;
    #[cfg(not(feature="study"))]
    let mut saved_gesture = ui.settings.gesture.clone();
    #[cfg(not(feature="study"))]
    let mut saved_bridge = (
        ui.settings.watch.device_mode,
        ui.settings.watch.bridge_host.clone(),
        ui.settings.watch.bridge_port,
        ui.settings.watch.bridge_pin.clone(),
    );
    #[cfg(not(feature="study"))]
    let mut save_appearance = {
        let mut save = config::AppearanceSave::new(last_theme);
        move |ui: &mut UiState, held: bool| {
            if let Err(e) = save.tick(ui.settings.theme, held, Instant::now()) {
                ui.set_err(format!("Appearance not saved: {e}"));
            }
            save.remaining(Instant::now())
        }
    };
    surface.apply_chrome(&last_theme);

    #[cfg(not(feature="study"))]
    struct CancelOnClose<'a>(&'a Runtime);
    #[cfg(not(feature="study"))]
    impl Drop for CancelOnClose<'_>{
        fn drop(&mut self){ self.0.cancel_call(); }
    }
    #[cfg(not(feature="study"))]
    let _call_guard=CancelOnClose(rt);
    let mut frames=frame::Frames::default();
    let mut draft=draft::Draft::new(&ui.studio);
    loop {
        let start=Instant::now();
        let before=ui.settings.clone();
        let (pw,ph)=surface.size();
        let scale = surface.scale();
        #[cfg(not(feature="study"))]
        let was_call=ui.overlay==crate::ui::Overlay::CallTest;
        let poll=surface.poll(&mut ui);
        #[cfg(not(feature="study"))]
        {
            if poll.is_none() || surface.minimized() || surface.size() != (pw,ph)
                || (was_call && ui.overlay!=crate::ui::Overlay::CallTest) {rt.cancel_call();}
            let pending=rt.call_queued();
            surface.dirty|=pending!=ui.call_queued;
            ui.call_queued=pending;
        }
        if let Err(message)=draft.tick(&ui.studio,Instant::now(),poll.as_ref().is_some_and(|(i,_)|i.down),poll.is_none(),crate::studio::save_draft) {
            if poll.is_none() { return Err(message); }
            ui.set_err(message);
            surface.dirty=true;
        }
        let Some((mut inp,key_act))=poll else {break};
        inp.mx-=crate::ui::RAIL;
        if surface.minimized() || surface.size() != (pw,ph) {
            #[cfg(not(feature="study"))]
            save_appearance(&mut ui,false);
            if surface.minimized() {ui.cancel_layout();ui.studio_player.clear();surface.dirty=true;surface.wait(Duration::from_millis(160));}
            else {ui.window_blur();}
            continue;
        }
        if updater.is_restart_ready() {
            if let Err(e) = ui.settings.save() {
                log_error(&format!("Settings not saved before update restart: {e}"));
            }
            let th = TRAY_HWND.load(Ordering::Relaxed);
            if th != 0 {
                unsafe { let _ = PostMessageW(th, WM_QUIT_APP, 0, 0); }
            }
            return Ok(());
        }
        ui.updater = updater.snapshot();
        let snap=rt.snapshot();
        let want_live = ui.settings.theme.live_desktop_refraction
            && !ui.settings.theme.reduce_transparency
            && !surface.constraints.solid
            && !surface.constraints.high_contrast;
        let ptr_win = (inp.mx + crate::ui::RAIL, inp.my);
        let hover_sig = cv.hover_signature(inp.mx, inp.my);
        let mut need_paint = frames.should_paint(&ui, &snap, inp, (pw, ph), std::mem::take(&mut surface.dirty))
            || hover_sig != surface.last_hover_sig;
        if !need_paint && ui.ui_kit.tick(inp.now, ui.appearance.hex_edit.as_ref(), ui.settings.theme.reduce_motion) {
            need_paint = true;
        }
        if !need_paint {
            let mut gpu_repainted = false;
            if surface.poll_desktop_dirty(want_live) {
                gpu_repainted = surface.present_backdrop_only();
            } else if !ui.settings.theme.reduce_motion
                && (ptr_win.0 - surface.last_ptr.0).hypot(ptr_win.1 - surface.last_ptr.1) > 1.5
                && cv.inner.point_in_glass(ptr_win.0, ptr_win.1)
            {
                surface.last_ptr = ptr_win;
                gpu_repainted = surface.present_pointer_only(ptr_win.0, ptr_win.1);
            }
            let wait = if gpu_repainted {
                Duration::from_millis(8)
            } else {
                frame::Frames::wait_for(&ui)
            };
            #[cfg(not(feature="study"))]
            let wait = wait.min(save_appearance(&mut ui,inp.down));
            surface.wait(wait);
            continue;
        }
        ui.sync(&snap);
        cv.begin(pw as u32,ph as u32,scale,ui.settings.theme.palette()[0]);
        cv.start_workspace(surface.focused());
        cv.accessibility=surface.constraints;
        cv.rg_fallback = !surface.material_ready();
        let settle_key=ui.settle_key();
        let ui_act = ui.render_and_update(&mut cv, &snap, inp);
        surface.last_hover_sig = cv.hover_signature(inp.mx, inp.my);
        surface.last_ptr = ptr_win;
        #[cfg(not(feature="study"))]
        if was_call && ui.overlay!=crate::ui::Overlay::CallTest {rt.cancel_call();}
        // Escape is read before the worker snapshot. Don't turn a stale
        // cancellation into Disconnect if the D3 has just connected.
        let key_act=if matches!(key_act,UiAction::Watch(WatchCmd::Disconnect))
            && !matches!(&snap.watch.link,crate::watch::LinkState::Connecting(_)|crate::watch::LinkState::Pairing(_)){
            UiAction::None
        }else{key_act};
        let act = if matches!(ui_act, UiAction::None) { key_act } else { ui_act };

        if inp.mx>=-crate::ui::RAIL&&inp.my>=0.&&inp.mx<LOGICAL_W&&inp.my<LOGICAL_H {
            surface.cursor(ui.hover_input || ui.ui_kit.hover_input, ui.hover_button);
        }

        if ui.settings != before {
            rt.update_settings(ui.settings.clone());
            #[cfg(not(feature="study"))]
            if ui.settings.call != before.call
                && let Err(e)=config::save_pattern(ui.settings.call) {
                ui.set_err(format!("Test pattern changed for this session only. Could not save: {e}"));
            }
            #[cfg(not(feature="study"))]
            if ui.settings.watch.live_hr != before.watch.live_hr
                && let Err(e) = config::save_live_hr(ui.settings.watch.live_hr)
            {
                ui.set_err(format!("Live HR changed for this session only. Could not save: {e}"));
            }
            #[cfg(not(feature="study"))]
            if ui.settings.language != before.language
                && let Err(e) = config::save_language(ui.settings.language)
            {
                ui.set_err(format!("Language changed for this session only. Could not save: {e}"));
            }
            #[cfg(not(feature="study"))]
            if (ui.settings.watch.audio_speaker != before.watch.audio_speaker
                || ui.settings.watch.audio_mic != before.watch.audio_mic)
                && let Err(e) = config::save_audio_prefs(
                    ui.settings.watch.audio_speaker,
                    ui.settings.watch.audio_mic,
                )
            {
                ui.set_err(format!("Audio toggles changed for this session only. Could not save: {e}"));
            }
            if ui.settings.theme != last_theme {
                last_theme = ui.settings.theme;
                surface.apply_chrome(&last_theme);
            }
        }
        #[cfg(not(feature="study"))]
        let cur_bridge = (
            ui.settings.watch.device_mode,
            ui.settings.watch.bridge_host.clone(),
            ui.settings.watch.bridge_port,
            ui.settings.watch.bridge_pin.clone(),
        );
        #[cfg(not(feature="study"))]
        if !inp.down
            && (ui.settings.tracker != saved_tracker
                || ui.settings.gesture != saved_gesture
                || cur_bridge != saved_bridge)
        {
            saved_tracker = ui.settings.tracker;
            saved_gesture = ui.settings.gesture.clone();
            saved_bridge = cur_bridge;
            if let Err(e) = ui.settings.save() {
                ui.set_err(format!("Settings not saved: {e}"));
            }
        }

        let follow=settle_key || inp.clicked || (ui.page==crate::ui::Page::Studio && inp.wheel!=0.) || ui.settings!=before || !matches!(act, UiAction::None);
        if matches!(&act, UiAction::Quit | UiAction::Hide | UiAction::Minimize)
            && let Err(message)=draft.tick(&ui.studio,Instant::now(),false,true,crate::studio::save_draft) {
            ui.set_err(message);
            surface.dirty=true;
            continue;
        }
        if handle_ui_action(act, &mut surface, &mut ui, rt, updater) {
            return Ok(());
        }

        let want_live = ui.settings.theme.live_desktop_refraction
            && !ui.settings.theme.reduce_transparency
            && !surface.constraints.solid
            && !surface.constraints.high_contrast;
        surface.present(&cv, ui.settings.theme.palette()[0], want_live)?;
        #[cfg(not(feature="study"))]
        save_appearance(&mut ui,inp.down);
        // Some immediate-mode controls mutate state after their own paint.
        // Settle them before waiting, rather than delaying that state a full tick.
        if follow {surface.dirty=true;continue;}
        let wait=frame::Frames::wait_for(&ui);
        surface.wait(if ui.page==crate::ui::Page::Studio {wait}else{wait.saturating_sub(start.elapsed())});
    }
    if let Err(e)=ui.settings.save(){log_error(&format!("Settings not saved on close: {e}"));}
    Ok(())
}

fn handle_ui_action(act: UiAction, surface: &mut native::Surface, ui: &mut UiState, rt: &Arc<Runtime>, updater: &Arc<crate::updater::Service>) -> bool {
    let hwnd = surface.hwnd;
    match act {
        UiAction::None => {}
        UiAction::DragWindow => {
            surface.begin_drag();
        }
        UiAction::Minimize => {
            surface.minimize();
        }
        UiAction::Hide => {
            if let Err(e)=ui.settings.save(){
                ui.set_err(format!("Save failed: {e}"));return false;
            }
            return true;
        }
        UiAction::Quit => {
            if let Err(e)=ui.settings.save(){log_error(&format!("Settings not saved on stop: {e}"));}
            let th = TRAY_HWND.load(Ordering::Relaxed);
            if th != 0 { unsafe { let _ = PostMessageW(th, WM_QUIT_APP, 0, 0); } }
            return true;
        }
        #[cfg(feature="study")]UiAction::StudyCycle=>{rt.cycle();}
        UiAction::Save => {
            match ui.settings.save() {
                Ok(()) => ui.set_ok(if cfg!(feature="study"){"Simulation · settings kept for this session only."}else{"Settings saved."}),
                Err(e) => ui.set_err(format!("Save failed: {e}")),
            }
        }
        UiAction::ToggleStartup => {
            let next = !ui.startup;
            match win::set_startup(next) {
                Ok(()) => {
                    ui.startup = next;
                    ui.set_ok(if cfg!(feature="study"){"Simulation · Windows startup unchanged."}else if next { "Enabled Start with Windows." } else { "Disabled Start with Windows." });
                }
                Err(e) => ui.set_err(e),
            }
        }
        UiAction::ResetStats => {
            rt.reset_stats();
            ui.set_info("Session HR stats cleared.");
        }
        UiAction::CheckUpdates => {
            updater.check_now();
        }
        UiAction::InstallUpdate(ver) => {
            updater.install(ver);
        }
        #[cfg(feature="study")] UiAction::OpenGitHub=>ui.set_info(format!("Simulation · {}", crate::updater::REPO_WEB)),
        #[cfg(feature="study")] UiAction::OpenReleases=>ui.set_info(format!("Simulation · {}", crate::updater::RELEASES_WEB)),
        #[cfg(not(feature="study"))] UiAction::OpenGitHub => {
            let none = std::ptr::null();
            let result = unsafe {
                ShellExecuteW(
                    hwnd,
                    wide("open").as_ptr(),
                    wide(crate::updater::REPO_WEB).as_ptr(),
                    none,
                    none,
                    1,
                )
            };
            if result <= 32 {
                ui.set_err(format!("Open {}", crate::updater::REPO_WEB));
            }
        }
        #[cfg(not(feature="study"))] UiAction::OpenReleases => {
            let none = std::ptr::null();
            let result = unsafe {
                ShellExecuteW(
                    hwnd,
                    wide("open").as_ptr(),
                    wide(crate::updater::RELEASES_WEB).as_ptr(),
                    none,
                    none,
                    1,
                )
            };
            if result <= 32 {
                ui.set_err(format!("Open {}", crate::updater::RELEASES_WEB));
            }
        }
        UiAction::ToggleMiniWidget => {
            crate::mini_widget::toggle(rt, Arc::new(|| {
                let h = TRAY_HWND.load(Ordering::Relaxed);
                if h != 0 { unsafe { let _ = PostMessageW(h, WM_REOPEN, 0, 0); } }
            }));
        }
        UiAction::Ble(cmd) => {
            rt.ble_cmd(cmd);
        }
        UiAction::OptimizeBluetooth => {
            match crate::bt_health::optimize_elevated(hwnd) {
                Ok(()) => {
                    ui.bt_health = crate::bt_health::check();
                    ui.set_ok("Bluetooth power-saving fix started (UAC). Reboot or toggle BT adapter once to apply.");
                }
                Err(e) => ui.set_info(e),
            }
        }
        #[cfg(feature="study")] UiAction::ExportHealthCsv => ui.set_info("Simulation · CSV export is disabled in demo mode."),
        #[cfg(not(feature="study"))] UiAction::ExportHealthCsv => {
            match config::data_dir().and_then(|dir| {
                let path = dir.join("exports").join("NyadesPulse_Health.csv");
                let rows = crate::history::export_csv(&path)?;
                Ok((path, rows))
            }) {
                Ok((path, rows)) => {
                    let arg = format!("/select,\"{}\"", path.display());
                    let _ = Command::new("explorer.exe").arg(arg).spawn();
                    ui.set_ok(format!("Exported {rows} health readings to NyadesPulse_Health.csv."));
                }
                Err(e) => ui.set_err(e),
            }
        }
        #[cfg(feature="study")] UiAction::ExportVrcFury=>ui.set_info("Simulation · VRCFury .unitypackage export stays in memory."),
        #[cfg(not(feature="study"))] UiAction::ExportVrcFury => {
            match config::data_dir().and_then(|dir| {
                crate::vrcfury::export_to_dir(
                    &dir.join("exports"),
                    &ui.settings.contact,
                    &ui.settings.gesture.osc_param,
                )
            }) {
                Ok(path) => {
                    let arg = format!("/select,\"{}\"", path.display());
                    let _ = Command::new("explorer.exe").arg(arg).spawn();
                    ui.set_ok("Exported NyadesPulse_VRCFury.unitypackage — drag into Unity & run Tools → Nyades Pulse.");
                }
                Err(e) => ui.set_err(e),
            }
        }
        #[cfg(feature="study")] UiAction::OpenBluetooth=>ui.set_info("Simulation · Windows Bluetooth settings stay closed."),
        #[cfg(feature="study")] UiAction::OpenFolder=>ui.set_info("Simulation · files are kept in memory."),
        #[cfg(feature="study")] UiAction::PickStudioImage=>ui.set_studio_image("study-image.png".into()),
        #[cfg(feature="study")] UiAction::PickStudioVideo=>ui.set_studio_video("study-loop.mp4".into()),
        #[cfg(feature="study")] UiAction::PickStudioSticker=>ui.set_studio_sticker("study-mark.png".into()),
        #[cfg(feature="study")] UiAction::PickLastVrchatPhoto=>ui.set_info("Simulation · VRChat screenshot scan is disabled in demo mode."),
        #[cfg(feature="study")] UiAction::InstallFfmpeg=>ui.set_info("Simulation · FFmpeg download is disabled in demo mode."),
        #[cfg(feature="study")] UiAction::ExportPulseFace=>ui.set_info("Simulation · .pulseface export stays in memory."),
        #[cfg(feature="study")] UiAction::ImportPulseFace=>ui.set_info("Simulation · .pulseface import stays in memory."),
        UiAction::DropFile(path) => {
            let follow = ui.handle_dropped_file(path);
            if !matches!(follow, UiAction::None) {
                return handle_ui_action(follow, surface, ui, rt, updater);
            }
        }
        #[cfg(feature="study")] UiAction::PickHwt=>ui.hwt_path="Aurora-study.hwt".into(),
        #[cfg(feature="study")] UiAction::PickMusic=>rt.watch_cmd(WatchCmd::UploadMusic("Rain sample.mp3".into())),
        #[cfg(feature="study")] UiAction::PickApp=>rt.watch_cmd(WatchCmd::InstallApp("Study Clock.hap".into())),
        #[cfg(not(feature="study"))] UiAction::OpenBluetooth => {
            // Fixed local URI, exclusively on the user's explicit Open Bluetooth action.
            let none=std::ptr::null();
            let result=unsafe{ShellExecuteW(hwnd,wide("open").as_ptr(),wide("ms-settings:bluetooth").as_ptr(),none,none,1)};
            if result<=32 { ui.set_err("Open Windows Settings > Bluetooth & devices > Add device."); }
        }
        #[cfg(not(feature="study"))] UiAction::OpenFolder => {
            if let Ok(dir) = config::data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = Command::new("explorer.exe").arg(&dir).spawn();
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickStudioImage => {
            if let Some(p) = win::pick_file(hwnd, "Choose Background Image", &[("Images & GIF", "*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif"), ("All", "*.*")]) {
                ui.set_studio_image(p);
                ui.set_info("Background image loaded · drag watch preview to crop or scroll to zoom.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickStudioVideo => {
            if let Some(p) = win::pick_file(hwnd, "Choose Background Video / GIF", &[("Videos & GIF", "*.mp4;*.gif;*.webm;*.mov;*.mkv;*.avi"), ("All", "*.*")]) {
                ui.set_studio_video(p);
                ui.set_info("Video loaded in Screen Studio · drag preview to crop & push to Watch D3.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickStudioSticker => {
            if let Some(p) = win::pick_file(hwnd, "Choose PNG Sticker / Logo", &[("PNG & Images", "*.png;*.webp;*.jpg;*.bmp"), ("All", "*.*")]) {
                ui.set_studio_sticker(p);
                ui.set_info("Sticker added · drag preview in Layers tab or adjust scale/position.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickLastVrchatPhoto => {
            if let Some(p) = win::latest_vrchat_photo() {
                let name = std::path::Path::new(&p)
                    .file_name()
                    .map_or_else(|| p.clone(), |s| s.to_string_lossy().into_owned());
                ui.set_studio_image(p);
                ui.set_ok(format!("Loaded latest VRChat photo: {name}"));
            } else {
                ui.set_err("No VRChat screenshots found in Pictures\\VRChat.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::InstallFfmpeg => {
            if crate::ffmpeg_setup::start_install() {
                ui.ffmpeg_was_installing = true;
                ui.set_info("Downloading portable FFmpeg into %LOCALAPPDATA%\\NyadesPulse\\tools\\…");
            } else if crate::ffmpeg_setup::is_available() {
                ui.set_ok("FFmpeg is already ready.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::ExportPulseFace => {
            let slug: String = ui
                .studio
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
                .collect();
            let def_name = format!(
                "{}.pulseface",
                if slug.trim_matches('_').is_empty() { "NyadesFace" } else { slug.trim_matches('_') }
            );
            if let Some(dest) = win::save_file(
                hwnd,
                "Export Screen Studio Design",
                &def_name,
                &[("Nyades Pulse Face", "*.pulseface"), ("JSON", "*.json")],
                "pulseface",
            ) {
                match crate::studio::export_pulseface_json(&ui.studio)
                    .and_then(|json| std::fs::write(&dest, json).map_err(|e| format!("Save .pulseface: {e}")))
                {
                    Ok(()) => ui.set_ok("Exported shareable .pulseface design (local file paths omitted)."),
                    Err(e) => ui.set_err(e),
                }
            }
        }
        #[cfg(not(feature="study"))] UiAction::ImportPulseFace => {
            if let Some(src) = win::pick_file(
                hwnd,
                "Import Screen Studio Design",
                &[("Nyades Pulse Face", "*.pulseface;*.json"), ("All", "*.*")],
            ) {
                match std::fs::read_to_string(&src)
                    .map_err(|e| format!("Read .pulseface: {e}"))
                    .and_then(|raw| crate::studio::import_pulseface_json(&raw, &ui.studio))
                {
                    Ok(design) => {
                        ui.studio_player.clear();
                        ui.studio = design;
                        ui.studio_preview.0 = 0;
                        ui.set_ok(format!("Imported watch face design \"{}\".", ui.studio.name));
                    }
                    Err(e) => ui.set_err(e),
                }
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickHwt => {
            if let Some(p) = win::pick_file(hwnd, "Choose .hwt Watch Face", &[("Watch Face", "*.hwt;*.bin"), ("All", "*.*")]) {
                ui.hwt_path = p;
                ui.set_info("Watch face selected · preview loaded.");
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickMusic => {
            if let Some(p) = win::pick_file(hwnd, "Upload Audio to Watch D3", &[("Audio", "*.mp3;*.wav;*.aac;*.m4a;*.flac;*.opus"), ("All", "*.*")]) {
                rt.watch_cmd(WatchCmd::UploadMusic(p));
            }
        }
        #[cfg(not(feature="study"))] UiAction::PickApp => {
            if let Some(p) = win::pick_file(hwnd, "Install Watch App", &[("Watch App", "*.hap;*.bin"), ("All", "*.*")]) {
                rt.watch_cmd(WatchCmd::InstallApp(p));
            }
        }
        #[cfg(not(feature="study"))]
        UiAction::StartCall(session)=>{
            if let Err(e)=rt.start_call(session) {
                ui.call_queued=false;
                ui.set_err(e);
            }
        },
        #[cfg(not(feature="study"))]
        UiAction::StopCall(session)=>if let Err(e)=rt.stop_call(session){ui.set_err(e);},
        #[cfg(feature="study")]
        UiAction::StartCall(_)|UiAction::StopCall(_)=>{
            ui.call_queued=false;
            ui.set_info("Simulation only. Nothing sent to a watch.");
        },
        UiAction::ZeroTrackerWatch => {
            rt.zero_tracker_watch();
            ui.set_info("Watch alignment reset — move your arm up & down once to re-lock.");
        }
        UiAction::CalibrateTrackerTpose => {
            rt.start_tracker_tpose();
            ui.set_info("Stand in a T-pose looking straight ahead (3 s)...");
        }
        UiAction::InstallVrDriver => match rt.install_vr_driver() {
            Ok(msg) => ui.set_ok(msg),
            Err(err) => ui.set_err(err),
        },
        UiAction::TestTouch(zone, session) => match rt.test_touch(zone, session) {
            Ok(()) => ui.set_info(if cfg!(feature="study"){"Simulated alert only. Nothing sent to a watch."}else{"Test requested. Waiting for the Watch D3 reply."}),
            Err(reason) => ui.set_err(reason),
        },
        #[cfg(not(feature="study"))]
        UiAction::Watch(WatchCmd::AutoLayout(request))=>{
            if !rt.try_layout(request.clone()){ui.layout_auto.failed(&request);}
        }
        UiAction::Watch(cmd) => rt.watch_cmd(cmd),
    }
    false
}

#[cfg(not(feature = "study"))]
fn format_safe_panic_location(
    version: &str,
    thread_name: &str,
    file: Option<&str>,
    line: Option<u32>,
    col: Option<u32>,
) -> String {
    let clean_thread: String = thread_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(32)
        .collect();
    let thread_lbl = if clean_thread.is_empty() { "unnamed" } else { &clean_thread };
    let loc = match (file, line, col) {
        (Some(raw), Some(l), Some(c)) => {
            let norm = raw.replace('\\', "/");
            let rel = if let Some(idx) = norm.rfind("/src/") {
                norm.get(idx + 1..).unwrap_or("unknown")
            } else if norm.starts_with("src/") {
                norm.as_str()
            } else {
                norm.rsplit('/').next().unwrap_or("unknown")
            };
            let safe_rel: String = rel
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-'))
                .take(80)
                .collect();
            format!("{safe_rel}:{l}:{c}")
        }
        _ => "unknown".to_owned(),
    };
    let utc_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("utc_s={utc_s} version={version} thread={thread_lbl} loc={loc}\n")
}

#[cfg(not(any(test, feature = "study")))]
fn record_panic_location(info: &std::panic::PanicHookInfo<'_>) {
    let Ok(dir) = crate::config::data_dir() else {
        return;
    };
    let current = std::thread::current();
    let tname = current.name().unwrap_or("unnamed");
    let (file, line, col) = info
        .location()
        .map_or((None, None, None), |l| (Some(l.file()), Some(l.line()), Some(l.column())));
    let entry = format_safe_panic_location(env!("CARGO_PKG_VERSION"), tname, file, line, col);
    let _ = std::fs::write(dir.join("last-panic.txt"), entry.as_bytes());
}

#[cfg(all(test, not(feature = "study")))]
mod panic_diag_tests {
    use super::format_safe_panic_location;

    #[test]
    fn panic_location_strips_user_paths_and_keeps_relative_source() {
        let out = format_safe_panic_location(
            "0.4.2",
            "watch worker/secret!",
            Some(r"C:\Users\Alice\Projects\nyades-pulse\src\watch.rs"),
            Some(1234),
            Some(17),
        );
        assert!(out.contains("version=0.4.2 "));
        assert!(out.contains("thread=watchworkersecret "));
        assert!(out.contains("loc=src/watch.rs:1234:17\n"));
        assert!(!out.contains("Alice"));
        assert!(!out.contains("Users"));

        let dep = format_safe_panic_location(
            "0.4.2",
            "",
            Some(r"C:\Users\Alice\.cargo\registry\src\crate-1.0\lib.rs"),
            Some(42),
            Some(9),
        );
        assert!(dep.contains("thread=unnamed "));
        assert!(!dep.contains("Alice"));
    }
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
