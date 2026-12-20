//! Automatic 1-click portable FFmpeg discovery and installer for Screen Studio video/GIF transcoding.
//!
//! Resolves `ffmpeg.exe` from `%LOCALAPPDATA%\NyadesPulse\tools\ffmpeg.exe` first, then `PATH`.
//! When missing, downloads an official Windows x64 portable FFmpeg zip over HTTPS (strict host
//! allowlist, manual redirect verification), extracts `bin/ffmpeg.exe` in pure Rust via
//! `miniz_oxide`, verifies the PE header, and installs atomically without modifying system `PATH`.

#[cfg(not(feature = "study"))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfmpegStatus {
    Ready,
    Missing,
    Installing(String),
    Failed(String),
}

// 0 = unchecked, 1 = missing, 2 = ready, 3 = installing
static STATE: AtomicU8 = AtomicU8::new(0);
static DETAIL: Mutex<String> = Mutex::new(String::new());

const STATE_UNCHECKED: u8 = 0;
const STATE_MISSING: u8 = 1;
const STATE_READY: u8 = 2;
const STATE_INSTALLING: u8 = 3;

#[cfg(not(feature = "study"))]
const FFMPEG_URLS: [&str; 2] = [
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
];

#[cfg(not(feature = "study"))]
const MAX_ZIP_BYTES: u64 = 240 * 1024 * 1024;
const MAX_BIN_BYTES: usize = 200 * 1024 * 1024;

#[cfg(not(feature = "study"))]
pub fn managed_ffmpeg_path() -> Option<PathBuf> {
    crate::config::data_dir()
        .ok()
        .map(|d| d.join("tools").join("ffmpeg.exe"))
}

#[cfg(feature = "study")]
pub fn managed_ffmpeg_path() -> Option<PathBuf> {
    None
}

fn find_in_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join("ffmpeg.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Returns the best `ffmpeg` executable path (`%LOCALAPPDATA%\NyadesPulse\tools\ffmpeg.exe` first,
/// then `PATH`, falling back to `"ffmpeg"`).
pub fn resolve_ffmpeg_bin() -> PathBuf {
    if let Some(managed) = managed_ffmpeg_path()
        && managed.is_file()
    {
        return managed;
    }
    if let Some(found) = find_in_path() {
        return found;
    }
    PathBuf::from("ffmpeg")
}

fn probe_available() -> bool {
    #[cfg(feature = "study")]
    {
        true
    }
    #[cfg(not(feature = "study"))]
    {
        if let Some(managed) = managed_ffmpeg_path()
            && managed.is_file()
        {
            return true;
        }
        find_in_path().is_some()
    }
}

pub fn refresh_status() -> bool {
    let ok = probe_available();
    if STATE.load(Ordering::Acquire) != STATE_INSTALLING {
        STATE.store(if ok { STATE_READY } else { STATE_MISSING }, Ordering::Release);
    }
    ok
}

pub fn is_available() -> bool {
    match STATE.load(Ordering::Acquire) {
        STATE_READY => true,
        STATE_UNCHECKED => refresh_status(),
        _ => false,
    }
}

pub fn status() -> FfmpegStatus {
    let s = STATE.load(Ordering::Acquire);
    let s = if s == STATE_UNCHECKED {
        let _ = refresh_status();
        STATE.load(Ordering::Acquire)
    } else {
        s
    };
    match s {
        STATE_READY => FfmpegStatus::Ready,
        STATE_INSTALLING => {
            let msg = DETAIL
                .lock()
                .ok()
                .map(|g| g.clone())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "Downloading FFmpeg…".to_owned());
            FfmpegStatus::Installing(msg)
        }
        _ => {
            let err = DETAIL.lock().ok().map(|g| g.clone()).unwrap_or_default();
            if err.is_empty() {
                FfmpegStatus::Missing
            } else {
                FfmpegStatus::Failed(err)
            }
        }
    }
}

fn set_detail(msg: impl Into<String>) {
    if let Ok(mut g) = DETAIL.lock() {
        *g = msg.into();
    }
}

