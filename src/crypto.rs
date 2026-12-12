//! Native Windows CNG (`bcrypt.dll`) cryptography for Huawei `LinkLayer` & `HiChain`.
//! Pure NIST SP 800-38D AES-GCM over `bcrypt.dll` AES-ECB supports both 12-byte
//! (`HiChain`) and 16-byte (Huawei `LinkLayer`) nonces.

use std::ffi::c_void;
use std::ptr;

type NtStatus = i32;
type Handle = *mut c_void;

const HMAC_FLAG: u32 = 0x0000_0008;
const SYS_RNG: u32 = 0x0000_0002;
const BLOCK_PAD: u32 = 0x0000_0001;

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(out: *mut Handle, id: *const u16, imp: *const u16, flags: u32) -> NtStatus;
    fn BCryptCloseAlgorithmProvider(alg: Handle, flags: u32) -> NtStatus;
    fn BCryptSetProperty(obj: Handle, prop: *const u16, val: *const u8, len: u32, flags: u32) -> NtStatus;
    fn BCryptCreateHash(alg: Handle, out: *mut Handle, obj: *mut u8, obj_len: u32, key: *const u8, key_len: u32, flags: u32) -> NtStatus;
    fn BCryptHashData(h: Handle, data: *const u8, len: u32, flags: u32) -> NtStatus;
    fn BCryptFinishHash(h: Handle, out: *mut u8, len: u32, flags: u32) -> NtStatus;
    fn BCryptDestroyHash(h: Handle) -> NtStatus;
    fn BCryptGenerateSymmetricKey(alg: Handle, out: *mut Handle, obj: *mut u8, obj_len: u32, key: *const u8, key_len: u32, flags: u32) -> NtStatus;
    fn BCryptDestroyKey(k: Handle) -> NtStatus;
    fn BCryptEncrypt(k: Handle, inp: *const u8, in_len: u32, pad: *const c_void, iv: *mut u8, iv_len: u32, out: *mut u8, out_len: u32, res: *mut u32, flags: u32) -> NtStatus;
    fn BCryptDecrypt(k: Handle, inp: *const u8, in_len: u32, pad: *const c_void, iv: *mut u8, iv_len: u32, out: *mut u8, out_len: u32, res: *mut u32, flags: u32) -> NtStatus;
    fn BCryptGenRandom(alg: Handle, buf: *mut u8, len: u32, flags: u32) -> NtStatus;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn ok(st: NtStatus, ctx: &str) -> Result<(), String> {
    if st >= 0 {
        Ok(())
    } else {
        Err(format!("{ctx} failed (0x{:08X})", st as u32))
    }
}

struct Alg(Handle);
impl Drop for Alg {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                BCryptCloseAlgorithmProvider(self.0, 0);
            }
        }
    }
}

struct Key(Handle);
impl Drop for Key {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                BCryptDestroyKey(self.0);
            }
        }
    }
}

struct Hash(Handle);
impl Drop for Hash {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                BCryptDestroyHash(self.0);
            }
        }
    }
}

pub fn random_bytes(out: &mut [u8]) -> Result<(), String> {
    if out.is_empty() {
        return Ok(());
    }
    let st = unsafe { BCryptGenRandom(ptr::null_mut(), out.as_mut_ptr(), out.len() as u32, SYS_RNG) };
    ok(st, "BCryptGenRandom")
}

fn hash_sha256_inner(key: Option<&[u8]>, msg: &[u8]) -> Result<[u8; 32], String> {
    let mut alg = ptr::null_mut();
    let id = wide("SHA256");
    let flags = if key.is_some() { HMAC_FLAG } else { 0 };
    ok(unsafe { BCryptOpenAlgorithmProvider(&raw mut alg, id.as_ptr(), ptr::null(), flags) }, "Open SHA256")?;
    let _alg = Alg(alg);

    let mut h = ptr::null_mut();
    let dummy = [0u8; 1];
    let (kptr, klen) = match key {
        Some([]) => (dummy.as_ptr(), 0),
        Some(k) => (k.as_ptr(), k.len() as u32),
        None => (ptr::null(), 0),
    };
    ok(unsafe { BCryptCreateHash(alg, &raw mut h, ptr::null_mut(), 0, kptr, klen, 0) }, "CreateHash")?;
    let _h = Hash(h);

    if !msg.is_empty() {
        ok(unsafe { BCryptHashData(h, msg.as_ptr(), msg.len() as u32, 0) }, "HashData")?;
    }
    let mut out = [0u8; 32];
    ok(unsafe { BCryptFinishHash(h, out.as_mut_ptr(), 32, 0) }, "FinishHash")?;
    Ok(out)
}

