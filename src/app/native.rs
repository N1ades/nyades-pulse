//! Desktop composition underlay, GPU content swap chain and opaque GDI fallback.
mod compositor;
use super::*;
use std::collections::VecDeque;

const NO_REDIRECTION: u32 = 0x0020_0000;
#[cfg(test)]
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(hwnd: H, attr: u32, dst: *mut u32, len: u32) -> i32;
    fn DwmIsCompositionEnabled(flag: *mut i32) -> i32;
}
// Re-enable a normal redirection bitmap only for the opaque fallback.
fn opaque(hwnd: H) {
    unsafe {
        let ex = GetWindowLongW(hwnd, -20) as u32;
        let _ = SetWindowLongW(hwnd, -20, (ex & !NO_REDIRECTION) as i32);
        let _ = SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x0037);
    }
}

const POPUP: u32 = 0x80000000;
const CLASS_NAME:&str=if cfg!(feature="rust-glass-study"){"NyadesPulse.RustGlass.06"}else if cfg!(feature="study"){"NyadesPulse.FullStudy.04"}else{"NyadesPulse.LiquidSurface"};
const OVER: u32 = 0x01ff0000; // AC_SRC_OVER | flags=0 | ConstantAlpha=255 | AC_SRC_ALPHA
#[repr(C)]
struct Info {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bpp: u16,
    compression: u32,
    image_size: u32,
    hres: i32,
    vres: i32,
    used: u32,
    important: u32,
    color: u32,
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(src: H) -> H;
    fn DeleteDC(dc: H) -> i32;
    fn CreateDIBSection(
        dc: H,
        info: *const Info,
        usage: u32,
        bits: *mut *mut u32,
        section: H,
        offset: u32,
    ) -> H;
    fn SelectObject(dc: H, obj: H) -> H;
    fn DeleteObject(obj: H) -> i32;
    fn BitBlt(dest: H, x: i32, y: i32, w: i32, h: i32, src: H, sx: i32, sy: i32, op: u32) -> i32;
    fn GdiFlush() -> i32;
}
#[link(name = "msimg32")]
unsafe extern "system" {
    fn AlphaBlend(
        dest: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: H,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: u32,
    ) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn MsgWaitForMultipleObjectsEx(n: u32, p: *const H, ms: u32, mask: u32, flags: u32) -> u32;
    fn GetDC(hwnd: H) -> H;
    fn ReleaseDC(hwnd: H, dc: H) -> i32;
    fn GetForegroundWindow() -> H;
    fn GetKeyState(key: i32) -> i16;
    fn PeekMessageW(msg: *mut Msg, hwnd: H, low: u32, high: u32, how: u32) -> i32;
    fn SetCapture(hwnd: H) -> H;
    fn GetCapture() -> H;
    fn ScreenToClient(hwnd: H, p: *mut Point) -> i32;
    fn WindowFromPoint(pt: Point) -> H;
    fn IsWindowVisible(hwnd: H) -> i32;
    fn SetCursor(cur: H) -> H;
    fn LoadCursorW(inst: H, name: *const u16) -> H;
    fn IsIconic(hwnd: H) -> i32;
    fn GetClientRect(hwnd: H, r: *mut WorkArea) -> i32;
}