/// Starts a background download & install of portable FFmpeg into `%LOCALAPPDATA%\NyadesPulse\tools\`.
pub fn start_install() -> bool {
    if is_available() {
        return false;
    }
    let cur = STATE.load(Ordering::Acquire);
    if cur == STATE_INSTALLING {
        return false;
    }
    if STATE
        .compare_exchange(cur, STATE_INSTALLING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    set_detail("Downloading FFmpeg…");

    #[cfg(feature = "study")]
    {
        set_detail("");
        STATE.store(STATE_READY, Ordering::Release);
        true
    }

    #[cfg(not(feature = "study"))]
    {
        let spawned = std::thread::Builder::new()
            .name("ffmpeg-installer".into())
            .spawn(|| match install_blocking() {
                Ok(()) => {
                    set_detail("");
                    STATE.store(STATE_READY, Ordering::Release);
                }
                Err(e) => {
                    set_detail(e);
                    STATE.store(STATE_MISSING, Ordering::Release);
                }
            });
        if spawned.is_err() {
            set_detail("Could not start installer thread.");
            STATE.store(STATE_MISSING, Ordering::Release);
            return false;
        }
        true
    }
}

/// Strict allowlist for FFmpeg HTTPS download and redirect hosts.
pub(crate) fn parse_allowed_https_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "Only HTTPS downloads are allowed".to_owned())?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let host_lc = host.to_ascii_lowercase();
    let allowed = matches!(
        host_lc.as_str(),
        "www.gyan.dev"
            | "gyan.dev"
            | "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    );
    if !allowed {
        return Err(format!("Blocked unexpected download host: {host_lc}"));
    }
    Ok((host_lc, path))
}

/// Pure-Rust ZIP central directory parser that extracts `ffmpeg.exe` (preferring `bin/ffmpeg.exe`)
/// using `miniz_oxide` without spawning PowerShell or external unpackers.
pub(crate) fn extract_ffmpeg_from_zip(zip: &[u8]) -> Result<Vec<u8>, String> {
    // Locate End of Central Directory (EOCD) signature `PK\x05\x06` from the end (max 64 KiB comment).
    if zip.len() < 22 {
        return Err("Downloaded FFmpeg archive is too small.".into());
    }
    let search_start = zip.len().saturating_sub(22 + 65_535);
    let eocd_pos = (search_start..=zip.len() - 22)
        .rev()
        .find(|&i| zip.get(i..i + 4) == Some(b"PK\x05\x06"))
        .ok_or_else(|| "Invalid ZIP archive (missing EOCD).".to_owned())?;

    let read_u16 = |off: usize| -> Result<u16, String> {
        let b: [u8; 2] = zip
            .get(off..off + 2)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| "Truncated ZIP header.".to_owned())?;
        Ok(u16::from_le_bytes(b))
    };
    let read_u32 = |off: usize| -> Result<u32, String> {
        let b: [u8; 4] = zip
            .get(off..off + 4)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| "Truncated ZIP header.".to_owned())?;
        Ok(u32::from_le_bytes(b))
    };

    let cd_size = read_u32(eocd_pos + 12)? as usize;
    let cd_offset = read_u32(eocd_pos + 16)? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&e| e <= zip.len())
        .ok_or_else(|| "Invalid ZIP central directory bounds.".to_owned())?;

    let mut pos = cd_offset;
    let mut best: Option<(u16, usize, usize, usize)> = None; // (method, local_off, comp_size, uncomp_size)
    while pos + 46 <= cd_end {
        if zip.get(pos..pos + 4) != Some(b"PK\x01\x02") {
            break;
        }
        let method = read_u16(pos + 10)?;
        let comp_size = read_u32(pos + 20)? as usize;
        let uncomp_size = read_u32(pos + 24)? as usize;
        let name_len = read_u16(pos + 28)? as usize;
        let extra_len = read_u16(pos + 30)? as usize;
        let comment_len = read_u16(pos + 32)? as usize;
        let local_off = read_u32(pos + 42)? as usize;

        let name_bytes = zip
            .get(pos + 46..pos + 46 + name_len)
            .ok_or_else(|| "Truncated ZIP entry name.".to_owned())?;
        let name = String::from_utf8_lossy(name_bytes).to_ascii_lowercase();
        let is_ffmpeg = name.ends_with("/bin/ffmpeg.exe")
            || name == "bin/ffmpeg.exe"
            || name == "ffmpeg.exe"
            || name.ends_with("/ffmpeg.exe");
        if is_ffmpeg && uncomp_size > 0 && uncomp_size <= MAX_BIN_BYTES {
            best = Some((method, local_off, comp_size, uncomp_size));
            if name.ends_with("/bin/ffmpeg.exe") || name == "bin/ffmpeg.exe" {
                break;
            }
        }
        pos = pos
            .checked_add(46 + name_len + extra_len + comment_len)
            .ok_or_else(|| "Corrupt ZIP central directory.".to_owned())?;
    }

    let (method, local_off, comp_size, uncomp_size) =
        best.ok_or_else(|| "ffmpeg.exe was not found inside the downloaded archive.".to_owned())?;
    if zip.get(local_off..local_off + 4) != Some(b"PK\x03\x04") {
        return Err("Corrupt ZIP local file header for ffmpeg.exe.".into());
    }
    let l_name_len = read_u16(local_off + 26)? as usize;
    let l_extra_len = read_u16(local_off + 28)? as usize;
    let data_start = local_off
        .checked_add(30 + l_name_len + l_extra_len)
        .ok_or_else(|| "Invalid ZIP data offset.".to_owned())?;
    let data_end = data_start
        .checked_add(comp_size)
        .filter(|&e| e <= zip.len())
        .ok_or_else(|| "Truncated ZIP payload for ffmpeg.exe.".to_owned())?;
    let payload = zip
        .get(data_start..data_end)
        .ok_or_else(|| "Truncated ZIP payload.".to_owned())?;

    let raw = match method {
        0 => payload.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(payload, MAX_BIN_BYTES)
            .map_err(|e| format!("Failed to decompress ffmpeg.exe: {e:?}"))?,
        other => return Err(format!("Unsupported ZIP compression method {other}")),
    };
    if raw.len() != uncomp_size {
        return Err("Decompressed ffmpeg.exe size mismatch.".into());
    }
    if raw.get(..2) != Some(b"MZ") {
        return Err("Extracted ffmpeg.exe is not a valid Windows executable.".into());
    }
    Ok(raw)
}

