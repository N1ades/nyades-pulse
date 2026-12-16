//! Minimal WinHTTP client for GitHub Release metadata and asset downloads.
//! Automatic redirects are disabled; every redirect host is explicitly verified.

use super::{API_PATH, ASSET, redirect_target};
use std::ffi::c_void;
use std::ptr::{null, null_mut};

type R<T> = Result<T, String>;

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_LOCATION: u32 = 33;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> isize;
    fn WinHttpSetTimeouts(h: isize, resolve: i32, connect: i32, send: i32, recv: i32) -> i32;
    fn WinHttpConnect(session: isize, server: *const u16, port: u16, reserved: u32) -> isize;
    fn WinHttpOpenRequest(
        conn: isize,
        verb: *const u16,
        obj: *const u16,
        ver: *const u16,
        referer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> isize;
    fn WinHttpSetOption(h: isize, opt: u32, buf: *const c_void, len: u32) -> i32;
    fn WinHttpSendRequest(
        req: isize,
        hdrs: *const u16,
        hdr_len: u32,
        opt: *const c_void,
        opt_len: u32,
        total_len: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(req: isize, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        req: isize,
        level: u32,
        name: *const u16,
        buf: *mut c_void,
        buf_len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(req: isize, buf: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: isize) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn os_error(context: &str) -> String {
    format!("{context}: {}", std::io::Error::last_os_error())
}

struct Http(isize);

impl Http {
    fn open(p: isize, context: &str) -> R<Self> {
        if p == 0 {
            Err(os_error(context))
        } else {
            Ok(Self(p))
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

struct Response {
    status: u32,
    location: Option<String>,
    body: Vec<u8>,
}

fn request(host: &str, path: &str, metadata: bool, limit: u64) -> R<Response> {
    let agent = wide("Nyades Pulse updater");
    let h = Http::open(
        unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        },
        "WinHTTP session",
    )?;
    if unsafe { WinHttpSetTimeouts(h.0, 10_000, 10_000, 20_000, 30_000) } == 0 {
        return Err(os_error("WinHTTP timeouts"));
    }
    let host_w = wide(host);
    let c = Http::open(
        unsafe { WinHttpConnect(h.0, host_w.as_ptr(), 443, 0) },
        "HTTPS connection",
    )?;
    let get = wide("GET");
    let path_w = wide(path);
    let req = Http::open(
        unsafe {
            WinHttpOpenRequest(
                c.0,
                get.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "HTTPS request",
    )?;
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    if unsafe {
        WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const policy).cast(),
            4,
        )
    } == 0
    {
        return Err(os_error("Redirect policy"));
    }
    let header = wide(if metadata {
        "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"
    } else {
        "Accept: application/octet-stream\r\n"
    });
    if unsafe {
        WinHttpSendRequest(
            req.0,
            header.as_ptr(),
            (header.len().saturating_sub(1)) as u32,
            null(),
            0,
            0,
            0,
        )
    } == 0
        || unsafe { WinHttpReceiveResponse(req.0, null_mut()) } == 0
    {
        return Err(os_error("GitHub HTTPS response"));
    }
    let mut status = 0u32;
    let mut len = 4u32;
    if unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &raw mut len,
            null_mut(),
        )
    } == 0
    {
        return Err(os_error("HTTP status"));
    }
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        let mut loc = vec![0u16; 16_384];
        let mut bytes = (loc.len() * 2) as u32;
        if unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                loc.as_mut_ptr().cast(),
                &raw mut bytes,
                null_mut(),
            )
        } == 0
        {
            return Err(os_error("Asset redirect"));
        }
        let n = loc.iter().position(|&x| x == 0).unwrap_or(loc.len());
        let slice = loc.get(..n).unwrap_or(&[]);
        return Ok(Response {
            status,
            location: Some(String::from_utf16(slice).map_err(|_| "Invalid redirect")?),
            body: Vec::new(),
        });
    }
    if status != 200 {
        return Ok(Response {
            status,
            location: None,
            body: Vec::new(),
        });
    }
    let mut body = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let mut n = 0u32;
        if unsafe {
            WinHttpReadData(
                req.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &raw mut n,
            )
        } == 0
        {
            return Err(os_error("Downloading release"));
        }
        if n == 0 {
            break;
        }
        if (body.len() as u64).saturating_add(u64::from(n)) > limit {
            return Err("Release response exceeds allowed size".into());
        }
        if let Some(slice) = chunk.get(..n as usize) {
            body.extend_from_slice(slice);
        }
    }
    Ok(Response {
        status,
        location: None,
        body,
    })
}

pub(super) fn metadata() -> R<Option<Vec<u8>>> {
    let r = request("api.github.com", API_PATH, true, 1024 * 1024)?;
    match r.status {
        200 => Ok(Some(r.body)),
        404 => Ok(None),
        code => Err(format!("GitHub releases HTTP {code}")),
    }
}

pub(super) fn asset(tag: &str, size: u64) -> R<Vec<u8>> {
    let path = format!("/N1ades/nyades-pulse/releases/download/{tag}/{ASSET}");
    let mut r = request("github.com", &path, false, size)?;
    for _ in 0..3 {
        if r.status == 200 {
            return Ok(r.body);
        }
        let loc = r
            .location
            .ok_or_else(|| format!("GitHub release asset HTTP {}", r.status))?;
        let (host, next_path) = redirect_target(&loc)?;
        r = request(host, next_path, false, size)?;
    }
    Err("Too many asset redirects".into())
}
