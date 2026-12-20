//! Windows Core Audio endpoint policy for the specific connected watch. No watch commands or audio capture.
use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

static AUDIO_OP_LOCK: Mutex<()> = Mutex::new(());
static MANUAL_TOGGLE_GEN: AtomicU64 = AtomicU64::new(0);
use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
            CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_LOCATE_DEVNODE_NORMAL,
            CM_Locate_DevNodeW, CR_BUFFER_SMALL, CR_SUCCESS,
        },
        Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID, DEVPROPTYPE},
    },
    Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE},
    Media::Audio::{
        DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED,
        IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender,
    },
    System::{
        Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize, STGM_READ,
            StructuredStorage::{PROPVARIANT, PropVariantClear},
        },
        Variant::{VT_CLSID, VT_LPWSTR},
    },
};
use windows::core::{GUID, HRESULT, HSTRING, PCWSTR};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870a_f99c_171d_4f9e_af0d_e63d_f40c_2bc9);
static PKEY_DEVICE_CONTAINER_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: DEVPKEY_Device_ContainerId.fmtid,
    pid: DEVPKEY_Device_ContainerId.pid,
};
/// `PKEY_Device_InstanceId` of the parent audio adapter in `MMDevices` (`{1}.BTHHFENUM\...`).
static PKEY_AUDIO_ADAPTER_INSTANCE_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb3f8_fa53_0004_438e_9003_51a4_6e13_9bfc),
    pid: 2,
};