struct Dib {
    dc: H,
    bmp: H,
    old: H,
    bits: *mut u32,
    w: usize,
    h: usize,
}
impl Dib {
    fn new(w: usize, h: usize) -> Result<Self, String> {
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return Err("Invalid surface size".into());
        }
        let info = Info {
            size: 40,
            width: w as i32,
            height: -(h as i32),
            planes: 1,
            bpp: 32,
            compression: 0,
            image_size: 0,
            hres: 0,
            vres: 0,
            used: 0,
            important: 0,
            color: 0,
        };
        unsafe {
            let dc = CreateCompatibleDC(0);
            if dc == 0 {
                return Err("CreateCompatibleDC failed".into());
            }
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &raw const info, 0, &raw mut bits, 0, 0);
            if bmp == 0 || bits.is_null() {
                if bmp != 0 {
                    let _ = DeleteObject(bmp);
                }
                let _ = DeleteDC(dc);
                return Err("CreateDIBSection failed".into());
            }
            let old = SelectObject(dc, bmp);
            if old == 0 || old == -1 {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(dc);
                return Err("SelectObject failed".into());
            }
            Ok(Self {
                dc,
                bmp,
                old,
                bits,
                w,
                h,
            })
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        // Top-down 32bpp BI_RGB has exactly width*4 bytes per row.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.w * self.h) }
    }
    fn write(&mut self, pixels: &[u32], layered: bool) -> Result<(), String> {
        if pixels.len() != self.w * self.h {
            return Err("Incorrect frame size".into());
        }
        // Most runs in this UI are solid. Avoid repeating three integer
        // multiplies for identical translucent pixels on the same scanline.
        let mut last = 0;
        let mut packed = 0;
        for (src, dst) in pixels.iter().copied().zip(self.pixels()) {
            if src != last || !layered {
                packed = if layered {
                    premultiply(src)
                } else {
                    src | 0xff00_0000
                };
                last = src;
            }
            *dst = packed;
        }
        Ok(())
    }
    fn composite(&self, bg: u32) -> Result<Vec<u32>, String> {
        let mut dst = Self::new(self.w, self.h)?;
        dst.pixels().fill(bg | 0xff000000);
        let (w, h) = (self.w as i32, self.h as i32);
        unsafe {
            if AlphaBlend(dst.dc, 0, 0, w, h, self.dc, 0, 0, w, h, OVER) == 0 || GdiFlush() == 0 {
                return Err("GDI AlphaBlend failed".into());
            }
        }
        Ok(dst.pixels().to_vec())
    }
    fn put(&self, hwnd: H) -> bool {
        unsafe {
            let dc = GetDC(hwnd);
            if dc == 0 {
                return false;
            }
            let ok = BitBlt(
                dc,
                0,
                0,
                self.w as i32,
                self.h as i32,
                self.dc,
                0,
                0,
                0x00cc0020,
            );
            let flush = GdiFlush();
            let _ = ReleaseDC(hwnd, dc);
            ok != 0 && flush != 0
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

#[inline]
fn premultiply(px: u32) -> u32 {
    let a = px >> 24;
    if a == 255 {
        return px;
    }
    let c = |s: u32| ((((px >> s) & 255) * a + 127) / 255) << s;
    (a << 24) | c(16) | c(8) | c(0)
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragAcceptFiles(hwnd: H, accept: i32);
    fn DragQueryFileW(hdrop: usize, index: u32, buf: *mut u16, cch: u32) -> u32;
    fn DragFinish(hdrop: usize);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Down(i32, i32),
    Up(i32, i32),
    Wheel(i16),
    Char(u16),
    Press(Key),
    DropFile,
    Blur,
    LostCapture,
    Repaint,
    Material,
    Close,
}
thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const {RefCell::new(VecDeque::new())};
    static DROPPED_FILES: RefCell<VecDeque<String>> = const {RefCell::new(VecDeque::new())};
}
fn post(e: Event) {
    EVENTS.with(|q| q.borrow_mut().push_back(e));
}
fn key(v: usize, ctrl: bool, shift: bool, repeat: bool) -> Option<Key> {
    if repeat && !matches!(v, 8 | 37 | 39) {
        return None;
    }
    Some(match v {
        8 => Key::Backspace,
        13 => Key::Enter,
        27 => Key::Escape,
        32 => Key::Space,
        35 => Key::End,
        36 => Key::Home,
        37 => Key::Left,
        39 => Key::Right,
        49 => Key::AudioSpeaker,
        50 => Key::AudioMic,
        82 => Key::AudioRefresh,
        9 => match (ctrl, shift) {
            (true, true) => Key::PreviousPage,
            (true, false) => Key::NextPage,
            (false, true) => Key::BackTab,
            (false, false) => Key::Tab,
        },
        65 if ctrl => Key::SelectAll,
        86 if ctrl => Key::Paste,
        _ => return None,
    })
}

#[repr(C)]#[derive(Default)]
struct MonitorInfo{size:u32,monitor:WorkArea,work:WorkArea,flags:u32}
#[link(name="user32")]
unsafe extern "system"{
    fn MonitorFromRect(rect:*const WorkArea,flags:u32)->H;
    fn GetMonitorInfoW(m:H,info:*mut MonitorInfo)->i32;
}
fn fitted_rect(r:&WorkArea,work:&WorkArea,dpi:u16)->(i32,i32,i32,i32){
    let scale=fit_scale(f32::from(dpi),work.right-work.left,work.bottom-work.top);
    let w=(LOGICAL_W*scale).round()as i32;
    let h=(LOGICAL_H*scale).round()as i32;
    (r.left.clamp(work.left,(work.right-w).max(work.left)),r.top.clamp(work.top,(work.bottom-h).max(work.top)),w,h)
}
#[test]
fn negative_monitor_coordinates_keep_all_controls_visible(){
    let w=WorkArea{left:-1600,right:0,top:65,bottom:925};
    let r=WorkArea{left:-1200,right:100,top:80,bottom:1020};
    let(x,y,ww,hh)=fitted_rect(&r,&w,192);
    assert!(x>=w.left&&y>=w.top&&x+ww<=w.right&&y+hh<=w.bottom);
}
unsafe extern "system" fn window_proc(h: H, msg: u32, w: usize, l: isize) -> isize {
    let x = i32::from(l as i16);
    let y = i32::from((l >> 16) as i16);
    match msg {
        0x0007 => post(Event::Repaint),
        0x0010 => post(Event::Close),
        0x000f => {
            post(Event::Repaint);
            return unsafe { DefWindowProcW(h, msg, w, l) };
        }
        0x031e | 0x031a | 0x001a => {
            post(Event::Material);
            return unsafe { DefWindowProcW(h, msg, w, l) };
        }
        0x0201 => {
            unsafe {
                let _ = SetCapture(h);
            }
            post(Event::Down(x, y));
        }
        0x0202 => {
            post(Event::Up(x, y));
            unsafe {
                if GetCapture() == h {
                    let _ = ReleaseCapture();
                }
            }
        }
        0x020a => post(Event::Wheel((w >> 16) as i16)),
        0x0218 if matches!(w,0x04|0x07|0x12) => {
            // Suspend/resume drops any armed gesture and cancels the pattern.
            post(Event::Blur);
            return unsafe { DefWindowProcW(h,msg,w,l) };
        }
        0x0008 | 0x001f => {
            post(Event::Blur);
            unsafe {
                if GetCapture() == h {
                    let _ = ReleaseCapture();
                }
            }
        }
        0x0215 => post(Event::LostCapture),
        0x0102 => {
            if w >= 32 && unsafe { GetKeyState(17) >= 0 } {
                post(Event::Char(w as u16));
            }
        }
        0x0100 => {
            if let Some(k) = key(
                w,
                unsafe { GetKeyState(17) < 0 },
                unsafe { GetKeyState(16) < 0 },
                l & (1 << 30) != 0,
            ) {
                post(Event::Press(k));
            }
        }
        0x02e0 if l != 0 => {
            // Preserve the suggested local position, but shrink the full work
            // area to fit a smaller secondary monitor at its new DPI.
            let r=unsafe{&*(l as *const WorkArea)};
            let mut info=MonitorInfo{size:size_of::<MonitorInfo>()as u32,..Default::default()};
            unsafe{
                let monitor=MonitorFromRect(r,2);
                let (x,y,width,height)=if monitor!=0&&GetMonitorInfoW(monitor,&raw mut info)!=0{
                    fitted_rect(r,&info.work,w as u16)
                }else{(r.left,r.top,r.right-r.left,r.bottom-r.top)};
                let _=SetWindowPos(h,0,x,y,width,height,0x14);
            }
            post(Event::Blur);
        }
        0x0233 => {
            // WM_DROPFILES -> accept native Explorer drag-and-drop onto Nyades Pulse
            let hdrop = w;
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
            if count > 0 {
                let len = unsafe { DragQueryFileW(hdrop, 0, std::ptr::null_mut(), 0) };
                if len > 0 && len < 4096 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let copied = unsafe { DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), buf.len() as u32) };
                    if copied > 0 {
                        let path = String::from_utf16_lossy(buf.get(..copied as usize).unwrap_or(&[]));
                        if !path.is_empty() {
                            DROPPED_FILES.with(|q| q.borrow_mut().push_back(path));
                            post(Event::DropFile);
                        }
                    }
                }
            }
            unsafe { DragFinish(hdrop); }
        }
        0x0014 => return 1,
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    0
}

