//! Verified portable GitHub Release auto-updater for Nyades Pulse.
//!
//! Checks the latest published stable GitHub Release, verifies the exact
//! Windows x64 executable against the GitHub-provided SHA-256 digest and PE
//! header, and delegates atomic replacement + rollback to a staged helper.

use serde::Deserialize;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::Duration;

#[cfg(not(feature = "study"))]
pub mod install;
#[cfg(not(feature = "study"))]
pub mod policy;
#[cfg(not(feature = "study"))]
mod winhttp;

pub const REPO_WEB: &str = "https://github.com/N1ades/nyades-pulse";
pub const RELEASES_WEB: &str = "https://github.com/N1ades/nyades-pulse/releases";
pub const API_PATH: &str = "/repos/N1ades/nyades-pulse/releases/latest";
pub const ASSET: &str = "Nyades-Pulse-Windows-x64.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_EXE: u64 = 80 * 1024 * 1024;
const MIN_EXE: u64 = 1024 * 1024;

type R<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub tag: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Offer),
    Installing {
        version: String,
        detail: String,
    },
    Restarting {
        version: String,
    },
    Error {
        message: String,
        offer: Option<Offer>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub seq: u64,
    pub status: Status,
}

impl Snapshot {
    pub fn available(&self) -> Option<&Offer> {
        match &self.status {
            Status::Available(offer) => Some(offer),
            Status::Error { offer, .. } => offer.as_ref(),
            _ => None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.status,
            Status::Checking | Status::Installing { .. } | Status::Restarting { .. }
        )
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

pub fn version(s: &str) -> R<[u32; 3]> {
    let mut parts = s.split('.');
    let mut out = [0u32; 3];
    for slot in &mut out {
        let Some(p) = parts.next() else {
            return Err("Only stable three-part versions are supported".into());
        };
        if p.is_empty()
            || p.len() > 6
            || (p.len() > 1 && p.starts_with('0'))
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("Invalid release version".into());
        }
        *slot = p.parse().map_err(|_| "Invalid release version")?;
    }
    if parts.next().is_some() {
        return Err("Only stable three-part versions are supported".into());
    }
    Ok(out)
}

pub fn parse_release(raw: &[u8], current: &str) -> R<Option<Offer>> {
    let r: Release =
        serde_json::from_slice(raw).map_err(|_| "Invalid GitHub release metadata")?;
    if r.draft
        || r.prerelease
        || r.published_at.as_deref().unwrap_or("").is_empty()
    {
        return Err("Only a published stable release may update Nyades Pulse".into());
    }
    let v = r
        .tag_name
        .strip_prefix('v')
        .ok_or("Expected vX.Y.Z release tag")?;
    let order = version(v)?;
    if r.html_url != format!("{REPO_WEB}/releases/tag/{}", r.tag_name) {
        return Err("Release origin does not match the Nyades Pulse repository".into());
    }
    if order <= version(current)? {
        return Ok(None);
    }
    let mut matches = r.assets.iter().filter(|a| a.name == ASSET);
    let Some(a) = matches.next() else {
        return Err("Official Windows x64 executable asset is missing from this release".into());
    };
    if matches.next().is_some() {
        return Err("Official Windows x64 executable asset is duplicated".into());
    }
    if a.state != "uploaded"
        || a.size < MIN_EXE
        || a.size > MAX_EXE
        || a.browser_download_url
            != format!("{REPO_WEB}/releases/download/{}/{ASSET}", r.tag_name)
    {
        return Err("Invalid Nyades Pulse Windows release asset".into());
    }
    let digest = a
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("GitHub SHA-256 digest is required for automatic updates")?;
    Ok(Some(Offer {
        version: v.into(),
        tag: r.tag_name,
        size: a.size,
        sha256: digest.to_ascii_lowercase(),
    }))
}

pub fn redirect_target(url: &str) -> R<(&str, &str)> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("Only HTTPS asset redirects are permitted")?;
    let (host, path) = rest.split_once('/').ok_or("Missing redirect path")?;
    if !matches!(
        host,
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    ) || path.is_empty()
        || path.len() > 16384
        || path.contains(['#', '\\', '\r', '\n', '\0'])
        || path.starts_with('/')
    {
        return Err("Unexpected asset redirect origin or path".into());
    }
    let full_path = rest
        .get(host.len()..)
        .ok_or("Missing redirect path")?;
    Ok((host, full_path))
}

