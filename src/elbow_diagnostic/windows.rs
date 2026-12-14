//! Windows local message-mode pipe. The caller must attest the peer before
//! challenge reads and signing. This module never starts SteamVR or Pulse.
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

type Handle = *mut c_void;
const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
const PIPE_PREFIX: &str = r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.";
const PIPE_ACCESS: u32 = 0x0010_0183; // SYNCHRONIZE, (READ/WRITE)_ATTRIBUTES, (READ/WRITE)_DATA
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const SECURITY_SQOS_IDENTIFICATION: u32 = 0x0011_0000;
const IO_PENDING: u32 = 997;
const WAIT_OBJECT_0: u32 = 0;
const MESSAGE_MODE: u32 = 2;
const OPEN_EXISTING: u32 = 3;

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: Handle,
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Overlapped>() == 32);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        create: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn CreateEventW(attr: *const c_void, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn SetNamedPipeHandleState(
        h: Handle,
        mode: *const u32,
        max_count: *const u32,
        timeout: *const u32,
    ) -> i32;
    fn GetNamedPipeServerProcessId(h: Handle, pid: *mut u32) -> i32;
    fn ReadFile(h: Handle, out: *mut u8, len: u32, read: *mut u32, op: *mut Overlapped) -> i32;
    fn WriteFile(
        h: Handle,
        data: *const u8,
        len: u32,
        written: *mut u32,
        op: *mut Overlapped,
    ) -> i32;
    fn GetOverlappedResult(h: Handle, op: *mut Overlapped, len: *mut u32, wait: i32) -> i32;
    fn CancelIoEx(h: Handle, op: *mut Overlapped) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn GetLastError() -> u32;
    fn QueryPerformanceCounter(ticks: *mut i64) -> i32;
    fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
    fn ProcessIdToSessionId(pid: u32, id: *mut u32) -> i32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn owned(h: Handle) -> Option<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        None
    } else {
        // This is a new non-inheritable Win32 handle, not a borrowed pseudo-handle.
        Some(unsafe { OwnedHandle::from_raw_handle(h) })
    }
}
pub(crate) fn session_id(pid: u32) -> Option<u32> {
    if pid == 0 {
        return None;
    }
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &raw mut id) } != 0).then_some(id)
}
pub(crate) fn prod_pipe(id: u32) -> String {
    format!("{PIPE_PREFIX}{id}")
}

#[derive(Clone, Copy)]
pub(crate) struct Qpc {
    hz: u64,
}
impl Qpc {
    pub(crate) fn get() -> Option<Self> {
        let mut freq = 0;
        if unsafe { QueryPerformanceFrequency(&raw mut freq) } == 0
            || !(1..=1_000_000_000).contains(&freq)
        {
            return None;
        }
        Some(Self {
            hz: u64::try_from(freq).ok()?,
        })
    }
    pub(crate) fn now(self) -> Option<u64> {
        let mut t = 0;
        if unsafe { QueryPerformanceCounter(&raw mut t) } == 0 || t <= 0 {
            return None;
        }
        ns(u64::try_from(t).ok()?, self.hz)
    }
}
fn ns(ticks: u64, freq: u64) -> Option<u64> {
    if !(1..=1_000_000_000).contains(&freq) {
        return None;
    }
    let s = 1_000_000_000u64;
    let whole = (ticks / freq).checked_mul(s)?;
    whole
        .checked_add((ticks % freq) * s / freq)
        .filter(|&t| t != 0)
}

