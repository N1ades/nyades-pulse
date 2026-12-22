//! Encrypted `NPB1` PC Bridge server cryptography & frame codec (Android side).
//! Exact server counterpart to desktop `src/phone_bridge.rs`.

use crate::crypto::{aes_gcm_decrypt, aes_gcm_encrypt, ct_eq, hkdf_sha256, hmac_sha256, random_bytes};

pub const MAGIC: &[u8; 4] = b"NPB1";
pub const AAD: &[u8] = b"NPB1";
pub const KDF_INFO: &[u8] = b"nyades-pulse-bridge-v1";

pub const DIR_C2S: u8 = 1;
pub const DIR_S2C: u8 = 2;

pub const MSG_RFCOMM_DATA: u8 = 0x01;
pub const MSG_PING: u8 = 0x02;
pub const MSG_PONG: u8 = 0x03;
pub const MSG_BLE_SAMPLE: u8 = 0x04;
pub const MSG_ERROR: u8 = 0x05;
pub const MSG_CLOSE: u8 = 0x06;
pub const MSG_READY: u8 = 0x07;

pub struct BridgeCrypto {
    key: [u8; 32],
    expected_client_mac: [u8; 32],
    tx_counter: u64,
    rx_counter: u64,
}

fn build_nonce(dir: u8, counter: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0] = dir;
    n[4..12].copy_from_slice(&counter.to_be_bytes());
    n
}

impl BridgeCrypto {
    /// Accepts `client_hello` (20 bytes: `NPB1 || client_nonce[16]`), returns `(BridgeCrypto, server_hello[52])`.
    pub fn accept_hello(pin: &str, client_hello: &[u8]) -> Result<(Self, Vec<u8>), String> {
        if client_hello.len() != 20 || &client_hello[..4] != MAGIC {
            return Err("Invalid NPB1 ClientHello".into());
        }
        let mut client_nonce = [0u8; 16];
        client_nonce.copy_from_slice(&client_hello[4..20]);
        let mut server_nonce = [0u8; 16];
        random_bytes(&mut server_nonce)?;

        let mut salt = [0u8; 32];
        salt[..16].copy_from_slice(&client_nonce);
        salt[16..].copy_from_slice(&server_nonce);

        let raw_key = hkdf_sha256(pin.trim().as_bytes(), &salt, KDF_INFO, 32)?;
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw_key);

        let mut srv_msg = Vec::with_capacity(11 + 32);
        srv_msg.extend_from_slice(b"server-auth");
        srv_msg.extend_from_slice(&salt);
        let server_mac = hmac_sha256(&key, &srv_msg)?;

        let mut cli_msg = Vec::with_capacity(11 + 32);
        cli_msg.extend_from_slice(b"client-auth");
        cli_msg.extend_from_slice(&salt);
        let expected_client_mac = hmac_sha256(&key, &cli_msg)?;

        let mut hello = Vec::with_capacity(52);
        hello.extend_from_slice(MAGIC);
        hello.extend_from_slice(&server_nonce);
        hello.extend_from_slice(&server_mac);

        Ok((
            Self {
                key,
                expected_client_mac,
                tx_counter: 0,
                rx_counter: 0,
            },
            hello,
        ))
    }

    /// Verifies `client_auth` (33 bytes: `client_mac[32] || req_mode[1]`) and returns `req_mode`.
    pub fn verify_client_auth(&self, client_auth: &[u8]) -> Result<u8, String> {
        if client_auth.len() != 33 {
            return Err("Invalid NPB1 ClientAuth length".into());
        }
        if !ct_eq(&self.expected_client_mac, &client_auth[..32]) {
            return Err("PIN mismatch".into());
        }
        Ok(client_auth[32])
    }

    /// Encrypts one Server->Client frame into `[u32 BE len][ciphertext || tag]`.
    pub fn encrypt_s2c(&mut self, msg_type: u8, payload: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = build_nonce(DIR_S2C, self.tx_counter);
        self.tx_counter = self.tx_counter.wrapping_add(1);
        let mut plain = Vec::with_capacity(1 + payload.len());
        plain.push(msg_type);
        plain.extend_from_slice(payload);
        let ct = aes_gcm_encrypt(&self.key, &nonce, &plain, AAD)?;
        let mut wire = Vec::with_capacity(4 + ct.len());
        wire.extend_from_slice(&(ct.len() as u32).to_be_bytes());
        wire.extend_from_slice(&ct);
        Ok(wire)
    }

    /// Decrypts one Client->Server ciphertext body (without the 4-byte length prefix) -> `[msg_type, payload...]`.
    pub fn decrypt_c2s(&mut self, ct: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = build_nonce(DIR_C2S, self.rx_counter);
        self.rx_counter = self.rx_counter.wrapping_add(1);
        let plain = aes_gcm_decrypt(&self.key, &nonce, ct, AAD)?;
        if plain.is_empty() {
            return Err("Empty bridge frame".into());
        }
        Ok(plain)
    }

    pub fn build_ready_payload(mac_bytes: &[u8; 6], mode: u8, watch_name: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(7 + watch_name.len());
        out.extend_from_slice(mac_bytes);
        out.push(mode);
        out.extend_from_slice(watch_name.as_bytes());
        out
    }

    pub fn build_ble_sample_payload(bpm: u16, contact_lost: bool, battery: Option<u8>, rr_ms: &[u16]) -> Vec<u8> {
        let count = rr_ms.len().min(32);
        let mut out = Vec::with_capacity(5 + count * 2);
        out.extend_from_slice(&bpm.to_be_bytes());
        let mut flags = 0u8;
        if contact_lost {
            flags |= 0x01;
        }
        if battery.is_some() {
            flags |= 0x02;
        }
        out.push(flags);
        out.push(battery.unwrap_or(0));
        out.push(count as u8);
        for &rr in rr_ms.iter().take(count) {
            out.extend_from_slice(&rr.to_be_bytes());
        }
        out
    }
}