#[cfg(not(feature = "study"))]
fn install_blocking() -> Result<(), String> {
    let dest = managed_ffmpeg_path()
        .ok_or_else(|| "Could not locate local app data folder.".to_owned())?;
    let dir = dest
        .parent()
        .ok_or_else(|| "Invalid tools directory.".to_owned())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Create tools folder: {e}"))?;

    let mut last_err = String::from("Download failed.");
    let mut zip_bytes: Option<Vec<u8>> = None;
    for url in FFMPEG_URLS {
        set_detail("Downloading FFmpeg…");
        match download_https_zip(url) {
            Ok(bytes) => {
                zip_bytes = Some(bytes);
                break;
            }
            Err(e) => {
                last_err = e;
            }
        }
    }
    let zip = zip_bytes.ok_or(last_err)?;
    set_detail("Extracting ffmpeg.exe…");
    let exe_bytes = extract_ffmpeg_from_zip(&zip)?;
    drop(zip);

    set_detail("Finishing install…");
    write_atomic(&dest, &exe_bytes)?;
    Ok(())
}

#[cfg(not(feature = "study"))]
fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = dest.with_extension("exe.tmp");
    let mut f = std::fs::File::create(&tmp).map_err(|e| format!("Write ffmpeg temp: {e}"))?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("Save ffmpeg.exe: {e}"))?;
    drop(f);
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Install ffmpeg.exe: {e}")
    })
}

#[cfg(not(feature = "study"))]
fn download_https_zip(start_url: &str) -> Result<Vec<u8>, String> {
    let mut url = start_url.to_owned();
    for _ in 0..5 {
        let (host, path) = parse_allowed_https_url(&url)?;
        match winhttp_get(&host, &path)? {
            HttpResult::Redirect(next) => {
                url = if next.starts_with('/') {
                    format!("https://{host}{next}")
                } else {
                    next
                };
            }
            HttpResult::Body(bytes) => return Ok(bytes),
        }
    }
    Err("Too many redirects while downloading FFmpeg.".into())
}

#[cfg(not(feature = "study"))]
enum HttpResult {
    Redirect(String),
    Body(Vec<u8>),
}