/// Consult Windows only at creation and when it announces a change.
/// No registry writes, no preference migration, and no desktop sampling.
fn accessibility() -> crate::canvas::Accessibility {
    use crate::canvas::Accessibility;
    #[cfg(any(test,feature="study"))]
    { Accessibility::default() }
    #[cfg(not(any(test,feature="study")))]
    {
        use windows::UI::ViewManagement::{AccessibilitySettings,UISettings};
        let options=UISettings::new().ok();
        let high_contrast=AccessibilitySettings::new().and_then(|a|a.HighContrast()).unwrap_or(false);
        let still=options.as_ref().and_then(|o|o.AnimationsEnabled().ok())==Some(false);
        let solid=options.as_ref().and_then(|o|o.AdvancedEffectsEnabled().ok())==Some(false);
        Accessibility{solid,still,high_contrast}
    }
}
pub(super) struct Surface {
    pub(super) constraints:crate::canvas::Accessibility,
    pub(super) hwnd: H,
    dib: Dib,
    pub(super) layered: bool,
    scene: Option<compositor::Scene>,
    pub(super) dirty: bool,
    down: bool,
    high: Option<u16>,
    visible: bool,
}
impl Surface {
    pub(super) fn new(w: usize, h: usize, area: &WorkArea, preview: bool) -> Result<Self, String> {
        let dib = Dib::new(w, h)?;
        let cls = wide(CLASS_NAME);
        let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
        let wc = WndClassW {
            style: 0,
            proc: window_proc,
            cls_extra: 0,
            wnd_extra: 0,
            inst,
            icon: 0,
            cursor: 0,
            bg: 0,
            menu: std::ptr::null(),
            name: cls.as_ptr(),
        };
        let title = wide(if preview {
            "Nyades Pulse · Preview"
        } else {
            if cfg!(feature="rust-glass-study"){"Nyades Pulse · rust-glass 06 · Simulation"}else if cfg!(feature="study"){"Nyades Pulse · Full UI 04 · Simulation"}else{"Nyades Pulse"}
        });
        let x = area.left + (area.right - area.left - w as i32).max(0) / 2;
        let y = area.top + (area.bottom - area.top - h as i32).max(0) / 2;
        let hwnd = unsafe {
            let _ = RegisterClassW(&raw const wc);
            CreateWindowExW(
                NO_REDIRECTION | if preview { 0x08000080 } else { 0x40000 },
                cls.as_ptr(),
                title.as_ptr(),
                POPUP,
                x,
                y,
                w as i32,
                h as i32,
                0,
                0,
                inst,
                0,
            )
        };
        if hwnd == 0 {
            return Err(format!("Window create: {}", unsafe { GetLastError() }));
        }
        if !preview {
            unsafe { DragAcceptFiles(hwnd, 1); }
        }
        EVENTS.with(|q| q.borrow_mut().clear());
        DROPPED_FILES.with(|q| q.borrow_mut().clear());
        let scene = match compositor::Scene::new(hwnd, w as u32, h as u32) {
            Ok(m) => Some(m),
            Err(e) => {
                if preview && cfg!(feature="study"){unsafe{DestroyWindow(hwnd);} return Err(format!("GPU compositor: {e:?}"));}
                opaque(hwnd);
                None
            }
        };
        Ok(Self {
            hwnd,
            dib,
            constraints:if preview {Default::default()}else{accessibility()},
            layered: scene.is_some(),
            scene,
            dirty: true,
            down: false,
            high: None,
            visible: false,
        })
    }