#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows_core::IUnknown {
    unsafe fn get_mix_format(&self, id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    unsafe fn get_device_format(
        &self,
        id: PCWSTR,
        default: i32,
        format: *mut *mut c_void,
    ) -> HRESULT;
    unsafe fn reset_device_format(&self, id: PCWSTR) -> HRESULT;
    unsafe fn set_device_format(
        &self,
        id: PCWSTR,
        endpoint: *mut c_void,
        mix: *mut c_void,
    ) -> HRESULT;
    unsafe fn get_processing_period(
        &self,
        id: PCWSTR,
        default: i32,
        default_period: *mut i64,
        min_period: *mut i64,
    ) -> HRESULT;
    unsafe fn set_processing_period(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    unsafe fn get_share_mode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    unsafe fn set_share_mode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    unsafe fn get_property_value(
        &self,
        id: PCWSTR,
        fx_store: i32,
        key: *const c_void,
        value: *mut c_void,
    ) -> HRESULT;
    unsafe fn set_property_value(
        &self,
        id: PCWSTR,
        fx_store: i32,
        key: *const c_void,
        value: *mut c_void,
    ) -> HRESULT;
    unsafe fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
    unsafe fn set_endpoint_visibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

struct ComGuard(bool);
impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(format!("Windows COM initialization failed: {hr}"))
        }
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct PropVar(PROPVARIANT);
impl PropVar {
    fn as_guid(&self) -> Option<GUID> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            (inner.vt == VT_CLSID && !inner.Anonymous.puuid.is_null())
                .then(|| *inner.Anonymous.puuid)
        }
    }
    fn as_string(&self) -> Option<String> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                inner.Anonymous.pwszVal.to_string().ok()
            } else {
                None
            }
        }
    }
}
impl Drop for PropVar {
    fn drop(&mut self) {
        let _ = unsafe { PropVariantClear(&raw mut self.0) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Speaker,
    Mic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub speaker: Option<bool>,
    pub mic: Option<bool>,
}

impl Prefs {
    pub fn get(self, dir: Direction) -> Option<bool> {
        match dir {
            Direction::Speaker => self.speaker,
            Direction::Mic => self.mic,
        }
    }
}

/// If a Watch D3 endpoint is already disabled in Windows (never the Windows default)
/// and Pulse has no saved preference yet, adopt `Some(false)` so future re-pairs keep it off.
pub fn adopt_disabled_prefs(routes: &Routes, mut prefs: Prefs) -> Prefs {
    if prefs.speaker.is_none()
        && matches!(routes.get(Direction::Speaker), Route::Ready { enabled: false, .. })
    {
        prefs.speaker = Some(false);
    }
    if prefs.mic.is_none()
        && matches!(routes.get(Direction::Mic), Route::Ready { enabled: false, .. })
    {
        prefs.mic = Some(false);
    }
    prefs
}

fn routes_match_prefs(routes: &Routes, prefs: Prefs) -> bool {
    for dir in [Direction::Speaker, Direction::Mic] {
        if let Some(desired) = prefs.get(dir) {
            match routes.get(dir) {
                Route::Ready { enabled, .. } if *enabled == desired => {}
                Route::Ready { .. } | Route::Missing => return false,
                Route::Multiple | Route::Unavailable => {}
            }
        }
    }
    true
}

pub fn manual_toggle_gen() -> u64 {
    MANUAL_TOGGLE_GEN.load(Ordering::Acquire)
}

/// Toggles a connected watch's Windows Core Audio endpoint directly (used by the system tray menu).
pub fn toggle_direct(mac: &str, dir: Direction, target_enabled: bool) -> Result<bool, String> {
    MANUAL_TOGGLE_GEN.fetch_add(1, Ordering::AcqRel);
    let _guard = AUDIO_OP_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = inspect(mac)?;
    let Route::Ready { id, enabled } = now.get(dir) else {
        return Err("Watch audio endpoint is not ready.".into());
    };
    if *enabled == target_enabled {
        return Ok(target_enabled);
    }
    set_endpoint(id, target_enabled)?;
    for _ in 0..8 {
        if inspect(mac).is_ok_and(|r| {
            matches!(r.get(dir), Route::Ready { id: live, enabled } if live == id && *enabled == target_enabled)
        }) {
            return Ok(target_enabled);
        }
        thread::sleep(Duration::from_millis(125));
    }
    Err("Windows did not confirm the audio toggle.".into())
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Missing,
    Multiple,
    Unavailable,
    Ready {
        id: String,
        enabled: bool,
    },
}
impl Route {
    pub fn intent(&self) -> Option<bool> {
        if let Self::Ready { enabled, .. } = self {
            Some(!enabled)
        } else {
            None
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Missing => "Not present",
            Self::Multiple => "Multiple endpoints",
            Self::Unavailable => "Not available",
            Self::Ready { enabled: true, .. } => "On",
            Self::Ready { enabled: false, .. } => "Off",
        }
    }
}
#[derive(Default, Debug)]
pub struct Routes {
    speaker: Route,
    mic: Route,
}
impl Routes {
    pub fn get(&self, dir: Direction) -> &Route {
        match dir {
            Direction::Speaker => &self.speaker,
            Direction::Mic => &self.mic,
        }
    }
    fn add(&mut self, dir: Direction, r: Route) {
        let slot = match dir {
            Direction::Speaker => &mut self.speaker,
            Direction::Mic => &mut self.mic,
        };
        *slot = if matches!(slot, Route::Missing) {
            r
        } else {
            Route::Multiple
        };
    }
}
fn address(s: &str) -> Option<String> {
    let mut addr = String::new();
    for pair in s.split(':') {
        if pair.len() != 2 || !pair.bytes().all(|v| v.is_ascii_hexdigit()) {
            return None;
        }
        addr.push_str(pair);
    }
    (addr.len() == 12).then(|| addr.to_ascii_uppercase())
}
fn is_watch_parent(id: &str, addr: &str) -> bool {
    let mut bits = id.split('\\');
    bits.next()
        .is_some_and(|s| s.eq_ignore_ascii_case("BTHENUM"))
        && bits
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(&format!("DEV_{addr}")))
        && bits.next().is_some()
}
fn safe_endpoint(id: &str) -> bool {
    let valid_prefix = id.starts_with("{0.0.0.") || id.starts_with("{0.0.1.");
    let valid_body = id.split_once("}.{").is_some_and(|(head, tail)| {
        !head.is_empty() && tail.strip_suffix('}').is_some_and(|guid| guid.len() >= 32)
    });
    valid_prefix
        && valid_body
        && id.len() < 128
        && id
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || b"{}.-".contains(&c))
}
fn strip_adapter_prefix(raw: &str) -> Option<&str> {
    let stripped = if raw.starts_with('{') {
        raw.split_once("}.")?.1
    } else {
        raw
    };
    (!stripped.is_empty()).then_some(stripped)
}
fn is_a2dp_sink_capture(dir: Direction, parent_pnp: &str) -> bool {
    dir == Direction::Mic
        && parent_pnp
            .to_ascii_uppercase()
            .contains("{0000110A-0000-1000-8000-00805F9B34FB}")
}
fn endpoint_enabled(state: DEVICE_STATE) -> Option<bool> {
    if state == DEVICE_STATE_ACTIVE || state == DEVICE_STATE_UNPLUGGED {
        Some(true)
    } else if state == DEVICE_STATE_DISABLED {
        Some(false)
    } else {
        None
    }
}
fn target<'a>(shown: &Route, now: &'a Route) -> Option<(&'a str, bool)> {
    match now {
        Route::Ready { id, enabled } if shown == now => Some((id, !enabled)),
        _ => None,
    }
}
fn ids(filter: &str, flag: u32) -> Result<Vec<String>, String> {
    let f = HSTRING::from(filter);
    let flag = flag | CM_GETIDLIST_FILTER_PRESENT;
    for _ in 0..3 {
        let mut size = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&raw mut size, &f, flag) } != CR_SUCCESS
            || size > 1_000_000
        {
            break;
        }
        let mut buf = vec![0; size as usize];
        let r = unsafe { CM_Get_Device_ID_ListW(&f, &mut buf, flag) };
        if r == CR_BUFFER_SMALL {
            continue;
        }
        if r == CR_SUCCESS {
            return Ok(buf
                .split(|&v| v == 0)
                .take_while(|v| !v.is_empty())
                .map(String::from_utf16_lossy)
                .collect());
        }
        break;
    }
    Err("Windows device inventory is unavailable. Try Refresh.".into())
}
fn node(id: &str) -> Option<u32> {
    let h = HSTRING::from(id);
    let mut node = 0;
    (unsafe { CM_Locate_DevNodeW(&raw mut node, &h, CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS)
        .then_some(node)
}
fn container(node: u32) -> Option<GUID> {
    let mut guid = GUID::zeroed();
    let mut size = size_of::<GUID>() as u32;
    let mut ty = DEVPROPTYPE::default();
    let ret = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_ContainerId,
            &raw mut ty,
            Some((&raw mut guid).cast()),
            &raw mut size,
            0,
        )
    };
    (ret == CR_SUCCESS
        && ty == DEVPROP_TYPE_GUID
        && size == 16
        && guid != GUID::zeroed()
        && guid != GUID::from_u128(0x0000_0000_0000_0000_ffff_ffff_ffff_ffff))
    .then_some(guid)
}
fn device_id(dev: &IMMDevice) -> Option<String> {
    let raw = unsafe { dev.GetId() }.ok()?;
    let text = unsafe { raw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    text
}
fn inspect(mac: &str) -> Result<Routes, String> {
    let addr = address(mac).ok_or("No connected watch address.")?;
    let mut parents = ids("BTHENUM", CM_GETIDLIST_FILTER_ENUMERATOR)?
        .into_iter()
        .filter(|s| is_watch_parent(s, &addr));
    let watch = parents
        .next()
        .and_then(|s| node(&s))
        .and_then(container)
        .ok_or("Watch is not present in Windows. Reconnect and refresh.")?;
    if parents.next().is_some() {
        return Err("Ambiguous watch identity; no changes made.".into());
    }
    let _com = ComGuard::init()?;
    let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| format!("Windows audio inventory is unavailable: {e}"))?;
    let mut routes = Routes::default();
    let state_mask =
        DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0);
    for (dir, flow) in [(Direction::Speaker, eRender), (Direction::Mic, eCapture)] {
        let list = unsafe { enumerator.EnumAudioEndpoints(flow, state_mask) }
            .map_err(|e| format!("Could not list Windows audio endpoints: {e}"))?;
        let count = unsafe { list.GetCount() }
            .map_err(|e| format!("Could not read Windows audio count: {e}"))?;
        for idx in 0..count {
            let Ok(dev) = (unsafe { list.Item(idx) }) else {
                continue;
            };
            let Some(id) = device_id(&dev) else {
                continue;
            };
            if !safe_endpoint(&id) {
                continue;
            }
            let Ok(store) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else {
                continue;
            };
            let cid = unsafe { store.GetValue(&raw const PKEY_DEVICE_CONTAINER_ID) }
                .ok()
                .map(PropVar)
                .and_then(|pv| pv.as_guid());
            if cid != Some(watch) {
                continue;
            }
            // Skip stale endpoints whose parent Bluetooth audio adapter is no longer present,
            // and ignore A2DP Sink capture receivers (music-from-watch, not watch microphone).
            if let Some(parent_raw) = unsafe { store.GetValue(&raw const PKEY_AUDIO_ADAPTER_INSTANCE_ID) }
                .ok()
                .map(PropVar)
                .and_then(|pv| pv.as_string())
                && let Some(parent_pnp) = strip_adapter_prefix(&parent_raw)
            {
                if node(parent_pnp).is_none() || is_a2dp_sink_capture(dir, parent_pnp) {
                    continue;
                }
            }
            let state = match unsafe { dev.GetState() } {
                Ok(st) => match endpoint_enabled(st) {
                    Some(enabled) => Route::Ready { id, enabled },
                    None => continue,
                },
                Err(_) => Route::Unavailable,
            };
            routes.add(dir, state);
        }
    }
    Ok(routes)
}
fn set_endpoint(id: &str, enable: bool) -> Result<(), String> {
    // Toggle only one validated Windows Core Audio MMDevice endpoint via IPolicyConfig::SetEndpointVisibility.
    if !safe_endpoint(id) {
        return Err("Invalid audio endpoint. No changes made.".into());
    }
    let _com = ComGuard::init()?;
    let policy: IPolicyConfig = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
        .map_err(|e| format!("Windows audio policy service is unavailable: {e}"))?;
    let wide = HSTRING::from(id);
    unsafe { policy.set_endpoint_visibility(PCWSTR(wide.as_ptr()), i32::from(enable)) }
        .ok()
        .map_err(|e| format!("Windows rejected this endpoint change ({e})."))
}
fn change(mac: &str, dir: Direction, shown: &Route) -> Result<(), String> {
    let _guard = AUDIO_OP_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = inspect(mac)?;
    let (id, enable) = target(shown, now.get(dir)).ok_or("Endpoint changed. Refresh and retry.")?;
    set_endpoint(id, enable)?;
    for _ in 0..8 {
        if inspect(mac).is_ok_and(|r| {
            matches!(r.get(dir), Route::Ready { id: live, enabled } if live == id && *enabled == enable)
        }) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(125));
    }
    Err("Windows has not confirmed the new state. Refresh before retrying.".into())
}