pub fn sha256_hex(data: &[u8]) -> R<String> {
    let digest = crate::crypto::sha256(data)?;
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

pub fn verify_payload(offer: &Offer, bytes: &[u8]) -> R<()> {
    if bytes.len() as u64 != offer.size || sha256_hex(bytes)? != offer.sha256 {
        return Err("Downloaded asset size or SHA-256 mismatch".into());
    }
    if bytes.len() < 0x40 || bytes.get(..2) != Some(b"MZ") {
        return Err("Asset is not a Windows executable".into());
    }
    let pe_off_bytes: [u8; 4] = bytes
        .get(0x3c..0x40)
        .and_then(|s| s.try_into().ok())
        .ok_or("Asset is not a Windows executable")?;
    let pe = u32::from_le_bytes(pe_off_bytes) as usize;
    let sig = bytes.get(pe..pe.saturating_add(4));
    let machine = bytes
        .get(pe.saturating_add(4)..pe.saturating_add(6))
        .and_then(|s| s.try_into().ok())
        .map(u16::from_le_bytes);
    if sig != Some(b"PE\0\0") || machine != Some(0x8664) {
        return Err("Asset is not a Windows x64 executable".into());
    }
    Ok(())
}

#[cfg(not(feature = "study"))]
pub fn latest() -> R<Option<Offer>> {
    match winhttp::metadata()? {
        Some(bytes) => parse_release(&bytes, VERSION),
        None => Ok(None),
    }
}

#[cfg(not(feature = "study"))]
pub fn download(expected: &str) -> R<(Offer, Vec<u8>)> {
    let offer = latest()?.ok_or("No newer stable Nyades Pulse release")?;
    if offer.version != expected {
        return Err("Available version changed; check again before installing".into());
    }
    let bytes = winhttp::asset(&offer.tag, offer.size)?;
    verify_payload(&offer, &bytes)?;
    Ok((offer, bytes))
}

struct Inner {
    seq: u64,
    status: Status,
    in_flight: bool,
    stop: bool,
}

pub struct Service {
    inner: Mutex<Inner>,
    stop_cv: Condvar,
    restart_ready: AtomicBool,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Service {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
        let svc = Arc::new(Self {
            inner: Mutex::new(Inner {
                seq: 0,
                status: Status::Idle,
                in_flight: false,
                stop: false,
            }),
            stop_cv: Condvar::new(),
            restart_ready: AtomicBool::new(false),
            wake,
        });
        #[cfg(not(feature = "study"))]
        {
            let bg = Arc::clone(&svc);
            let _ = thread::Builder::new()
                .name("pulse-updater".into())
                .spawn(move || bg.schedule_loop());
        }
        svc
    }

    pub fn snapshot(&self) -> Snapshot {
        match self.inner.lock() {
            Ok(g) => Snapshot {
                seq: g.seq,
                status: g.status.clone(),
            },
            Err(_) => Snapshot::default(),
        }
    }

    pub fn is_restart_ready(&self) -> bool {
        self.restart_ready.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.stop = true;
            self.stop_cv.notify_all();
        }
    }

    fn set_status(&self, status: Status, finish: bool) {
        if let Ok(mut g) = self.inner.lock() {
            g.seq = g.seq.saturating_add(1);
            g.status = status;
            if finish {
                g.in_flight = false;
            }
        }
        (self.wake)();
    }

    fn try_begin(&self, status: Status) -> bool {
        let started = if let Ok(mut g) = self.inner.lock() {
            if g.in_flight || g.stop {
                false
            } else {
                g.in_flight = true;
                g.seq = g.seq.saturating_add(1);
                g.status = status;
                true
            }
        } else {
            false
        };
        if started {
            (self.wake)();
        }
        started
    }

    pub fn check_now(self: &Arc<Self>) {
        #[cfg(feature = "study")]
        {
            self.set_status(Status::UpToDate, true);
        }
        #[cfg(not(feature = "study"))]
        {
            if !self.try_begin(Status::Checking) {
                return;
            }
            let svc = Arc::clone(self);
            if thread::Builder::new()
                .name("pulse-update-check".into())
                .spawn(move || svc.run_check(true))
                .is_err()
            {
                self.set_status(
                    Status::Error {
                        message: "Could not start update check thread.".into(),
                        offer: None,
                    },
                    true,
                );
            }
        }
    }

    pub fn install(self: &Arc<Self>, expected_version: String) {
        #[cfg(feature = "study")]
        {
            let _ = expected_version;
            self.set_status(
                Status::Error {
                    message: "Simulation only · updates stay disabled in preview mode.".into(),
                    offer: None,
                },
                true,
            );
        }
        #[cfg(not(feature = "study"))]
        {
            let prev_offer = self.snapshot().available().cloned();
            if !self.try_begin(Status::Installing {
                version: expected_version.clone(),
                detail: "Downloading and verifying SHA-256…".into(),
            }) {
                return;
            }
            let svc = Arc::clone(self);
            let worker_offer = prev_offer.clone();
            if thread::Builder::new()
                .name("pulse-update-install".into())
                .spawn(move || {
                    let prepared = match install::prepare(&expected_version) {
                        Ok(p) => p,
                        Err(message) => {
                            svc.set_status(
                                Status::Error {
                                    message,
                                    offer: worker_offer,
                                },
                                true,
                            );
                            return;
                        }
                    };
                    svc.set_status(
                        Status::Installing {
                            version: expected_version.clone(),
                            detail: "Starting verified update helper…".into(),
                        },
                        false,
                    );
                    match install::launch(prepared) {
                        Ok(()) => {
                            svc.restart_ready.store(true, Ordering::Release);
                            svc.set_status(
                                Status::Restarting {
                                    version: expected_version,
                                },
                                false,
                            );
                        }
                        Err(message) => {
                            svc.set_status(
                                Status::Error {
                                    message,
                                    offer: worker_offer,
                                },
                                true,
                            );
                        }
                    }
                })
                .is_err()
            {
                self.set_status(
                    Status::Error {
                        message: "Could not start update installer thread.".into(),
                        offer: prev_offer,
                    },
                    true,
                );
            }
        }
    }

    #[cfg(not(feature = "study"))]
    fn wait_interruptible(&self, delay: Duration) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        let deadline = std::time::Instant::now() + delay;
        while !g.stop {
            let Some(rem) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return true;
            };
            if rem.is_zero() {
                return true;
            }
            match self.stop_cv.wait_timeout(g, rem) {
                Ok((guard, _)) => g = guard,
                Err(_) => return false,
            }
        }
        false
    }

    #[cfg(not(feature = "study"))]
    fn schedule_loop(self: &Arc<Self>) {
        if !self.wait_interruptible(Duration::from_secs(4)) {
            return;
        }
        loop {
            if self.try_begin(Status::Checking) {
                self.run_check(false);
            }
            if !self.wait_interruptible(Duration::from_secs(4 * 60 * 60)) {
                return;
            }
        }
    }

    #[cfg(not(feature = "study"))]
    fn run_check(&self, show_errors: bool) {
        match latest() {
            Ok(Some(offer)) => self.set_status(Status::Available(offer), true),
            Ok(None) => self.set_status(Status::UpToDate, true),
            Err(message) => {
                if show_errors {
                    self.set_status(
                        Status::Error {
                            message,
                            offer: None,
                        },
                        true,
                    );
                } else {
                    self.set_status(Status::Idle, true);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, digest: Option<&str>) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "published_at": "2026-12-16T00:00:00Z",
            "html_url": format!("{REPO_WEB}/releases/tag/{tag}"),
            "assets": [{
                "name": ASSET,
                "state": "uploaded",
                "size": 1_048_576,
                "digest": digest,
                "browser_download_url": format!("{REPO_WEB}/releases/download/{tag}/{ASSET}")
            }]
        }))
        .unwrap_or_default()
    }

    #[test]
    fn stable_newer_only() {
        let d = format!("sha256:{}", "a".repeat(64));
        let parsed = parse_release(&release("v0.4.1", Some(&d)), "0.4.0");
        assert!(matches!(parsed, Ok(Some(_))));
        if let Ok(Some(o)) = parsed {
            assert_eq!(o.version, "0.4.1");
            assert_eq!(o.sha256, "a".repeat(64));
        }
        assert!(matches!(
            parse_release(&release("v0.4.0", Some(&d)), "0.4.0"),
            Ok(None)
        ));
        assert!(matches!(
            parse_release(&release("v0.3.9", Some(&d)), "0.4.0"),
            Ok(None)
        ));
        assert!(parse_release(&release("v0.4.1-rc.1", Some(&d)), "0.4.0").is_err());
    }

    #[test]
    fn rejects_wrong_asset_origin_and_missing_digest() {
        assert!(parse_release(&release("v0.4.1", None), "0.4.0").is_err());
        let d = format!("sha256:{}", "a".repeat(64));
        let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&release("v0.4.1", Some(&d)))
        else {
            assert!(false, "fixture json must parse");
            return;
        };
        v["assets"][0]["browser_download_url"] = json!("https://example.invalid/app.exe");
        let bad_url = serde_json::to_vec(&v).unwrap_or_default();
        assert!(parse_release(&bad_url, "0.4.0").is_err());
        v["draft"] = json!(true);
        let bad_draft = serde_json::to_vec(&v).unwrap_or_default();
        assert!(parse_release(&bad_draft, "0.4.0").is_err());
    }

    #[test]
    fn redirects_are_fixed_https_origin() {
        assert!(redirect_target(
            "https://release-assets.githubusercontent.com/github-production-release-asset/a?x=1"
        )
        .is_ok());
        assert!(redirect_target("https://objects.githubusercontent.com/asset/1").is_ok());
        for bad in [
            "http://release-assets.githubusercontent.com/x",
            "https://example.invalid/x",
            "https://release-assets.githubusercontent.com.evil/x",
            "https://release-assets.githubusercontent.com@evil/x",
            "https://release-assets.githubusercontent.com:8443/x",
            "https://release-assets.githubusercontent.com/x#y",
            "https://release-assets.githubusercontent.com//x",
        ] {
            assert!(redirect_target(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn verifies_size_digest_and_x64() {
        let mut b = vec![0u8; 1024];
        b[0] = b'M';
        b[1] = b'Z';
        let pe = 128u32.to_le_bytes();
        b[0x3c..0x40].copy_from_slice(&pe);
        b[128..132].copy_from_slice(b"PE\0\0");
        b[132..134].copy_from_slice(&0x8664u16.to_le_bytes());
        let Ok(digest) = sha256_hex(&b) else {
            assert!(false, "sha256 must succeed");
            return;
        };
        let mut o = Offer {
            version: "0.4.1".into(),
            tag: "v0.4.1".into(),
            size: b.len() as u64,
            sha256: digest,
        };
        assert!(verify_payload(&o, &b).is_ok());
        o.size += 1;
        assert!(verify_payload(&o, &b).is_err());
        o.size -= 1;
        b[132] = 0;
        if let Ok(d2) = sha256_hex(&b) {
            o.sha256 = d2;
        }
        assert!(verify_payload(&o, &b).is_err());
    }
}
