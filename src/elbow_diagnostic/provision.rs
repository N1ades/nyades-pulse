//! Explicit-provisioning validation. This binary can read and use an
//! existing non-exportable user key; it cannot create, import or enroll one.
use serde::Deserialize;
use std::ffi::{OsString, c_void};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::{
    ffi::OsStringExt,
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr;

const SILENT: u32 = 0x40;
const PE_LIMIT: u64 = 64 * 1024 * 1024;
const POLICY_LIMIT: u64 = 4096;
const KEY_LABEL: &str = "Nyades Pulse Elbow Diagnostic v1";
const WAIT_TIMEOUT: u32 = 258;
type Process = *mut c_void;
#[link(name = "ncrypt")]
unsafe extern "system" {
    fn NCryptOpenStorageProvider(out: *mut usize, name: *const u16, flags: u32) -> i32;
    fn NCryptOpenKey(
        provider: usize,
        out: *mut usize,
        key_name: *const u16,
        legacy: u32,
        flags: u32,
    ) -> i32;
    fn NCryptFreeObject(h: usize) -> i32;
    fn NCryptGetProperty(
        h: usize,
        prop: *const u16,
        out: *mut u8,
        len: u32,
        result: *mut u32,
        flags: u32,
    ) -> i32;
    fn NCryptExportKey(
        h: usize,
        protect: usize,
        kind: *const u16,
        params: *const c_void,
        out: *mut u8,
        len: u32,
        result: *mut u32,
        flags: u32,
    ) -> i32;
    fn NCryptVerifySignature(
        h: usize,
        params: *const c_void,
        hash: *const u8,
        hash_len: u32,
        sig: *const u8,
        sig_len: u32,
        flags: u32,
    ) -> i32;
    fn NCryptSignHash(
        h: usize,
        params: *const c_void,
        hash: *const u8,
        hash_len: u32,
        sig: *mut u8,
        sig_len: u32,
        result: *mut u32,
        flags: u32,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Process;
    fn QueryFullProcessImageNameW(
        process: Process,
        flags: u32,
        out: *mut u16,
        len: *mut u32,
    ) -> i32;
    fn WaitForSingleObject(h: Process, ms: u32) -> u32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn sha(bytes: &[u8]) -> Option<[u8; 32]> {
    crate::crypto::sha256(bytes).ok()
}

struct Object(usize);
impl Drop for Object {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                NCryptFreeObject(self.0);
            }
        }
    }
}
pub(super) struct Signer {
    key: Object,
    _provider: Object,
}
impl Signer {
    fn open() -> Option<Self> {
        let mut provider = Object(0);
        if unsafe {
            NCryptOpenStorageProvider(
                &raw mut provider.0,
                wide("Microsoft Software Key Storage Provider").as_ptr(),
                0,
            )
        } != 0
            || provider.0 == 0
        {
            return None;
        }
        let mut key = Object(0);
        if unsafe {
            NCryptOpenKey(
                provider.0,
                &raw mut key.0,
                wide(KEY_LABEL).as_ptr(),
                0,
                SILENT,
            )
        } != 0
            || key.0 == 0
        {
            return None;
        }
        let mut export_flags = [0xff; 4];
        let mut len = 0;
        if unsafe {
            NCryptGetProperty(
                key.0,
                wide("Export Policy").as_ptr(),
                export_flags.as_mut_ptr(),
                4,
                &raw mut len,
                SILENT,
            )
        } != 0
            || len != 4
            || export_flags != [0; 4]
        {
            return None;
        }
        Some(Self {
            key,
            _provider: provider,
        })
    }
    fn public_fingerprint(&self) -> Option<[u8; 32]> {
        let mut blob = [0; 72];
        let mut len = 0;
        if unsafe {
            NCryptExportKey(
                self.key.0,
                0,
                wide("ECCPUBLICBLOB").as_ptr(),
                ptr::null(),
                blob.as_mut_ptr(),
                72,
                &raw mut len,
                SILENT,
            )
        } != 0
            || len != 72
            || blob[..8] != *b"ECS1\x20\x00\x00\x00"
        {
            return None;
        }
        sha(&blob)
    }
    fn verify(&self, digest: [u8; 32], sig: &[u8; 64]) -> bool {
        unsafe {
            NCryptVerifySignature(
                self.key.0,
                ptr::null(),
                digest.as_ptr(),
                32,
                sig.as_ptr(),
                64,
                SILENT,
            ) == 0
        }
    }
    pub(super) fn sign(&self, data: &[u8; 80]) -> Option<[u8; 64]> {
        let hash = sha(data)?;
        let mut sig = [0; 64];
        let mut len = 0;
        if unsafe {
            NCryptSignHash(
                self.key.0,
                ptr::null(),
                hash.as_ptr(),
                32,
                sig.as_mut_ptr(),
                64,
                &raw mut len,
                SILENT,
            )
        } != 0
            || len != 64
        {
            return None;
        }
        Some(sig)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyFile {
    version: u32,
    server_image: String,
    server_sha256: String,
    producer_public_sha256: String,
    signature: String,
}
pub(super) struct Policy {
    path: PathBuf,
    sha: [u8; 32],
    key: [u8; 32],
    sig: [u8; 64],
}
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    fn b(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0; N];
    for (dst, part) in out.iter_mut().zip(s.as_bytes().chunks_exact(2)) {
        *dst = b(part[0])?.checked_mul(16)? + b(part[1])?;
    }
    Some(out)
}
fn local_path(p: &Path) -> bool {
    p.is_absolute()
        && matches!(p.components().next(),Some(Component::Prefix(x)) if matches!(x.kind(),Prefix::Disk(_)))
        && !p
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
}
fn parse(bytes: &[u8]) -> Option<Policy> {
    if bytes.len() as u64 > POLICY_LIMIT {
        return None;
    }
    let p: PolicyFile = serde_json::from_slice(bytes).ok()?;
    let image = PathBuf::from(&p.server_image);
    if p.version != 1
        || !local_path(&image)
        || p.server_image.contains('\0')
        || !image
            .file_name()?
            .to_str()?
            .eq_ignore_ascii_case("vrserver.exe")
    {
        return None;
    }
    let policy = Policy {
        path: image,
        sha: unhex(&p.server_sha256)?,
        key: unhex(&p.producer_public_sha256)?,
        sig: unhex(&p.signature)?,
    };
    if policy.sha == [0; 32] || policy.key == [0; 32] || policy.sig == [0; 64] {
        return None;
    }
    Some(policy)
}
fn read_limited(file: &File, limit: u64) -> Option<Vec<u8>> {
    let m = file.metadata().ok()?;
    if !m.is_file() || m.len() > limit {
        return None;
    }
    let mut data = vec![];
    file.take(limit + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= limit).then_some(data)
}
impl Policy {
    fn digest(&self) -> Option<[u8; 32]> {
        let path = self.path.to_str()?.as_bytes();
        let size = u32::try_from(path.len()).ok()?.to_le_bytes();
        let msg = [
            b"NYADES.PULSE.ELBOW.POLICY.V1\x00".as_slice(),
            &size,
            path,
            &self.sha,
            &self.key,
        ]
        .concat();
        sha(&msg)
    }
    pub(super) fn approved() -> Option<(Self, Signer)> {
        let home = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        if !local_path(&home) {
            return None;
        }
        let policy = home
            .join("NyadesPulse")
            .join("ElbowTransport")
            .join("producer-v1.json");
        let file = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(policy)
            .ok()?;
        let p = parse(&read_limited(&file, POLICY_LIMIT)?)?;
        let signer = Signer::open()?;
        if signer.public_fingerprint()? != p.key || !signer.verify(p.digest()?, &p.sig) {
            return None;
        }
        Some((p, signer))
    }
    pub(super) fn verify_peer(&self, pipe: &super::windows::Pipe, session: u32) -> Option<Peer> {
        let pid = pipe.server_pid()?;
        if super::windows::session_id(pid) != Some(session) {
            return None;
        }
        let raw = unsafe { OpenProcess(0x0010_1000, 0, pid) }; // SYNCHRONIZE | QUERY_LIMITED_INFORMATION
        if raw.is_null() {
            return None;
        }
        let process = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut image = vec![0u16; 32768];
        let mut len = u32::try_from(image.len()).ok()?;
        if unsafe { QueryFullProcessImageNameW(raw, 0, image.as_mut_ptr(), &raw mut len) } == 0 {
            return None;
        }
        let actual = PathBuf::from(OsString::from_wide(
            image.get(..usize::try_from(len).ok()?)?,
        ));
        if !local_path(&actual) || actual.as_os_str() != self.path.as_os_str() {
            return None;
        }
        let image = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&actual)
            .ok()?;
        if sha(&read_limited(&image, PE_LIMIT)?)? != self.sha {
            return None;
        }
        let peer = Peer {
            pid,
            process,
            _image: image,
        };
        peer.valid(pipe).then_some(peer)
    }
}
pub(super) struct Peer {
    pid: u32,
    process: OwnedHandle,
    _image: File,
}
impl Peer {
    pub(super) fn valid(&self, pipe: &super::windows::Pipe) -> bool {
        pipe.server_pid() == Some(self.pid)
            && unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } == WAIT_TIMEOUT
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "ncrypt")]
    unsafe extern "system" {
        fn NCryptCreatePersistedKey(
            provider: usize,
            out: *mut usize,
            alg: *const u16,
            name: *const u16,
            legacy: u32,
            flags: u32,
        ) -> i32;
        fn NCryptFinalizeKey(key: usize, flags: u32) -> i32;
    }
    fn ephemeral() -> Signer {
        let mut provider = Object(0);
        let mut key = Object(0);
        // A NULL name makes this an ephemeral object, not a KSP store entry.
        assert_eq!(
            unsafe {
                NCryptOpenStorageProvider(
                    &raw mut provider.0,
                    wide("Microsoft Software Key Storage Provider").as_ptr(),
                    0,
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                NCryptCreatePersistedKey(
                    provider.0,
                    &raw mut key.0,
                    wide("ECDSA_P256").as_ptr(),
                    ptr::null(),
                    0,
                    0,
                )
            },
            0
        );
        assert_eq!(unsafe { NCryptFinalizeKey(key.0, SILENT) }, 0);
        Signer {
            key,
            _provider: provider,
        }
    }
    #[test]
    fn exact_production_signer_with_unnamed_ephemeral_keys() {
        let signer = ephemeral();
        let other = ephemeral();
        let message = [0x35; 80];
        let sig = signer.sign(&message).expect("P-256 signature");
        let digest = sha(&message).expect("SHA256");
        assert_ne!(
            signer.public_fingerprint().expect("public key"),
            other.public_fingerprint().expect("other public key")
        );
        assert!(signer.verify(digest, &sig));
        assert!(!other.verify(digest, &sig));
        assert!(!signer.verify(sha(&[0x34; 80]).expect("different hash"), &sig));
    }
    fn blob(path: &str, hash: String) -> Vec<u8> {
        serde_json::to_vec(
            &serde_json::json!({"version":1,"server_image":path,"server_sha256":hash,
            "producer_public_sha256":"ab".repeat(32),"signature":"aa".repeat(64)}),
        )
        .unwrap()
    }
    #[test]
    fn pin_policy_rejects_all_unprovisioned_or_remote_identity() {
        assert!(
            parse(&blob(
                r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe",
                "01".repeat(32)
            ))
            .is_some()
        );
        assert!(parse(&blob(r"\\server\vrserver.exe", "01".repeat(32))).is_none());
        assert!(parse(&blob(r"C:\Steam\..\vrserver.exe", "01".repeat(32))).is_none());
        assert!(parse(&blob(r"C:\Steam\foo.exe", "01".repeat(32))).is_none());
        assert!(parse(&blob(r"C:\Steam\vrserver.exe", "00".repeat(32))).is_none());
        assert!(parse(&blob(r"C:\Steam\vrserver.exe", "12".repeat(31))).is_none());
        assert!(parse(&[0; 4097]).is_none());
    }
    #[test]
    fn a_changed_pin_or_path_cannot_share_a_policy_digest() {
        let a = parse(&blob(r"C:\Steam\vrserver.exe", "01".repeat(32))).unwrap();
        let b = parse(&blob(r"D:\Steam\vrserver.exe", "01".repeat(32))).unwrap();
        let c = parse(&blob(r"C:\Steam\vrserver.exe", "02".repeat(32))).unwrap();
        assert_ne!(a.digest(), b.digest());
        assert_ne!(a.digest(), c.digest());
    }
}