/// Inspects Watch D3 audio endpoints and automatically restores any saved `Prefs`
/// (for example after Windows recreates `BTHHFPAUDIO` endpoints on re-pair or reconnect).
/// Backs off immediately if the user triggered a manual toggle (`expected_gen` changed).
pub fn sync_for_connect(
    mac: &str,
    prefs: Prefs,
    expected_gen: u64,
) -> Result<(Routes, bool), String> {
    let _guard = AUDIO_OP_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let current = inspect(mac)?;
    if (prefs.speaker.is_none() && prefs.mic.is_none())
        || MANUAL_TOGGLE_GEN.load(Ordering::Acquire) != expected_gen
    {
        return Ok((current, true));
    }
    let mut changed_any = false;
    for dir in [Direction::Speaker, Direction::Mic] {
        let Some(desired) = prefs.get(dir) else {
            continue;
        };
        let Route::Ready { id, enabled } = current.get(dir) else {
            continue;
        };
        if *enabled == desired {
            continue;
        }
        if MANUAL_TOGGLE_GEN.load(Ordering::Acquire) != expected_gen {
            return Ok((inspect(mac)?, true));
        }
        if set_endpoint(id, desired).is_ok() {
            changed_any = true;
            for _ in 0..8 {
                if inspect(mac).is_ok_and(|r| {
                    matches!(r.get(dir), Route::Ready { id: live, enabled } if live == id && *enabled == desired)
                }) {
                    break;
                }
                thread::sleep(Duration::from_millis(125));
            }
        }
    }
    let latest = if changed_any { inspect(mac)? } else { current };
    let matched = routes_match_prefs(&latest, prefs);
    Ok((latest, matched))
}

