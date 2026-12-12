//! Windows audio endpoint policy for the specific connected watch. No watch commands or audio capture.
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::*,
        Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID, DEVPROPTYPE},
    },
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    Media::Audio::{DEVINTERFACE_AUDIO_CAPTURE, DEVINTERFACE_AUDIO_RENDER},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
};
use windows::core::{GUID, HSTRING, PCWSTR, w};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Speaker,
    Mic,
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
    let u = id.to_ascii_uppercase();
    u.strip_prefix(r"SWD\MMDEVAPI\").is_some_and(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_hexdigit() || b"{}.-".contains(&c))
    }) && u.len() < 180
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
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, &f, flag) } != CR_SUCCESS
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
    (unsafe { CM_Locate_DevNodeW(&mut node, &h, CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS)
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
            &mut ty,
            Some((&raw mut guid).cast()),
            &mut size,
            0,
        )
    };
    (ret == CR_SUCCESS
        && ty == DEVPROP_TYPE_GUID
        && size == 16
        && guid != GUID::zeroed()
        && guid != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff))
    .then_some(guid)
}
fn interface(id: &str, guid: &GUID) -> bool {
    let mut len = 0;
    let h = HSTRING::from(id);
    unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut len,
            guid,
            &h,
            CM_GET_DEVICE_INTERFACE_LIST_ALL_DEVICES,
        ) == CR_SUCCESS
            && len > 1
    }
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
    let mut routes = Routes::default();
    // GUID_DEVCLASS_AUDIOENDPOINT. Device direction is obtained from the interface, not parsed from an opaque ID.
    for id in ids(
        "{c166523c-fe0c-4a94-a586-f1a80cfbbf3e}",
        CM_GETIDLIST_FILTER_CLASS,
    )? {
        if !safe_endpoint(&id) {
            continue;
        }
        let Some(dev) = node(&id) else { continue };
        if container(dev) != Some(watch) {
            continue;
        }
        let dir = match (
            interface(&id, &DEVINTERFACE_AUDIO_RENDER),
            interface(&id, &DEVINTERFACE_AUDIO_CAPTURE),
        ) {
            (true, false) => Direction::Speaker,
            (false, true) => Direction::Mic,
            _ => continue,
        };
        let mut flags = CM_DEVNODE_STATUS_FLAGS::default();
        let mut problem = CM_PROB::default();
        let ret = unsafe { CM_Get_DevNode_Status(&mut flags, &mut problem, dev, 0) };
        let state = if ret != CR_SUCCESS {
            Route::Unavailable
        } else if problem == CM_PROB_DISABLED {
            Route::Ready { id, enabled: false }
        } else if problem.0 == 0 && flags.contains(DN_STARTED | DN_DISABLEABLE) {
            Route::Ready { id, enabled: true }
        } else {
            Route::Unavailable
        };
        routes.add(dir, state);
    }
    Ok(routes)
}
fn set_endpoint(id: &str, enable: bool) -> Result<(), String> {
    // Elevate only Microsoft's PnPUtil, with one validated literal SWD audio endpoint.
    // No parent, profile, wildcard, device class, reboot or /force switches.
    if !safe_endpoint(id) {
        return Err("Invalid audio endpoint. No changes made.".into());
    }
    let mut system = [0u16; 512];
    let n = unsafe { GetSystemDirectoryW(Some(&mut system)) } as usize;
    let dir = system
        .get(..n)
        .filter(|v| !v.is_empty() && n < system.len())
        .ok_or("Cannot locate Windows system directory.")?;
    let exe = HSTRING::from(format!("{}\\pnputil.exe", String::from_utf16_lossy(dir)));
    let args = HSTRING::from(format!(
        r#"/{}-device "{}""#,
        if enable { "enable" } else { "disable" },
        id
    ));
    let mut action = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    init.ok().map_err(|e| e.to_string())?;
    let launched = unsafe { ShellExecuteExW(&mut action) };
    unsafe { CoUninitialize() };
    launched.map_err(|e| {
        if e.code().0 as u32 == 0x800704c7 {
            "Windows permission was cancelled. Nothing changed.".to_string()
        } else {
            format!("Windows could not launch PnPUtil: {e}")
        }
    })?;
    if action.hProcess.is_invalid() {
        return Err("Windows did not return a process handle; refresh status.".into());
    }
    let mut code = 0;
    let wait = unsafe { WaitForSingleObject(action.hProcess, 60_000) };
    let ret = unsafe { GetExitCodeProcess(action.hProcess, &mut code) };
    let _ = unsafe { CloseHandle(action.hProcess) };
    if wait != WAIT_OBJECT_0 {
        return Err("Windows is still processing the change. Refresh to check.".into());
    }
    ret.map_err(|e| e.to_string())?;
    match code {
        0 => Ok(()),
        3010 => Err("Windows requested a restart. No restart was performed.".into()),
        _ => Err(format!(
            "Windows rejected this endpoint change (code {code})."
        )),
    }
}
fn change(mac: &str, dir: Direction, shown: &Route) -> Result<(), String> {
    let now = inspect(mac)?;
    let (id, enable) = target(shown, now.get(dir)).ok_or("Endpoint changed. Refresh and retry.")?;
    set_endpoint(id, enable)?;
    for _ in 0..8 {
        if inspect(mac).is_ok_and(|r| matches!(r.get(dir),Route::Ready { id: live,enabled } if live==id && *enabled==enable)){return Ok(())}
        thread::sleep(Duration::from_millis(250));
    }
    Err("Windows has not confirmed the new state. Refresh before retrying.".into())
}