#[cfg(not(feature = "study"))]
#[allow(clashing_extern_declarations)]
fn winhttp_get(host: &str, path: &str) -> Result<HttpResult, String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_LOCATION: u32 = 33;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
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

    struct Handle(isize);
    impl Drop for Handle {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let agent = wide("NyadesPulse-FFmpegSetup");
    let session = Handle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    });
    if session.0 == 0 {
        return Err("WinHTTP open failed.".into());
    }
    let _ = unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 120_000) };
    let host_w = wide(host);
    let conn = Handle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), 443, 0) });
    if conn.0 == 0 {
        return Err(format!("HTTPS connect to {host} failed."));
    }
    let verb = wide("GET");
    let path_w = wide(path);
    let req = Handle(unsafe {
        WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if req.0 == 0 {
        return Err("HTTPS request init failed.".into());
    }
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    let _ = unsafe {
        WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const policy).cast(),
            4,
        )
    };
    let hdr = wide("Accept: application/octet-stream, */*\r\n");
    if unsafe {
        WinHttpSendRequest(
            req.0,
            hdr.as_ptr(),
            hdr.len().saturating_sub(1) as u32,
            null(),
            0,
            0,
            0,
        )
    } == 0
        || unsafe { WinHttpReceiveResponse(req.0, null_mut()) } == 0
    {
        return Err(format!("HTTPS request to {host} failed."));
    }

    let mut status = 0u32;
    let mut slen = 4u32;
    if unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &raw mut slen,
            null_mut(),
        )
    } == 0
    {
        return Err("Could not read HTTP status.".into());
    }

    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        let mut loc = vec![0u16; 8192];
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
            return Err("Missing redirect location.".into());
        }
        let n = loc.iter().position(|&c| c == 0).unwrap_or(loc.len());
        let next = String::from_utf16(loc.get(..n).unwrap_or(&[]))
            .map_err(|_| "Invalid redirect URL.".to_owned())?;
        return Ok(HttpResult::Redirect(next));
    }

    if status != 200 {
        return Err(format!("FFmpeg server returned HTTP {status}."));
    }

    let mut total_bytes = 0u32;
    let mut clen = 4u32;
    let has_total = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut total_bytes).cast(),
            &raw mut clen,
            null_mut(),
        )
    } != 0
        && total_bytes > 0;

    let mut body = Vec::with_capacity(if has_total {
        (total_bytes as usize).min(64 * 1024 * 1024)
    } else {
        16 * 1024 * 1024
    });
    let mut buf = vec![0u8; 64 * 1024];
    let mut last_pct = u8::MAX;
    loop {
        let mut read = 0u32;
        if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &raw mut read) }
            == 0
        {
            return Err("Network error while downloading FFmpeg.".into());
        }
        if read == 0 {
            break;
        }
        if (body.len() as u64).saturating_add(u64::from(read)) > MAX_ZIP_BYTES {
            return Err("Downloaded FFmpeg archive exceeds size limit.".into());
        }
        if let Some(slice) = buf.get(..read as usize) {
            body.extend_from_slice(slice);
        }
        if has_total {
            let pct = ((body.len() as u64 * 100) / u64::from(total_bytes)).min(100) as u8;
            if pct != last_pct {
                last_pct = pct;
                set_detail(format!("Downloading FFmpeg… {pct}%"));
            }
        } else {
            let mb = body.len() / (1024 * 1024);
            let tag = (mb.min(254)) as u8;
            if tag != last_pct {
                last_pct = tag;
                set_detail(format!("Downloading FFmpeg… {mb} MB"));
            }
        }
    }
    Ok(HttpResult::Body(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data, deflate) in entries {
            let local_off = out.len() as u32;
            let name_bytes = name.as_bytes();
            let (method, payload): (u16, Vec<u8>) = if deflate {
                (8, miniz_oxide::deflate::compress_to_vec(data, 6))
            } else {
                (0, data.to_vec())
            };
            // Local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // crc unused by extractor
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);

            // Central directory header
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        // End of central directory
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn host_allowlist_accepts_official_mirrors_and_rejects_untrusted() {
        assert!(parse_allowed_https_url(
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
        )
        .is_ok());
        assert!(parse_allowed_https_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        )
        .is_ok());
        assert!(parse_allowed_https_url("http://www.gyan.dev/ffmpeg.zip").is_err());
        assert!(parse_allowed_https_url("https://evil.example.com/ffmpeg.zip").is_err());
    }

    #[test]
    fn extract_ffmpeg_from_deflated_zip_validates_mz_header() {
        let fake_exe = b"MZ\x90\x00FAKE_FFMPEG_BINARY_DATA_1234567890";
        let zip = build_synthetic_zip(&[
            ("ffmpeg-9.1/README.txt", b"hello", true),
            ("ffmpeg-9.1/bin/ffmpeg.exe", fake_exe, true),
        ]);
        let extracted = extract_ffmpeg_from_zip(&zip);
        assert_eq!(extracted.as_deref(), Ok(&fake_exe[..]));

        let bad_zip = build_synthetic_zip(&[("ffmpeg-9.1/bin/ffmpeg.exe", b"NOT_PE", false)]);
        assert!(extract_ffmpeg_from_zip(&bad_zip).is_err());
    }
}