pub(crate) struct Pipe(OwnedHandle);
impl Pipe {
    pub(crate) fn open(name: &str) -> Option<Self> {
        let suffix = name.strip_prefix(PIPE_PREFIX)?;
        if suffix.is_empty()
            || suffix.len() > 100
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return None;
        }
        Self::open_named_local(name)
    }

    /// The standalone QA binary may address only its distinct ephemeral
    /// v2 namespace. Neither this helper nor the fixture can open v2 Local.
    #[allow(dead_code)]
    pub(crate) fn open_pose_ephemeral(name: &str) -> Option<Self> {
        let token = name.strip_prefix(r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.")?;
        if token.is_empty()
            || token.len() > 64
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        Self::open_named_local(name)
    }

    #[cfg(feature="private-reference-probe")]
    pub(crate) fn open_reference_probe(name:&str)->Option<Self>{
        #[cfg(feature="forearm-bootstrap")]
        let suffix=name.strip_prefix(r"\\.\pipe\Nyades.Pulse.ForearmBootstrap.v3.Local.")?;
        #[cfg(not(feature="forearm-bootstrap"))]
        let suffix=name.strip_prefix(r"\\.\pipe\Nyades.Pulse.Reference.Probe.Local.")?;
        let (owner,token)=suffix.split_once('.')?;
        if owner.parse::<u32>().ok()?!=session_id(std::process::id())? || token.len()!=32 ||
           !token.bytes().all(|n|n.is_ascii_digit() || matches!(n,b'a'..=b'f')){return None;}
        Self::open_named_local(name)
    }

    #[cfg(feature="steamvr-forearm")]
    pub(crate) fn open_forearm(name:&str)->Option<Self>{
        #[cfg(forearm_sender_lab)]
        if let Some(id)=name.strip_prefix(r"\\.\pipe\Nyades.Pulse.Forearm.v3.Offline."){
            if id.len()==32 && id.bytes().all(|n|n.is_ascii_digit() || matches!(n,b'a'..=b'f')) {
                return Self::open_named_local(name);
            }
            return None;
        }
        if cfg!(forearm_sender_lab){return None;}
        let suffix=name.strip_prefix(r"\\.\pipe\Nyades.Pulse.Forearm.v3.Local.")?;
        let (owner,id)=suffix.split_once('.')?;
        if owner.parse::<u32>().ok()?!=session_id(std::process::id())? || id.len()!=32 ||
            !id.bytes().all(|n|n.is_ascii_digit() || matches!(n,b'a'..=b'f')){return None;}
        Self::open_named_local(name)
    }
    fn open_named_local(name: &str) -> Option<Self> {
        let h = owned(unsafe {
            CreateFileW(
                wide(name).as_ptr(),
                PIPE_ACCESS,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_IDENTIFICATION,
                ptr::null_mut(),
            )
        })?;
        if unsafe {
            SetNamedPipeHandleState(h.as_raw_handle(), &MESSAGE_MODE, ptr::null(), ptr::null())
        } == 0
        {
            return None;
        }
        Some(Self(h))
    }
    pub(crate) fn server_pid(&self) -> Option<u32> {
        let mut pid = 0;
        (unsafe { GetNamedPipeServerProcessId(self.0.as_raw_handle(), &raw mut pid) } != 0
            && pid != 0)
            .then_some(pid)
    }
    pub(crate) fn read<const N: usize>(&self, timeout_ms: u32) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        if !self.io(N, timeout_ms, |h, len, out, op| unsafe {
            ReadFile(h, bytes.as_mut_ptr(), len, out, op)
        }) {
            return None;
        }
        Some(bytes)
    }
    pub(crate) fn write(&self, data: &[u8], timeout_ms: u32) -> bool {
        self.io(data.len(), timeout_ms, |h, len, out, op| unsafe {
            WriteFile(h, data.as_ptr(), len, out, op)
        })
    }
    fn io(
        &self,
        len: usize,
        timeout_ms: u32,
        issue: impl FnOnce(Handle, u32, *mut u32, *mut Overlapped) -> i32,
    ) -> bool {
        let Ok(len) = u32::try_from(len) else {
            return false;
        };
        let Some(event) = owned(unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) }) else {
            return false;
        };
        let mut op = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event: event.as_raw_handle(),
        };
        let mut actual = 0;
        let h = self.0.as_raw_handle();
        if issue(h, len, &raw mut actual, &raw mut op) != 0 {
            return actual == len;
        }
        if unsafe { GetLastError() } != IO_PENDING {
            return false;
        }
        if unsafe { WaitForSingleObject(event.as_raw_handle(), timeout_ms) } != WAIT_OBJECT_0 {
            // The buffers and OVERLAPPED live until the driver acknowledges cancellation.
            unsafe {
                CancelIoEx(h, &raw mut op);
                GetOverlappedResult(h, &raw mut op, &raw mut actual, 1);
            }
            return false;
        }
        // SAFETY: the specified OVERLAPPED has its own event and waits completed.
        (unsafe { GetOverlappedResult(h, &raw mut op, &raw mut actual, 0) } != 0) && actual == len
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_qpc_mapping_matches_consumer() {
        assert_eq!(ns(100_000_001, 10_000_000), Some(10_000_000_100));
        assert_eq!(ns(3, 3), Some(1_000_000_000));
        assert_eq!(ns(2, 3), Some(666_666_666));
        assert_eq!(ns(1, 1_000_000_000), Some(1));
        assert_eq!(ns(u64::MAX, 1_000_000_000), Some(u64::MAX));
        assert_eq!(ns(u64::MAX, 1), None);
        assert_eq!(ns(1, 0), None);
        assert_eq!(ns(1, 1_000_000_001), None);
        assert!(Qpc::get().and_then(Qpc::now).is_some());
    }
    #[test]
    fn no_alternate_pipe_names() {
        assert!(Pipe::open(r"\\remote\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.1").is_none());
        assert!(Pipe::open(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.bad\suffix").is_none());
        assert_eq!(
            prod_pipe(88),
            r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.88"
        );
    }
}