type Update = (Result<Routes, String>, Option<String>);
#[derive(Default)]
pub struct Panel {
    mac: String,
    pub routes: Routes,
    pub note: String,
    result: Option<Receiver<Update>>,
}
impl Panel {
    pub fn sync(&mut self, connected: Option<&str>) {
        let addr = connected.unwrap_or_default();
        if self.mac != addr {
            *self = Self {
                mac: addr.to_string(),
                ..Default::default()
            };
            if !addr.is_empty() {
                self.run(None)
            }
        }
        let Some(rx) = &self.result else { return };
        match rx.try_recv() {
            Ok((Ok(r), message)) => {
                self.routes = r;
                self.note = message.unwrap_or_default();
                self.result = None
            }
            Ok((Err(e), message)) => {
                self.routes = Routes::default();
                self.note = message.map_or(e.clone(), |m| format!("{m} {e}"));
                self.result = None
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.routes = Routes::default();
                self.note = "Could not read Windows audio status.".into();
                self.result = None
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    pub fn busy(&self) -> bool {
        self.result.is_some()
    }
    pub fn run(&mut self, dir: Option<Direction>) {
        if self.busy() || self.mac.is_empty() {
            return;
        }
        let task = dir.map(|d| (d, self.routes.get(d).clone()));
        let mac = self.mac.clone();
        let (tx, rx) = mpsc::channel();
        self.result = Some(rx);
        self.note = if task.is_some() {
            "Waiting for Windows permission and verification..."
        } else {
            "Reading Windows audio devices..."
        }
        .into();
        thread::spawn(move || {
            let msg = task.map(|(d, shown)| {
                change(&mac, d, &shown)
                    .map_or_else(|e| e, |()| "Windows confirmed the change.".into())
            });
            let _ = tx.send((inspect(&mac), msg));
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
            r"SWD\MMDEVAPI\{0.0.0.00000000}.{f0000000-0000-0000-0000-000000000001}"
        ));
        for bad in [
            r"BTHENUM\DEV_0123456789AB",
            r#"SWD\MMDEVAPI\" /force"#,
            r"SWD\MMDEVAPI\*",
            r"SWD\MMDEVAPI\",
            r"ROOT\MEDIA\0000",
        ] {
            assert!(!safe_endpoint(bad));
        }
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
    #[ignore = "read-only live check; requires paired D3 address in NYADES_D3_TEST_ADDRESS"]
    fn live_audio_probe_read_only() {
        let mac = std::env::var("NYADES_D3_TEST_ADDRESS").unwrap_or_default();
        let routes = inspect(&mac).unwrap_or_else(|e| panic!("hardware query: {e}"));
        for dir in [Direction::Speaker, Direction::Mic] {
            println!("{dir:?}: {}", routes.get(dir).label());
            assert!(matches!(routes.get(dir), Route::Ready { .. }));
        }
    }
}