pub fn sha256(data: &[u8]) -> Result<[u8; 32], String> {
    hash_sha256_inner(None, data)
}

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> Result<[u8; 32], String> {
    hash_sha256_inner(Some(key), msg)
}

pub fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], out_len: usize) -> Result<Vec<u8>, String> {
    let zeros = [0u8; 32];
    let prk = hmac_sha256(if salt.is_empty() { &zeros } else { salt }, ikm)?;
    let mut okm = Vec::with_capacity(out_len);
    let mut prev: Vec<u8> = Vec::new();
    let mut ctr: u8 = 1;
    while okm.len() < out_len {
        let mut buf = Vec::with_capacity(prev.len() + info.len() + 1);
        buf.extend_from_slice(&prev);
        buf.extend_from_slice(info);
        buf.push(ctr);
        let t = hmac_sha256(&prk, &buf)?;
        let take = (out_len - okm.len()).min(t.len());
        if let Some(slice) = t.get(..take) {
            okm.extend_from_slice(slice);
        }
        prev = t.to_vec();
        ctr = ctr.wrapping_add(1);
    }
    Ok(okm)
}

fn open_aes(key: &[u8], mode: &str) -> Result<(Alg, Key), String> {
    if !matches!(key.len(), 16 | 24 | 32) {
        return Err(format!("Invalid AES key length {}", key.len()));
    }
    let mut alg = ptr::null_mut();
    let id = wide("AES");
    ok(unsafe { BCryptOpenAlgorithmProvider(&raw mut alg, id.as_ptr(), ptr::null(), 0) }, "Open AES")?;
    let ag = Alg(alg);
    let prop = wide("ChainingMode");
    let mv = wide(mode);
    ok(
        unsafe { BCryptSetProperty(alg, prop.as_ptr(), mv.as_ptr().cast(), (mv.len() * 2) as u32, 0) },
        "Set AES mode",
    )?;
    let mut kh = ptr::null_mut();
    ok(
        unsafe { BCryptGenerateSymmetricKey(alg, &raw mut kh, ptr::null_mut(), 0, key.as_ptr(), key.len() as u32, 0) },
        "Gen AES key",
    )?;
    Ok((ag, Key(kh)))
}

fn aes_ecb(kh: Handle, blk: &[u8; 16]) -> Result<[u8; 16], String> {
    let mut out = [0u8; 16];
    let mut n = 0u32;
    ok(
        unsafe { BCryptEncrypt(kh, blk.as_ptr(), 16, ptr::null(), ptr::null_mut(), 0, out.as_mut_ptr(), 16, &raw mut n, 0) },
        "AES-ECB",
    )?;
    Ok(out)
}

fn gf_mul(x: [u8; 16], mut v: [u8; 16]) -> [u8; 16] {
    let mut z = [0u8; 16];
    for i in 0..128usize {
        if let Some(&xb) = x.get(i >> 3)
            && ((xb >> (7 - (i & 7))) & 1) != 0
        {
            for (zb, vb) in z.iter_mut().zip(v.iter()) {
                *zb ^= *vb;
            }
        }
        let lsb = v[15] & 1;
        for b in (1..16).rev() {
            let prev = v.get(b - 1).copied().unwrap_or(0);
            if let Some(cur) = v.get_mut(b) {
                *cur = (*cur >> 1) | (prev << 7);
            }
        }
        v[0] >>= 1;
        if lsb != 0 {
            v[0] ^= 0xE1;
        }
    }
    z
}

fn ghash_feed(h: [u8; 16], acc: &mut [u8; 16], data: &[u8]) {
    let (chunks, rem) = data.as_chunks::<16>();
    for ch in chunks {
        for (a, &b) in acc.iter_mut().zip(ch.iter()) {
            *a ^= b;
        }
        *acc = gf_mul(*acc, h);
    }
    if !rem.is_empty() {
        for (a, &b) in acc.iter_mut().zip(rem.iter()) {
            *a ^= b;
        }
        *acc = gf_mul(*acc, h);
    }
}