    pub(super) fn size(&self) -> (usize, usize) {
        let mut r = WorkArea::default();
        if unsafe { GetClientRect(self.hwnd, &raw mut r) } != 0 && r.right > 0 && r.bottom > 0 {
            (r.right as usize, r.bottom as usize)
        } else {
            (self.dib.w, self.dib.h)
        }
    }
    pub(super) fn cursor(&self, edit: bool, button: bool) {
        let mut pt = Point::default();
        if unsafe { GetCursorPos(&raw mut pt) == 0 || WindowFromPoint(pt) != self.hwnd } {
            return;
        }
        let resource = if edit {
            32513
        } else if button {
            32649
        } else {
            32512
        };
        unsafe {
            let _ = SetCursor(LoadCursorW(
                0,
                std::ptr::dangling::<u16>().with_addr(resource),
            ));
        }
    }
    #[cfg(feature="study")]
    pub(super) fn probe(&mut self,cv:&Canvas,read:bool)->Result<Vec<u32>,String>{
        let scene=self.scene.as_mut().ok_or("GPU compositor unavailable")?;
        scene.frame(&cv.content,cv,&cv.glass,read).map_err(|e|e.to_string())
    }
    #[cfg(feature="study")]
    pub(super) fn stats(&self)->(usize,usize){
        self.scene.as_ref().map_or((0,0),|s|(s.presents,s.bands()))
    }
    #[cfg(feature="rust-glass-ui")] pub(super) fn material_ready(&self)->bool { self.scene.is_some() }
    #[cfg(feature="rust-glass-ui")] pub(super) fn material_motion(&self)->bool { self.scene.as_ref().is_some_and(|s|s.glass.repaint) }
    #[cfg(feature="rust-glass-study")] pub(super) fn host_status(&self)-> Result<String,String>{
        self.scene.as_ref().ok_or("GPU compositor unavailable")?.host_status().map_err(|e|e.to_string())
    }
    #[cfg(feature="rust-glass-study")] pub(super) fn material_stats(&self)->String {
        self.scene.as_ref().map_or_else(||"No renderer".into(),|s|{
            let g=&s.glass;
            format!("{} · uploads={} paints={} readbacks={} gpu_ms_last={:?}",g.latest,g.uploads,g.steps,g.readbacks,g.last_gpu_ms)
        })
    }
    fn submit(&mut self, cv:&Canvas)->Result<(),String>{
        if let Some(scene)=self.scene.as_mut() {
            if cv.origin>0. && scene.frame(&cv.content,cv,&cv.glass,false).is_ok(){
                return Ok(());
            }
            self.scene=None;
            self.layered=false;
            opaque(self.hwnd);
            // Do not show incomplete ink after device loss. The next frame
            // gets all CPU controls; do not replay this frame's input.
            #[cfg(feature="rust-glass-ui")] {self.dirty=true;return Ok(());}
        }
        // Lost device: the very same controls and ink on an opaque background.
        if cv.origin>0. && cv.content.len()==cv.pixels().len(){
            let flat:Vec<u32>=cv.content.iter().zip(cv.pixels()).map(|(&b,&i)|crate::canvas::blend_px(b,i,(i>>24) as u8)).collect();
            self.dib.write(&flat,false)?;
        }else{self.dib.write(cv.pixels(),false)?;}
        if self.dib.put(self.hwnd){Ok(())}else{Err("Window presentation failed".into())}
    }

    pub(super) fn present(&mut self, cv: &Canvas) -> Result<(), String> {
        let (w, h) = cv.size();
        if w != self.dib.w || h != self.dib.h {
            self.dib = Dib::new(w, h)?;
        }
        self.submit(cv)?;
        #[cfg(feature="rust-glass-ui")] if self.scene.is_none()&&!cv.rg_fallback {return Ok(());}
        if !self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, 5);
            }
            self.visible = true;
        }
        Ok(())
    }

    pub(super) fn wait(&self, timeout: Duration) {
        if timeout.is_zero() || EVENTS.with(|q| !q.borrow().is_empty()) {
            return;
        }
        let ms = timeout.as_millis().clamp(1, 250) as u32;
        // Queue-aware wait: mouse/keyboard wake us immediately, including
        // an already queued WM_CHAR following a key press.
        let result = unsafe { MsgWaitForMultipleObjectsEx(0, std::ptr::null(), ms, 0x04ff, 4) };
        if result == u32::MAX {
            thread::sleep(Duration::from_millis(8));
        }
    }

    pub(super) fn poll(&mut self, ui: &mut UiState, scale: f32) -> Option<(InputState, UiAction)> {
        let mut msg: Msg = unsafe { zeroed() };
        unsafe {
            while PeekMessageW(&raw mut msg, 0, 0, 0, 1) != 0 {
                if msg.code == 0x0012 {
                    return None;
                }
                // Space activates the focussed control. Translating that same
                // key into WM_CHAR would overwrite a newly selected field.
                if msg.code != 0x0100 || msg.w != 32 || ui.active_edit.is_some() {
                    let _ = TranslateMessage(&raw const msg);
                }
                let _ = DispatchMessageW(&raw const msg);
            }
        }
        let focus = unsafe { GetForegroundWindow() == self.hwnd && IsIconic(self.hwnd) == 0 };
        let mut pt = Point::default();
        unsafe {
            let _ = GetCursorPos(&raw mut pt);
            let _ = ScreenToClient(self.hwnd, &raw mut pt);
        }
        let mut input = InputState {
            mx: pt.x as f32 / scale,
            my: pt.y as f32 / scale,
            pressed: false,
            down: self.down,
            clicked: false,
            wheel: 0.,
            now: Instant::now(),
        };
        let mut action = UiAction::None;
        if !focus {
            self.down = false;
            input.down = false;
            self.high = None;
            ui.window_blur();
        }
        // Process a quick tap as two distinct frames, with actual event positions.
        // Lost focus takes precedence even if focus returned before the next frame.
        let cancelled = EVENTS.with(|q| q.borrow().contains(&Event::Blur));
        if cancelled {
            self.down = false;
            input.down = false;
            ui.window_blur();
        }
        while let Some(event) = EVENTS.with(|q| q.borrow_mut().pop_front()) {
            self.dirty = true;
            match event {
                Event::Repaint => {}
                Event::Material => {
                    self.constraints=accessibility();
                    self.dirty = true;
                }
                Event::Close => return None,
                Event::Blur => {
                    self.down = false;
                    input.down = false;
                    self.high = None;
                    ui.window_blur();
                }
                Event::LostCapture => {
                    if self.down {
                        self.down = false;
                        input.down = false;
                        ui.window_blur();
                    }
                }
                Event::DropFile => {
                    if let Some(path) = DROPPED_FILES.with(|q| q.borrow_mut().pop_front()) {
                        action = UiAction::DropFile(path);
                        break;
                    }
                }
                _ if !focus || cancelled => (),
                Event::Down(x, y) | Event::Up(x, y) => {
                    input.mx = x as f32 / scale;
                    input.my = y as f32 / scale;
                    let down = matches!(event, Event::Down(..));
                    input.pressed = down && !self.down;
                    input.clicked = !down && self.down;
                    self.down = down;
                    input.down = down;
                    break;
                }
                Event::Wheel(ticks) => input.wheel += f32::from(ticks) / 120.,
                Event::Char(unit) => {
                    if (0xd800..=0xdbff).contains(&unit) {
                        self.high = Some(unit);
                        continue;
                    }
                    for ch in
                        char::decode_utf16(self.high.take().into_iter().chain(Some(unit))).flatten()
                    {
                        ui.on_char(ch);
                    }
                }
                Event::Press(k) => {
                    let clip = if k == Key::Paste && ui.active_edit.is_some() {
                        arboard::Clipboard::new()
                            .ok()
                            .and_then(|mut c| c.get_text().ok())
                    } else {
                        None
                    };
                    action = ui.on_key(k, clip.as_deref());
                    break;
                }
            }
        }
        Some((input, action))
    }

    pub(super) fn focused(&self)->bool{unsafe{GetForegroundWindow()==self.hwnd}}
    pub(super) fn minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd) != 0 }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.scene = None;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Exercise precisely the same window and GDI source as the normal entry
