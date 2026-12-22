//! Cross-platform pure-Rust cryptography matching desktop `src/crypto.rs` byte-for-byte.
//! Implements NIST SP 800-38D AES-GCM over AES-ECB so both 12-byte (HiChain & NPB1 Bridge)
//! and 16-byte (Huawei LinkLayer v2) nonces are supported identically on Windows and Android ARM64.

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray};
use aes::{Aes128, Aes256};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

pub fn random_bytes(out: &mut [u8]) -> Result<(), String> {
    if out.is_empty() {
        return Ok(());
    }
    getrandom::getrandom(out).map_err(|e| format!("CSPRNG failed: {e}"))
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let res = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&res);
    out
}

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> Result<[u8; 32], String> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).map_err(|e| format!("HMAC key: {e}"))?;
    mac.update(msg);
    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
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
        okm.extend_from_slice(&t[..take]);
        prev = t.to_vec();
        ctr = ctr.wrapping_add(1);
    }
    Ok(okm)
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

enum AesKey {
    K128(Aes128),
    K256(Aes256),
}

impl AesKey {
    fn new(key: &[u8]) -> Result<Self, String> {
        match key.len() {
            16 => Ok(Self::K128(
                Aes128::new_from_slice(key).map_err(|e| format!("AES-128 key: {e}"))?,
            )),
            32 => Ok(Self::K256(
                Aes256::new_from_slice(key).map_err(|e| format!("AES-256 key: {e}"))?,
            )),
            n => Err(format!("Unsupported AES key length {n}")),
        }
    }

    fn encrypt_block(&self, blk: &[u8; 16]) -> [u8; 16] {
        let mut arr = GenericArray::clone_from_slice(blk);
        match self {
            Self::K128(c) => c.encrypt_block(&mut arr),
            Self::K256(c) => c.encrypt_block(&mut arr),
        }
        let mut out = [0u8; 16];
        out.copy_from_slice(&arr);
        out
    }

    fn decrypt_block(&self, blk: &[u8; 16]) -> [u8; 16] {
        let mut arr = GenericArray::clone_from_slice(blk);
        match self {
            Self::K128(c) => c.decrypt_block(&mut arr),
            Self::K256(c) => c.decrypt_block(&mut arr),
        }
        let mut out = [0u8; 16];
        out.copy_from_slice(&arr);
        out
    }
}

fn gf_mul(x: [u8; 16], mut v: [u8; 16]) -> [u8; 16] {
    let mut z = [0u8; 16];
    for i in 0..128usize {
        if ((x[i >> 3] >> (7 - (i & 7))) & 1) != 0 {
            for (zb, vb) in z.iter_mut().zip(v.iter()) {
                *zb ^= *vb;
            }
        }
        let lsb = v[15] & 1;
        for b in (1..16).rev() {
            v[b] = (v[b] >> 1) | (v[b - 1] << 7);
        }
        v[0] >>= 1;
        if lsb != 0 {
            v[0] ^= 0xE1;
        }
    }
    z
}

fn ghash_feed(h: [u8; 16], acc: &mut [u8; 16], data: &[u8]) {
    let mut chunks = data.chunks_exact(16);
    for ch in &mut chunks {
        for (a, &b) in acc.iter_mut().zip(ch.iter()) {
            *a ^= b;
        }
        *acc = gf_mul(*acc, h);
    }
    let rem = chunks.remainder();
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

fn ctr_xor(aes: &AesKey, mut ctr: [u8; 16], src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + 16);
    for ch in src.chunks(16) {
        let next = u32::from_be_bytes([ctr[12], ctr[13], ctr[14], ctr[15]]).wrapping_add(1);
        ctr[12..16].copy_from_slice(&next.to_be_bytes());
        let ks = aes.encrypt_block(&ctr);
        for (&b, &k) in ch.iter().zip(ks.iter()) {
            out.push(b ^ k);
        }
    }
    out
}

pub fn aes_gcm_encrypt(key: &[u8], nonce: &[u8], plain: &[u8], aad: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.is_empty() {
        return Err("Empty GCM nonce".into());
    }
    let aes = AesKey::new(key)?;
    let h = aes.encrypt_block(&[0u8; 16]);
    let j0 = gcm_j0(h, nonce);
    let mut out = ctr_xor(&aes, j0, plain);
    let s = ghash(h, aad, &out);
    let ej0 = aes.encrypt_block(&j0);
    for (sb, eb) in s.iter().zip(ej0.iter()) {
        out.push(sb ^ eb);
    }
    Ok(out)
}

pub fn aes_gcm_decrypt(key: &[u8], nonce: &[u8], ct_tag: &[u8], aad: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.is_empty() || ct_tag.len() < 16 {
        return Err("Invalid GCM ciphertext".into());
    }
    let aes = AesKey::new(key)?;
    let (ct, tag) = ct_tag.split_at(ct_tag.len() - 16);
    let h = aes.encrypt_block(&[0u8; 16]);
    let j0 = gcm_j0(h, nonce);
    let s = ghash(h, aad, ct);
    let ej0 = aes.encrypt_block(&j0);
    let mut expected = [0u8; 16];
    for i in 0..16 {
        expected[i] = s[i] ^ ej0[i];
    }
    if !ct_eq(&expected, tag) {
        return Err("AES-GCM authentication failed".into());
    }
    Ok(ctr_xor(&aes, j0, ct))
}

pub fn aes_cbc_encrypt(key: &[u8], iv: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != 16 {
        return Err("CBC IV must be 16 bytes".into());
    }
    let aes = AesKey::new(key)?;
    let pad = 16 - (plain.len() % 16);
    let mut padded = Vec::with_capacity(plain.len() + pad);
    padded.extend_from_slice(plain);
    padded.resize(plain.len() + pad, pad as u8);
    let mut prev = [0u8; 16];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(padded.len());
    for blk in padded.chunks_exact(16) {
        let mut x = [0u8; 16];
        for i in 0..16 {
            x[i] = blk[i] ^ prev[i];
        }
        let enc = aes.encrypt_block(&x);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    Ok(out)
}

pub fn aes_cbc_decrypt(key: &[u8], iv: &[u8], ct: &[u8]) -> Result<Vec<u8>, String> {
    if iv.len() != 16 || ct.is_empty() || ct.len() % 16 != 0 {
        return Err("Invalid CBC ciphertext".into());
    }
    let aes = AesKey::new(key)?;
    let mut prev = [0u8; 16];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(ct.len());
    for blk in ct.chunks_exact(16) {
        let mut cur = [0u8; 16];
        cur.copy_from_slice(blk);
        let dec = aes.decrypt_block(&cur);
        for i in 0..16 {
            out.push(dec[i] ^ prev[i]);
        }
        prev = cur;
    }
    let pad = *out.last().ok_or("Empty CBC plaintext")? as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return Err("Invalid PKCS#7 padding".into());
    }
    let split = out.len() - pad;
    if !out[split..].iter().all(|&b| b as usize == pad) {
        return Err("Invalid PKCS#7 padding bytes".into());
    }
    out.truncate(split);
    Ok(out)
}

pub fn hex_encode(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(data.len() * 2);
    for &b in data {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.trim().as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        out.push((val(pair[0])? << 4) | val(pair[1])?);
    }
    Some(out)
}