fn ghash(h: [u8; 16], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut acc = [0u8; 16];
    ghash_feed(h, &mut acc, aad);
    ghash_feed(h, &mut acc, ct);
    let mut lens = [0u8; 16];
    lens[..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    lens[8..].copy_from_slice(&((ct.len() as u64) * 8).to_be_bytes());
    ghash_feed(h, &mut acc, &lens);
    acc
}

fn gcm_j0(h: [u8; 16], nonce: &[u8]) -> [u8; 16] {
    if nonce.len() == 12 {
        let mut j0 = [0u8; 16];
        j0[..12].copy_from_slice(nonce);
        j0[15] = 1;
        j0
    } else {
        ghash(h, &[], nonce)
    }
}

fn ctr_xor(kh: Handle, mut ctr: [u8; 16], src: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(src.len() + 16);
    for ch in src.chunks(16) {
        let next = u32::from_be_bytes([ctr[12], ctr[13], ctr[14], ctr[15]]).wrapping_add(1);
        ctr[12..16].copy_from_slice(&next.to_be_bytes());
        let ks = aes_ecb(kh, &ctr)?;
        for (&b, &k) in ch.iter().zip(ks.iter()) {
            out.push(b ^ k);
        }
    }
    Ok(out)
}

pub fn aes_gcm_encrypt(key: &[u8], nonce: &[u8], plain: &[u8], aad: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.is_empty() {
        return Err("Empty GCM nonce".into());
    }
    let (_a, kh) = open_aes(key, "ChainingModeECB")?;
    let h = aes_ecb(kh.0, &[0u8; 16])?;
    let j0 = gcm_j0(h, nonce);
    let mut out = ctr_xor(kh.0, j0, plain)?;
    let s = ghash(h, aad, &out);
    let ej0 = aes_ecb(kh.0, &j0)?;
    for (sb, eb) in s.iter().zip(ej0.iter()) {
        out.push(sb ^ eb);
    }
    Ok(out)
}

pub fn aes_gcm_decrypt(key: &[u8], nonce: &[u8], ct_tag: &[u8], aad: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.is_empty() || ct_tag.len() < 16 {
        return Err("Invalid GCM ciphertext".into());
    }
    let (ct, tag) = ct_tag.split_at(ct_tag.len() - 16);
    let (_a, kh) = open_aes(key, "ChainingModeECB")?;
    let h = aes_ecb(kh.0, &[0u8; 16])?;
    let j0 = gcm_j0(h, nonce);
    let s = ghash(h, aad, ct);
    let ej0 = aes_ecb(kh.0, &j0)?;
    let diff = s.iter().zip(ej0.iter()).zip(tag.iter()).fold(0u8, |d, ((sb, eb), tb)| d | ((sb ^ eb) ^ tb));
    if diff != 0 {
        return Err("AES-GCM tag mismatch".into());
    }
    ctr_xor(kh.0, j0, ct)
}

pub fn aes_cbc_encrypt(key: &[u8], iv: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != 16 {
        return Err("CBC requires 16-byte IV".into());
    }
    let (_a, kh) = open_aes(key, "ChainingModeCBC")?;
    let mut ivc = [0u8; 16];
    ivc.copy_from_slice(iv);
    let mut out = vec![0u8; plain.len() + 16];
    let mut n = 0u32;
    ok(
        unsafe { BCryptEncrypt(kh.0, plain.as_ptr(), plain.len() as u32, ptr::null(), ivc.as_mut_ptr(), 16, out.as_mut_ptr(), out.len() as u32, &raw mut n, BLOCK_PAD) },
        "AES-CBC enc",
    )?;
    out.truncate(n as usize);
    Ok(out)
}

pub fn aes_cbc_decrypt(key: &[u8], iv: &[u8], ct: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != 16 || ct.is_empty() || !ct.len().is_multiple_of(16) {
        return Err("Invalid AES-CBC input".into());
    }
    let (_a, kh) = open_aes(key, "ChainingModeCBC")?;
    let mut ivc = [0u8; 16];
    ivc.copy_from_slice(iv);
    let mut out = vec![0u8; ct.len()];
    let mut n = 0u32;
    ok(
        unsafe { BCryptDecrypt(kh.0, ct.as_ptr(), ct.len() as u32, ptr::null(), ivc.as_mut_ptr(), 16, out.as_mut_ptr(), out.len() as u32, &raw mut n, BLOCK_PAD) },
        "AES-CBC dec",
    )?;
    out.truncate(n as usize);
    Ok(out)
}

pub fn hex_encode(data: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(data.len() * 2);
    for &b in data {
        if let Some(&hi) = H.get((b >> 4) as usize) {
            out.push(hi as char);
        }
        if let Some(&lo) = H.get((b & 0x0F) as usize) {
            out.push(lo as char);
        }
    }
    out
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let nibble = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(pairs.len());
    for &[a, b] in pairs {
        out.push((nibble(a)? << 4) | nibble(b)?);
    }
    Some(out)
}
