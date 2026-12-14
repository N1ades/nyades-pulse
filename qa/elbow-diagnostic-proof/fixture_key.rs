use std::ffi::c_void;
use std::io::Read;
use std::ptr;

type BHandle = *mut c_void;
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        out: *mut BHandle,
        algorithm: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: BHandle, flags: u32) -> i32;
    fn BCryptImportKeyPair(
        algorithm: BHandle,
        import_key: BHandle,
        kind: *const u16,
        out: *mut BHandle,
        data: *const u8,
        len: u32,
        flags: u32,
    ) -> i32;
    fn BCryptDestroyKey(key: BHandle) -> i32;
    fn BCryptSignHash(
        key: BHandle,
        padding: *const c_void,
        digest: *const u8,
        digest_len: u32,
        output: *mut u8,
        len: u32,
        written: *mut u32,
        flags: u32,
    ) -> i32;
}
struct Temp([u8; 104]);
impl Drop for Temp {
    fn drop(&mut self) {
        for b in &mut self.0 {
            unsafe {
                ptr::write_volatile(b, 0);
            }
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub(super) struct Ephemeral {
    algorithm: BHandle,
    key: BHandle,
}
impl Drop for Ephemeral {
    fn drop(&mut self) {
        unsafe {
            if !self.key.is_null() {
                BCryptDestroyKey(self.key);
            }
            BCryptCloseAlgorithmProvider(self.algorithm, 0);
        }
    }
}
impl Ephemeral {
    pub(super) fn import(mut input: impl Read) -> Option<Self> {
        let mut b = Temp([0; 104]);
        input.read_exact(&mut b.0).ok()?;
        // The parent closes the inherited anonymous stdin writer on handing
        // over these exact bytes; no file/argument or key-store provisioning.
        if input.read(&mut [0]).ok()? != 0 || b.0[..8] != *b"ECS2\x20\x00\x00\x00" {
            return None;
        }
        let mut h = ptr::null_mut();
        if unsafe {
            BCryptOpenAlgorithmProvider(&raw mut h, wide("ECDSA_P256").as_ptr(), ptr::null(), 0)
        } < 0
            || h.is_null()
        {
            return None;
        }
        let mut out = Self {
            algorithm: h,
            key: ptr::null_mut(),
        };
        if unsafe {
            BCryptImportKeyPair(
                h,
                ptr::null_mut(),
                wide("ECCPRIVATEBLOB").as_ptr(),
                &raw mut out.key,
                b.0.as_ptr(),
                104,
                0,
            )
        } < 0
            || out.key.is_null()
        {
            return None;
        }
        Some(out)
    }
    pub(super) fn sign<const N: usize>(&self, bytes: &[u8; N]) -> Option<[u8; 64]> {
        if !matches!(N, 80 | 256) {
            return None;
        }
        let hash = crate::crypto::sha256(bytes).ok()?;
        let mut sig = [0; 64];
        let mut written = 0;
        if unsafe {
            BCryptSignHash(
                self.key,
                ptr::null(),
                hash.as_ptr(),
                32,
                sig.as_mut_ptr(),
                64,
                &raw mut written,
                0,
            )
        } < 0
            || written != 64
        {
            return None;
        }
        Some(sig)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_import_rejects_any_extra_data_and_any_non_p256() {
        assert!(Ephemeral::import(&[0u8; 104][..]).is_none());
        let mut b = [0u8; 105];
        b[..8].copy_from_slice(b"ECS2\x20\x00\x00\x00");
        assert!(Ephemeral::import(&b[..]).is_none());
        assert!(Ephemeral::import(&b[..103]).is_none());
    }
}