type Update = (Result<Routes, String>, Option<String>, bool);
#[derive(Default)]
pub struct Panel {
    mac: String,
    session: u64,
    pub routes: Routes,
    pub note: String,
    result: Option<Receiver<Update>>,
    retry_at: Option<Instant>,
    retries_left: u8,
}
impl Panel {
    pub fn sync(&mut self, connected: Option<(&str, u64)>, prefs: Prefs) {
        let (addr, sess) = connected.unwrap_or(("", 0));
        if self.mac != addr || self.session != sess {
            *self = Self {
                mac: addr.to_string(),
                session: sess,
                retries_left: if addr.is_empty() { 0 } else { 5 },
                ..Default::default()
            };
            if !addr.is_empty() {
                self.run_restore(prefs);
            }
        }
        if let Some(rx) = &self.result {
            match rx.try_recv() {
                Ok((Ok(r), message, matched)) => {
                    let incomplete = !matched
                        || matches!(r.speaker, Route::Missing)
                        || matches!(r.mic, Route::Missing);
                    self.routes = r;
                    self.note = message.unwrap_or_default();
                    self.result = None;
                    if incomplete && self.retries_left > 0 {
                        self.retries_left -= 1;
                        self.retry_at = Some(Instant::now() + Duration::from_secs(2));
                    } else {
                        self.retry_at = None;
                    }
                }
                Ok((Err(e), message, _)) => {
                    self.routes = Routes::default();
                    self.note = message.map_or(e.clone(), |m| format!("{m} {e}"));
                    self.result = None;
                    self.retry_at = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.routes = Routes::default();
                    self.note = "Could not read Windows audio status.".into();
                    self.result = None;
                    self.retry_at = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        } else if self.retry_at.is_some_and(|t| Instant::now() >= t) {
            self.retry_at = None;
            self.run_restore(prefs);
        }
    }
    pub fn busy(&self) -> bool {
        self.result.is_some()
    }
    pub fn retry_due(&self, now: Instant) -> bool {
        self.retry_at.is_some_and(|t| now >= t)
    }
    fn run_restore(&mut self, prefs: Prefs) {
        if self.busy() || self.mac.is_empty() {
            return;
        }
        let mac = self.mac.clone();
        let expected_gen = manual_toggle_gen();
        let (tx, rx) = mpsc::channel();
        self.result = Some(rx);
        self.note = "Reading Windows audio devices...".into();
        thread::spawn(move || {
            let res = sync_for_connect(&mac, prefs, expected_gen);
            match res {
                Ok((routes, matched)) => {
                    let _ = tx.send((Ok(routes), None, matched));
                }
                Err(e) => {
                    let _ = tx.send((Err(e), None, false));
                }
            }
        });
    }
    pub fn run(&mut self, dir: Option<Direction>) {
        if self.busy() || self.mac.is_empty() {
            return;
        }
        if dir.is_some() {
            MANUAL_TOGGLE_GEN.fetch_add(1, Ordering::AcqRel);
            self.retry_at = None;
            self.retries_left = 0;
        }
        let task = dir.map(|d| (d, self.routes.get(d).clone()));
        let mac = self.mac.clone();
        let (tx, rx) = mpsc::channel();
        self.result = Some(rx);
        self.note = if task.is_some() {
            "Applying Windows audio change..."
        } else {
            "Reading Windows audio devices..."
        }
        .into();
        thread::spawn(move || {
            let msg = task.map(|(d, shown)| {
                change(&mac, d, &shown)
                    .map_or_else(|e| e, |()| "Windows confirmed the change.".into())
            });
            let _ = tx.send((inspect(&mac), msg, true));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bluetooth_identity_is_exact() {
        assert_eq!(
            address("01:23:45:67:89:ab").as_deref(),
            Some("0123456789AB")
        );
        for bad in [
            "",
            "01:23:45:67:89:aZ",
            "01:23:45:67:89",
            "01:23:45:67:89:AB&",
        ] {
            assert!(address(bad).is_none());
        }
        assert!(is_watch_parent(
            r"BTHENUM\DEV_0123456789AB\LOCAL",
            "0123456789AB"
        ));
        assert!(!is_watch_parent(
            r"BTHENUM\DEV_0123456789ABC\LOCAL",
            "0123456789AB"
        ));
        assert!(!is_watch_parent(
            r"BTHLE\DEV_0123456789AB\LOCAL",
            "0123456789AB"
        ));
    }
    #[test]
    fn never_target_a_bluetooth_parent_or_command_line() {
        assert!(safe_endpoint(
            "{0.0.0.00000000}.{f0000000-0000-0000-0000-000000000001}"
        ));
        assert!(safe_endpoint(
            "{0.0.1.00000000}.{e6a2f476-c25a-4f46-ac6d-e5fa019e76bf}"
        ));
        for bad in [
            r"SWD\MMDEVAPI\{0.0.0.00000000}.{f0000000-0000-0000-0000-000000000001}",
            r"BTHENUM\DEV_0123456789AB",
            r#"SWD\MMDEVAPI\" /force"#,
            r"SWD\MMDEVAPI\*",
            "{0.0.0.00000000}.{short}",
            "{0.0.2.00000000}.{f0000000-0000-0000-0000-000000000001}",
            r"ROOT\MEDIA\0000",
        ] {
            assert!(!safe_endpoint(bad), "unexpectedly accepted {bad}");
        }
    }
    #[test]
    fn strips_mmdevice_adapter_prefix() {
        assert_eq!(
            strip_adapter_prefix(r"{1}.BTHHFENUM\BTHHFPAUDIO\B&1A76EDA1&A&97"),
            Some(r"BTHHFENUM\BTHHFPAUDIO\B&1A76EDA1&A&97")
        );
        assert_eq!(
            strip_adapter_prefix(r"BTHHFENUM\BTHHFPAUDIO\B&1A76EDA1&A&97"),
            Some(r"BTHHFENUM\BTHHFPAUDIO\B&1A76EDA1&A&97")
        );
        assert_eq!(strip_adapter_prefix("{1}."), None);
        assert_eq!(strip_adapter_prefix(""), None);
    }
    #[test]
    fn directions_are_independent_and_conflicts_do_not_pick_first() {
        let mut routes = Routes::default();
        routes.add(Direction::Mic, endpoint("mic", false));
        routes.add(Direction::Speaker, endpoint("out", true));
        assert_eq!(routes.get(Direction::Speaker).intent(), Some(false));
        assert_eq!(routes.get(Direction::Mic).intent(), Some(true));
        routes.add(Direction::Speaker, endpoint("second", true));
        assert_eq!(routes.get(Direction::Speaker).intent(), None);
        assert_eq!(routes.get(Direction::Mic).intent(), Some(true));
    }
    fn endpoint(id: &str, enabled: bool) -> Route {
        Route::Ready {
            id: id.into(),
            enabled,
        }
    }
    #[test]
    fn stale_user_intent_never_toggles_replacement_device() {
        let shown = endpoint("old", true);
        assert_eq!(target(&shown, &endpoint("new", true)), None);
        assert_eq!(target(&shown, &endpoint("old", false)), None);
        assert_eq!(target(&shown, &shown), Some(("old", false)));
        assert_eq!(target(&Route::Missing, &Route::Missing), None);
    }
    #[test]
    fn unplugged_hands_free_is_enabled_and_a2dp_sink_capture_is_ignored() {
        assert_eq!(endpoint_enabled(DEVICE_STATE_ACTIVE), Some(true));
        assert_eq!(endpoint_enabled(DEVICE_STATE_UNPLUGGED), Some(true));
        assert_eq!(endpoint_enabled(DEVICE_STATE_DISABLED), Some(false));
        assert!(is_a2dp_sink_capture(
            Direction::Mic,
            r"BTHENUM\{0000110A-0000-1000-8000-00805F9B34FB}_LOCALMFG&001D\A&32ECF218&0&0123456789AB_C00000000"
        ));
        assert!(!is_a2dp_sink_capture(
            Direction::Speaker,
            r"BTHENUM\{0000110A-0000-1000-8000-00805F9B34FB}_LOCALMFG&001D\A&32ECF218&0&0123456789AB_C00000000"
        ));
        assert!(!is_a2dp_sink_capture(
            Direction::Mic,
            r"BTHHFENUM\BTHHFPAUDIO\B&1A76EDA1&B&97"
        ));
    }
    #[test]
    fn disabled_adoption_and_pref_matching_behave_safely() {
        let mut routes = Routes::default();
        routes.add(Direction::Speaker, endpoint("spk", false));
        routes.add(Direction::Mic, endpoint("mic", true));

        // Only disabled endpoints are auto-adopted when no preference is saved yet.
        let adopted = adopt_disabled_prefs(&routes, Prefs::default());
        assert_eq!(adopted, Prefs { speaker: Some(false), mic: None });

        // Explicit saved prefs are never overwritten by adoption.
        let explicit = Prefs { speaker: Some(true), mic: Some(false) };
        assert_eq!(adopt_disabled_prefs(&routes, explicit), explicit);
        assert!(!routes_match_prefs(&routes, explicit));
        assert!(routes_match_prefs(
            &routes,
            Prefs { speaker: Some(false), mic: Some(true) }
        ));
    }
    #[test]
    #[ignore = "read-only live check; requires paired D3 address in NYADES_D3_TEST_ADDRESS"]
    fn live_audio_probe_read_only() {
        let mac = std::env::var("NYADES_D3_TEST_ADDRESS").unwrap_or_default();
        let routes = inspect(&mac);
        assert!(routes.is_ok(), "hardware query failed: {routes:?}");
        if let Ok(routes) = routes {
            for dir in [Direction::Speaker, Direction::Mic] {
                println!("{dir:?}: {}", routes.get(dir).label());
                assert!(matches!(routes.get(dir), Route::Ready { .. }));
            }
        }
    }
}
