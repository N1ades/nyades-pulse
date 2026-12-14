//! QA process-identity guard. This is not a trusted production enrollment.
use super::windows::{Pipe, session_id};
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
type Handle = *mut c_void;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_TIMEOUT: u32 = 258;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
}

pub(super) struct FixturePeer {
    pid: u32,
    process: OwnedHandle,
}
impl FixturePeer {
    pub(super) fn claim(pid: u32) -> Option<Self> {
        let own = session_id(std::process::id())?;
        if session_id(pid) != Some(own) {
            return None;
        }
        let h = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if h.is_null() || h == (-1isize) as Handle {
            return None;
        }
        // OpenProcess returns a new non-inheritable handle. Keep it until the
        // pipe closes so an exited/recycled PID cannot pass a revalidation.
        let process = unsafe { OwnedHandle::from_raw_handle(h) };
        Some(Self { pid, process })
    }
    pub(super) fn valid(&self, pipe: &Pipe) -> bool {
        pipe.server_pid() == Some(self.pid)
            && unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } == WAIT_TIMEOUT
    }
}