/// point. It is never shown. The destination DIBs contain only fixture pixels.
pub(super) fn prove(cv: &Canvas) -> Result<(Vec<u32>, Vec<u32>), String> {
    let (w, h) = cv.size();
    let before = unsafe { GetForegroundWindow() };
    let mut surface = Surface::new(w, h, &WorkArea::default(), true)?;
    surface.submit(cv)?;
    // The alpha audit measures the content texture, not an OS screenshot.
    if !surface.layered {
        surface.dib.write(cv.pixels(), true)?;
    }
    if unsafe { IsWindowVisible(surface.hwnd) != 0 || GetForegroundWindow() == surface.hwnd }
        || surface.size() != (w, h)
    {
        return Err("The audit window must be hidden and correctly sized.".into());
    }
    let a = surface.dib.composite(0)?;
    let b = surface.dib.composite(0xffffff)?;
    if before == surface.hwnd {
        return Err("Unexpected test activation".into());
    }
    for ((src, black), white) in cv.pixels().iter().zip(&a).zip(&b) {
        let diff = (255 - (src >> 24)) as i32;
        for shift in [0, 8, 16] {
            let channel = |p: u32| ((p >> shift) & 255u32) as i32;
            if (channel(*white) - channel(*black) - diff).abs() > 1
                || (channel(*black) - channel(premultiply(*src))).abs() > 1
            {
                return Err("DIB alpha or color order did not round-trip.".into());
            }
        }
    }
    Ok((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_windows_redirected_surface_and_two_real_gdi_backgrounds() -> Result<(), String> {
        let mut cv = Canvas::new()?;
        cv.begin(360, 200, 1., 0x090b0f);
        cv.backdrop(0x0b111d, 0x152030, 0x6ddbda, 45, false);
        let (black, white) = prove(&cv)?;
        assert_ne!(black, white);
        assert_eq!(premultiply(0x80ff0000), 0x80800000);
        assert_eq!(premultiply(0x00ff4455), 0);
        Ok(())
    }
    #[test]
    fn explicit_keyboard_actions_and_shortcuts_never_repeat() {
        assert_eq!(key(13, false, false, true), None);
        assert_eq!(key(32, false, false, true), None);
        assert_eq!(key(86, true, false, false), Some(Key::Paste));
        assert_eq!(key(65, true, false, false), Some(Key::SelectAll));
        assert_eq!(key(9, true, true, false), Some(Key::PreviousPage));
        assert_eq!(key(8, false, false, true), Some(Key::Backspace));
    }
}

#[cfg(test)]
mod measure;
