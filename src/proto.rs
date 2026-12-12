//! Huawei `LinkLayer` v2 binary framing, TLV codec, RLE `.bin` photo encoder,
//! and strictly typed Watch D3 command builders and response parsers.

use crate::crypto::{self, aes_cbc_decrypt, aes_cbc_encrypt, aes_gcm_decrypt, aes_gcm_encrypt};

pub const RESULT_OK: u32 = 0x0001_86A0;
pub const HICHAIN_GROUP_ID: &str =
    "7B0BC0CBCE474F6C238D9661C63400B797B166EA7849B3A370FC73A9A236E989";

pub fn digest_secret(ver: u8) -> &'static [u8; 16] {
    match ver {
        2 => b"\x93\xAC\xDE\xF7\x6A\xCB\x09\x85\x7D\xBF\xE5\x26\x1A\xAB\xCD\x78",
        3 => b"\x9C\x27\x63\xA9\xCC\xE1\x34\x76\x6D\xE3\xFF\x61\x18\x20\x05\x53",
        _ => b"\x70\xFB\x6C\x24\x03\x5F\xDB\x55\x2F\x38\x89\x8A\xEE\xDE\x3F\x69",
    }
}

pub fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u32 = 0;
    for &b in data {
        crc = ((crc >> 8) | (crc << 8)) & 0xFFFF;
        crc ^= u32::from(b);
        crc ^= (crc & 0xFF) >> 4;
        crc ^= (crc << 12) & 0xFFFF;
        crc ^= ((crc & 0xFF) << 5) & 0xFFFF;
    }
    crc as u16
}

fn encode_varint(mut v: usize, out: &mut Vec<u8>) {
    let mut tmp = [0u8; 10];
    let mut n = 0usize;
    if let Some(slot) = tmp.get_mut(n) {
        *slot = (v & 0x7F) as u8;
        n += 1;
    }
    v >>= 7;
    while v != 0 {
        if let Some(slot) = tmp.get_mut(n) {
            *slot = ((v & 0x7F) as u8) | 0x80;
            n += 1;
        }
        v >>= 7;
    }
    for i in (0..n).rev() {
        if let Some(&b) = tmp.get(i) {
            out.push(b);
        }
    }
}

fn decode_varint(buf: &[u8], mut i: usize) -> Option<(usize, usize)> {
    let mut val = 0usize;
    while let Some(&b) = buf.get(i) {
        i += 1;
        val = (val << 7) | usize::from(b & 0x7F);
        if (b & 0x80) == 0 {
            return Some((val, i));
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tlv {
    pub items: Vec<(u8, Vec<u8>)>,
}

impl Tlv {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(mut self, tag: u8, val: impl Into<Vec<u8>>) -> Self {
        self.items.push((tag, val.into()));
        self
    }
    pub fn empty(self, tag: u8) -> Self {
        self.add(tag, Vec::new())
    }
    pub fn u8(self, tag: u8, v: u8) -> Self {
        self.add(tag, vec![v])
    }
    pub fn u16(self, tag: u8, v: u16) -> Self {
        self.add(tag, v.to_be_bytes().to_vec())
    }
    pub fn u32(self, tag: u8, v: u32) -> Self {
        self.add(tag, v.to_be_bytes().to_vec())
    }
    pub fn u64(self, tag: u8, v: u64) -> Self {
        self.add(tag, v.to_be_bytes().to_vec())
    }
    pub fn str(self, tag: u8, s: &str) -> Self {
        self.add(tag, s.as_bytes().to_vec())
    }
    pub fn sub(self, tag: u8, child: &Self) -> Self {
        self.add(tag, child.serialize())
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        for (tag, val) in &self.items {
            out.push(*tag);
            encode_varint(val.len(), &mut out);
            out.extend_from_slice(val);
        }
        out
    }

    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut items = Vec::new();
        let mut i = 0usize;
        while let Some(&tag) = data.get(i) {
            i += 1;
            if i == data.len() && tag == 0 {
                break;
            }
            let (len, next) = decode_varint(data, i)?;
            let slice = data.get(next..next.checked_add(len)?)?;
            items.push((tag, slice.to_vec()));
            i = next + len;
        }
        Some(Self { items })
    }

    pub fn get(&self, tag: u8) -> Option<&[u8]> {
        self.items.iter().find(|(t, _)| *t == tag).map(|(_, v)| v.as_slice())
    }

    pub fn get_u64(&self, tag: u8) -> Option<u64> {
        let v = self.get(tag)?;
        if v.is_empty() || v.len() > 8 {
            return None;
        }
        Some(v.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
    }

    pub fn get_str(&self, tag: u8) -> String {
        self.get(tag).map_or_else(String::new, |v| {
            String::from_utf8_lossy(v)
                .trim_matches(|c| matches!(c, '\0' | '\r' | '\n' | ' '))
                .to_owned()
        })
    }

}

#[derive(Clone, Debug)]
pub struct Packet {
    pub sid: u8,
    pub cid: u8,
    pub tlv: Option<Tlv>,
}

impl Packet {
    pub fn new(sid: u8, cid: u8, body: &[u8]) -> Self {
        let non_tlv = matches!((sid, cid), (0x0A | 0x2C | 0x1C, 0x05) | (0x28, 0x06));
        Self {
            sid,
            cid,
            tlv: (!non_tlv).then(|| Tlv::parse(body)).flatten(),
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.tlv.as_ref().and_then(|t| t.get(0x7C)) == Some(&[1])
    }

    pub fn result_code(&self) -> Option<u64> {
        self.tlv.as_ref()?.get_u64(0x7F)
    }

    pub fn ok(&self) -> bool {
        self.result_code().is_none_or(|c| c == u64::from(RESULT_OK) || c == 0)
    }
}

pub fn serialize_unsliced(sid: u8, cid: u8, body: &[u8]) -> Vec<u8> {
    let len = (3 + body.len()) as u16;
    let mut f = Vec::with_capacity(8 + body.len());
    f.push(0x5A);
    f.extend_from_slice(&len.to_be_bytes());
    f.extend_from_slice(&[0x00, sid, cid]);
    f.extend_from_slice(body);
    f.extend_from_slice(&crc16_xmodem(&f).to_be_bytes());
    f
}

pub fn serialize_sliced(sid: u8, cid: u8, body: &[u8], slice_size: usize) -> Vec<Vec<u8>> {
    let max_body = slice_size.saturating_sub(7).max(16);
    let count = (body.len() + 2).div_ceil(max_body);
    if count <= 1 {
        return vec![serialize_unsliced(sid, cid, body)];
    }
    let mut frames = Vec::with_capacity(count);
    let mut off = 0usize;
    let mut sflag = 0x01u8;
    let mut seq = 0u8;
    for i in 0..count {
        let pkt_size = slice_size.min(body.len().saturating_sub(off) + 7);
        let mut take = pkt_size.saturating_sub(7);
        if i + 1 == count {
            sflag = 0x03;
        }
        let mut f = Vec::with_capacity(pkt_size);
        f.push(0x5A);
        f.extend_from_slice(&((pkt_size - 5) as u16).to_be_bytes());
        f.extend_from_slice(&[sflag, seq]);
        seq = seq.wrapping_add(1);
        if sflag == 0x01 {
            f.extend_from_slice(&[sid, cid]);
            sflag = 0x02;
            take = take.saturating_sub(2);
        }
        let end = (off + take).min(body.len());
        if let Some(chunk) = body.get(off..end) {
            f.extend_from_slice(chunk);
        }
        off = end;
        f.extend_from_slice(&crc16_xmodem(&f).to_be_bytes());
        frames.push(f);
    }
    frames
}

#[derive(Default)]
pub struct PacketParser {
    buf: Vec<u8>,
    slices: Vec<u8>,
}

impl PacketParser {
    pub fn feed(&mut self, data: &[u8]) -> Vec<Packet> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        while !self.buf.is_empty() {
            if self.buf.first() != Some(&0x5A) {
                if let Some(pos) = self.buf.iter().position(|&b| b == 0x5A) {
                    self.buf.drain(..pos);
                } else {
                    self.buf.clear();
                    self.slices.clear();
                    break;
                }
            }
            let (Some(&b1), Some(&b2)) = (self.buf.get(1), self.buf.get(2)) else {
                break;
            };
            let exp = (usize::from(b1) << 8) | usize::from(b2);
            if exp == 0 || exp > 0x7FFF {
                self.buf.clear();
                self.slices.clear();
                break;
            }
            let total = 3 + exp + 2;
            if self.buf.len() < total {
                break;
            }
            let frame: Vec<u8> = self.buf.drain(..total).collect();
            let sflag = frame.get(3).copied().unwrap_or(0);
            let is_sliced = matches!(sflag, 1..=3);
            let extra = if is_sliced { 2 } else { 1 };
            let (Some(&c0), Some(&c1), Some(head), Some(seg)) = (
                frame.get(3 + exp),
                frame.get(4 + exp),
                frame.get(..3 + exp),
                frame.get(3 + extra..3 + exp),
            ) else {
                continue;
            };
            if exp < extra || u16::from_be_bytes([c0, c1]) != crc16_xmodem(head) {
                self.slices.clear();
                continue;
            }
            let payload = if is_sliced {
                self.slices.extend_from_slice(seg);
                if sflag != 3 {
                    continue;
                }
                std::mem::take(&mut self.slices)
            } else {
                seg.to_vec()
            };
            if let (Some(&sid), Some(&cid), Some(body)) =
                (payload.first(), payload.get(1), payload.get(2..))
            {
                out.push(Packet::new(sid, cid, body));
            }
        }
        out
    }
}

pub fn encrypt_body(raw: &[u8], key: &[u8], gcm: bool) -> Result<Vec<u8>, String> {
    let mut iv = [0u8; 16];
    crypto::random_bytes(&mut iv)?;
    let ct = if gcm {
        aes_gcm_encrypt(key, &iv, raw, &[])?
    } else {
        aes_cbc_encrypt(key, &iv, raw)?
    };
    Ok(Tlv::new().u8(0x7C, 1).add(0x7D, iv.to_vec()).add(0x7E, ct).serialize())
}

pub fn decrypt_packet(pkt: Packet, key: Option<&[u8]>, gcm: bool) -> Packet {
    let (Some(k), Some(tlv)) = (key, pkt.tlv.as_ref()) else {
        return pkt;
    };
    if !pkt.is_encrypted() {
        return pkt;
    }
    let (Some(iv), Some(ct)) = (tlv.get(0x7D), tlv.get(0x7E)) else {
        return pkt;
    };
    let plain = if gcm {
        aes_gcm_decrypt(k, iv, ct, &[])
    } else {
        aes_cbc_decrypt(k, iv, ct)
    };
    let (sid, cid) = (pkt.sid, pkt.cid);
    plain.map_or(pkt, |p| Packet::new(sid, cid, &p))
}

// ---------------------------------------------------------------------------
// Lenient flat JSON helpers (HiChain & BatteryEventMgr)
// ---------------------------------------------------------------------------

pub fn json_str(raw: &[u8], key: &str) -> Option<String> {
    let txt = String::from_utf8_lossy(raw);
    let needle = format!("\"{key}\"");
    let pos = txt.find(&needle)?;
    let rest = txt.get(pos + needle.len()..)?;
    let after = rest.get(rest.find(':')? + 1..)?.trim_start();
    let inner = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut esc = false;
    for ch in inner.chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub fn json_i64(raw: &[u8], key: &str) -> Option<i64> {
    let txt = String::from_utf8_lossy(raw);
    let needle = format!("\"{key}\"");
    let pos = txt.find(&needle)?;
    let rest = txt.get(pos + needle.len()..)?;
    let after = rest.get(rest.find(':')? + 1..)?.trim_start();
    let end = after.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(after.len());
    after.get(..end)?.parse().ok()
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Domain Data Types & Parsers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct LinkInfo {
    pub slice_size: usize,
    #[allow(dead_code)] // Decoded for protocol compatibility; the RFCOMM writer uses slice_size.
    pub mtu: usize,
    pub auth_version: u8,
    pub support_type: u8,
    pub encrypt_method: u8,
}

impl LinkInfo {
    pub fn uses_gcm(&self) -> bool {
        self.encrypt_method == 1 || self.support_type == 4
    }

    pub fn parse(tlv: &Tlv) -> Self {
        Self {
            slice_size: tlv.get_u64(0x02).unwrap_or(0xF4) as usize,
            mtu: tlv.get_u64(0x03).unwrap_or(0x14) as usize,
            auth_version: tlv.get(0x05).and_then(|v| v.get(1).copied()).unwrap_or(1),
            support_type: tlv.get_u64(0x07).unwrap_or(4) as u8,
            encrypt_method: tlv.get_u64(0x0C).unwrap_or(0) as u8,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductInfo {
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub name: String,
}

impl ProductInfo {
    /// Exact 01/07 tag 0A values for D3. Riva-B10 is its observed firmware spelling;
    /// do not derive other aliases or infer a model from a prefix.
    pub fn is_d3_product(&self) -> bool {
        ["RIV-B10", "RIV-B11", "RIV-B12", "Riva-B10"]
            .iter().any(|id| self.model.trim().eq_ignore_ascii_case(id))
    }

    pub fn parse(tlv: &Tlv) -> Self {
        Self {
            firmware: tlv.get_str(0x07),
            serial: tlv.get_str(0x09),
            model: tlv.get_str(0x0A),
            name: tlv.get_str(0x0F),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledFace {
    pub name: String,
    pub version: String,
    pub face_type: u32,
    pub expand_type: u32,
    pub title: String,
}

impl InstalledFace {
    pub const fn is_current(&self) -> bool {
        (self.face_type & 1) == 1
    }
    pub const fn is_factory(&self) -> bool {
        ((self.face_type >> 1) & 1) == 1
    }
    pub const fn is_video(&self) -> bool {
        (self.face_type & 0x10) != 0
    }
    pub const fn is_photo(&self) -> bool {
        (self.face_type & 0x20) != 0
    }
    pub const fn is_replaceable(&self) -> bool {
        (self.face_type & !0xFF) == 0
            && (self.face_type & 0x04) != 0
            && (self.face_type & (0x02 | 0x10 | 0x20 | 0x40 | 0x80)) == 0
            && self.expand_type == 0
    }
    pub const fn badge(&self) -> &'static str {
        if self.is_current() {
            "ACTIVE"
        } else if self.is_photo() {
            "PHOTO"
        } else if self.is_video() {
            "VIDEO"
        } else if self.is_replaceable() {
            "STORE"
        } else if self.is_factory() {
            "FACTORY"
        } else {
            "USER"
        }
    }
    pub fn display_name(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if self.is_photo() {
            "Gallery (Photo)"
        } else if self.is_video() {
            "Gallery (Video)"
        } else {
            &self.name
        }
    }
}

pub fn parse_faces(tlv: &Tlv) -> Vec<InstalledFace> {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else {
        return Vec::new();
    };
    outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x82)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let name = it.get_str(0x03);
            (!name.is_empty()).then(|| InstalledFace {
                name,
                version: it.get_str(0x04),
                face_type: it.get_u64(0x05).unwrap_or(0) as u32,
                expand_type: it.get_u64(0x10).unwrap_or(0) as u32,
                title: String::new(),
            })
        })
        .collect()
}

pub fn merge_face_names(faces: &mut [InstalledFace], tlv: &Tlv) {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else {
        return;
    };
    for (t, v) in outer.items {
        if t == 0x82
            && let Some(it) = Tlv::parse(&v)
        {
            let fid = it.get_str(0x03);
            let title = it.get_str(0x06);
            if !fid.is_empty() && !title.is_empty() {
                for f in faces.iter_mut().filter(|f| f.name == fid) {
                    f.title.clone_from(&title);
                }
            }
        }
    }
}

pub fn bump_version(ver: &str) -> Option<String> {
    let mut parts: Vec<u32> = ver.split('.').map(|s| s.parse().ok()).collect::<Option<_>>()?;
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    *parts.last_mut()? += 1;
    Some(parts.into_iter().map(|n| n.to_string()).collect::<Vec<_>>().join("."))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchAlarm {
    pub index: u8,
    pub enabled: bool,
    pub hour: u8,
    pub minute: u8,
    pub repeat: u8,
    pub name: String,
}

pub fn parse_alarms(tlv: &Tlv) -> Vec<WatchAlarm> {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else {
        return Vec::new();
    };
    outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x82)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let idx = it.get_u64(0x03).unwrap_or(0) as u8;
            let hm = it.get_u64(0x05).unwrap_or(0) as u16;
            (idx > 0).then(|| WatchAlarm {
                index: idx,
                enabled: it.get_u64(0x04).unwrap_or(0) != 0,
                hour: ((hm >> 8) as u8).min(23),
                minute: ((hm & 0xFF) as u8).min(59),
                repeat: it.get_u64(0x06).unwrap_or(0) as u8,
                name: it.get_str(0x07),
            })
        })
        .collect()
}

// Existing Pulse encoder budgets, counted in Unicode scalar values.
pub(crate) const ALARM_LABEL_CHARS: usize = 24;
pub(crate) const NOTIFICATION_TITLE_CHARS: usize = 60;
pub(crate) const NOTIFICATION_BODY_CHARS: usize = 360;
pub(crate) const WEATHER_CITY_CHARS: usize = 40;

pub(crate) const ALARM_SLOTS:usize = 5;

pub fn build_alarms_tlv(alarms: &[WatchAlarm]) -> Result<Tlv, String> {
    if alarms.len()>ALARM_SLOTS || alarms.iter().any(|a| a.name.chars().count()>ALARM_LABEL_CHARS) {
        return Err("Pulse cannot encode this entire alarm list. Edit it on your watch.".into());
    }
    if alarms.is_empty() {
        return Ok(Tlv::new().sub(0x81, &Tlv::new().sub(0x82, &Tlv::new().u8(0x03, 1))));
    }
    let mut outer = Tlv::new();
    for (i, a) in alarms.iter().enumerate() {
        let hm = (u16::from(a.hour.min(23)) << 8) | u16::from(a.minute.min(59));
        let mut e = Tlv::new()
            .u8(0x03, (i + 1) as u8)
            .u8(0x04, u8::from(a.enabled))
            .u16(0x05, hm)
            .u8(0x06, a.repeat);
        if !a.name.is_empty() {
            e = e.str(0x07, &a.name);
        }
        outer = outer.sub(0x82, &e);
    }
    Ok(Tlv::new().sub(0x81, &outer))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchSong {
    pub id: u16,
    pub title: String,
    pub artist: String,
}

pub fn parse_music(tlv: &Tlv) -> Vec<WatchSong> {
    let Some(outer) = tlv.get(0x82).and_then(Tlv::parse) else {
        return Vec::new();
    };
    outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x83)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let title = it.get_str(0x05);
            let fname = it.get_str(0x07);
            let display = if title.is_empty() { fname } else { title };
            (!display.is_empty()).then(|| WatchSong {
                id: it.get_u64(0x04).unwrap_or(0) as u16,
                title: display,
                artist: it.get_str(0x06),
            })
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchApp {
    pub package: String,
    pub name: String,
    pub version: String,
}

pub fn parse_apps(tlv: &Tlv) -> Vec<WatchApp> {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else {
        return Vec::new();
    };
    outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x82)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let pkg = it.get_str(0x03);
            (!pkg.is_empty()).then(|| WatchApp {
                package: pkg,
                version: it.get_str(0x04),
                name: it.get_str(0x06),
            })
        })
        .collect()
}

pub fn parse_app_params(tlv: &Tlv) -> (String, u16, u16) {
    if let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) {
        for (t, v) in outer.items {
            if t == 0x82
                && let Some(p) = Tlv::parse(&v)
            {
                let api = p.get_u64(0x04).unwrap_or(0);
                let os = p.get_str(0x05);
                let w = p.get_u64(0x07).unwrap_or(408) as u16;
                let h = p.get_u64(0x08).unwrap_or(480) as u16;
                return (format!("OS {os} · API {api} · {w}×{h}"), w, h);
            }
        }
    }
    (String::new(), 408, 480)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitnessTotals {
    pub steps: u32,
    pub calories: u32,
    pub distance_m: u32,
}

/// Each total is independent. A missing tag is not a zero.
pub fn fitness_fields(tlv: &Tlv) -> [Option<u32>; 3] {
    let mut totals: [Option<u32>; 3] = [None; 3];
    if let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) {
        for (t, v) in outer.items {
            if t == 0x83 && let Some(p) = Tlv::parse(&v) {
                for (field, tag) in totals.iter_mut().zip([5, 6, 7]) {
                    if let Some(value) = p.get_u64(tag).and_then(|n| u32::try_from(n).ok()) {
                        *field = Some(field.unwrap_or_default().saturating_add(value));
                    }
                }
            }
        }
    }
    totals
}

/// Visit every record, not just the last value in a reply. This layout does
/// not establish a timestamp. The original slice is borrowed for dedup only.
pub fn visit_health_samples(
    tlv: &Tlv,
    mut visit: impl FnMut(usize, &[u8], Option<u8>, Option<u8>),
) {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else { return };
    for (index, (t, v)) in outer.items.into_iter().enumerate() {
        if t != 0x84 { continue; }
        let Some(data) = Tlv::parse(&v).and_then(|e| e.get(0x06).map(<[u8]>::to_vec)) else {
            continue;
        };
        let Some(&b1) = data.first() else {
            continue;
        };
        let mut i = 1usize;
        let b2 = if (b1 & 0x80) != 0 {
            let Some(&x) = data.get(i) else { continue };
            i += 1;
            x
        } else {
            0
        };
        for shift in 0..7u8 {
            if (b1 & (1 << shift)) != 0 {
                i += if matches!(shift, 5 | 6) { 1 } else { 2 };
            }
        }
        let (mut spo2, mut rhr) = (None, None);
        for shift in 0..8u8 {
            if (b2 & (1 << shift)) != 0 {
                let Some(&val) = data.get(i) else { break };
                i += 1;
                if shift == 0 && (70..=100).contains(&val) {
                    spo2 = Some(val);
                } else if shift == 1 && (35..=140).contains(&val) {
                    rhr = Some(val);
                }
            }
        }
        if spo2.is_some() || rhr.is_some() { visit(index, &v, spo2, rhr); }
    }
}

pub fn parse_hr_beats(tlv: &Tlv) -> Vec<(u16, Option<u8>)> {
    let Some(outer) = tlv.get(0x82).and_then(Tlv::parse) else {
        return Vec::new();
    };
    outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x83)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|b| {
            let rr = u16::try_from(b.get_u64(4)?).ok()?;
            let quality = b.get_u64(5).and_then(|v| u8::try_from(v).ok());
            Some((rr, quality))
        })
        .collect()
}

/// Direct watch-filtered BPM. Only the first value feeds the existing
/// real-time indicator; the history preserves all valid observations.
pub fn hr_readings(tlv: &Tlv) -> Vec<u16> {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else { return Vec::new() };
    outer.items.into_iter()
        .filter(|(t, _)| *t == 0x82)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|b| u16::try_from(b.get_u64(3)?).ok())
        .filter(|bpm| (30..=230).contains(bpm))
        .collect()
}

// ---------------------------------------------------------------------------
// Verified Watch D3 Command Builders
// ---------------------------------------------------------------------------

pub fn build_find_watch(start: bool) -> Tlv {
    let cfg = Tlv::new().u32(0x05, 900_100_002).u8(0x06, if start { 2 } else { 1 });
    Tlv::new()
        .str(0x01, "hw.unitedevice.finddevice")
        .str(0x02, "findDevice")
        .sub(0x83, &Tlv::new().sub(0x84, &cfg))
}

/// User-selectable Watch D3 notification app/icon preset (uses native `HarmonyOS` icon mapping via `tag 0x02` + `tag 0x11`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifStyle {
    #[default]
    App,
    Telegram,
    Discord,
    WhatsApp,
    Sms,
    Email,
    Vk,
    Instagram,
    YouTube,
    Silent,
}

impl NotifStyle {
    pub const ALL: [Self; 10] = [
        Self::App,
        Self::Telegram,
        Self::Discord,
        Self::WhatsApp,
        Self::Sms,
        Self::Email,
        Self::Vk,
        Self::Instagram,
        Self::YouTube,
        Self::Silent,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Telegram => "Telegram",
            Self::Discord => "Discord",
            Self::WhatsApp => "WhatsApp",
            Self::Sms => "SMS",
            Self::Email => "Email",
            Self::Vk => "VK",
            Self::Instagram => "Instagram",
            Self::YouTube => "YouTube",
            Self::Silent => "Silent",
        }
    }

    const fn wire(self) -> (u8, &'static str, &'static str) {
        match self {
            Self::App => (0x7F, "com.nyades.pulse", "msg"),
            Self::Telegram => (0x7F, "org.telegram.messenger", "msg"),
            Self::Discord => (0x7F, "com.discord", "msg"),
            Self::WhatsApp => (0x7F, "com.whatsapp", "msg"),
            Self::Sms => (0x02, "com.android.mms", "msg"),
            Self::Email => (0x0F, "com.google.android.gm", "email"),
            Self::Vk => (0x7F, "com.vkontakte.android", "msg"),
            Self::Instagram => (0x7F, "com.instagram.android", "msg"),
            Self::YouTube => (0x7F, "com.google.android.youtube", "msg"),
            Self::Silent => (0x7F, "com.nyades.pulse", ""),
        }
    }
}

/// Expanded built-in `HarmonyOS` notification package list registered via `02/0B`.
/// Arbitrary Windows apps outside this table get deterministic `com.nyades.win.<slug>` IDs
/// and upload their real Windows icon over Huawei P2P `in.huawei.NotificationAppIcon`.
pub const BUILTIN_NOTIF_PACKAGES: &[&str] = &[
    "com.nyades.pulse",
    "org.telegram.messenger",
    "com.discord",
    "com.whatsapp",
    "com.vkontakte.android",
    "com.instagram.android",
    "com.google.android.youtube",
    "com.twitter.android",
    "tv.twitch.android.app",
    "com.zhiliaoapp.musically",
    "com.reddit.frontpage",
    "com.facebook.katana",
    "com.facebook.orca",
    "com.viber.voip",
    "com.skype.raider",
    "jp.naver.line.android",
    "com.snapchat.android",
    "com.Slack",
    "com.microsoft.teams",
    "com.spotify.music",
    "com.valvesoftware.android.steam.community",
    "com.android.chrome",
    "com.microsoft.office.outlook",
    "com.google.android.gm",
    "com.android.mms",
    "com.tencent.mm",
    "com.tencent.mobileqq",
    "com.google.android.calendar",
];

pub const P2P_ICON_SRC_PKG: &str = "hw.unitedevice.notificationpushapp";
pub const P2P_ICON_DST_PKG: &str = "in.huawei.NotificationAppIcon";
pub const P2P_ICON_SRC_FP: &str = "UniteDeviceManagement";
pub const P2P_ICON_DST_FP: &str = "SystemApp";

/// Wire descriptor for a Watch D3 `02/01` notification packet.
#[derive(Clone, Copy, Debug)]
pub struct NotifSpec<'a> {
    pub id: u32,
    pub ntype: u8,
    pub pkg: &'a str,
    pub cat: &'a str,
    pub app_name: &'a str,
    pub title: &'a str,
    pub text: &'a str,
}

/// Verified on Huawei Watch D3 (`7.0.0.109`) with `02/08 {01:1}` enabled.
pub fn build_notification_spec(spec: &NotifSpec<'_>, unix_secs: u64, unix_ms: u64) -> Tlv {
    let tc: String = spec.title.chars().take(NOTIFICATION_TITLE_CHARS).collect();
    let bc: String = spec.text.chars().take(NOTIFICATION_BODY_CHARS).collect();
    let sub: String = spec.app_name.trim().chars().take(32).collect();
    let mut list = Tlv::new();
    for (tt, s) in [(3u8, tc.as_str()), (2u8, sub.as_str()), (1u8, bc.as_str())] {
        let mut el = Tlv::new().u8(0x0E, tt).u8(0x0F, 2);
        if !s.is_empty() {
            el = el.str(0x10, s);
        }
        list = list.sub(0x8D, &el);
    }
    let mut t = Tlv::new()
        .u16(0x01, (spec.id & 0xFFFF) as u16)
        .u8(0x02, spec.ntype)
        .u8(0x03, 1)
        .sub(0x84, &Tlv::new().sub(0x8C, &list))
        .str(0x11, spec.pkg);
    if !spec.cat.is_empty() {
        t = t.str(0x12, spec.cat);
    }
    t.u32(0x15, unix_secs as u32)
        .empty(0x18)
        .str(0x19, &format!("0|{}|{}||0", spec.pkg, spec.id))
        .u32(0x1A, spec.id)
        .str(0x1B, "default")
        .u64(0x32, unix_ms)
}

/// Convenience builder for manual quick-send notifications using `NotifStyle` presets.
pub fn build_notification(
    id: u32,
    style: NotifStyle,
    app_name: Option<&str>,
    title: &str,
    text: &str,
    unix_secs: u64,
    unix_ms: u64,
) -> Tlv {
    let (ntype, pkg, cat) = style.wire();
    let sub = app_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| style.label());
    build_notification_spec(
        &NotifSpec { id, ntype, pkg, cat, app_name: sub, title, text },
        unix_secs,
        unix_ms,
    )
}

/// Builds a Watch D3 `02/01` phone-call state TLV matching Huawei Health `PhoneListManager`:
/// - `msg_type = 0x01`: incoming call (starts continuous watch call vibration)
/// - `msg_type = 0x0C` (12): call off-hook / answered (stops ringing immediately)
/// - `msg_type = 0x0D` (13): call idle / ended (dismisses call UI)
pub fn build_call_state(id: u32, msg_type: u8, unix_secs: u64, unix_ms: u64) -> Tlv {
    let mut list = Tlv::new();
    if msg_type == 0x01 {
        for (tt, s) in [(3u8, "Nyades Pulse"), (2u8, "Phone"), (1u8, "Vibrate")] {
            let el = Tlv::new().u8(0x0E, tt).u8(0x0F, 2).str(0x10, s);
            list = list.sub(0x8D, &el);
        }
    } else {
        // PhoneListManager.e() attaches an empty text entry (type=1, format=2) for 0x0C/0x0D.
        let el = Tlv::new().u8(0x0E, 1).u8(0x0F, 2);
        list = list.sub(0x8D, &el);
    }
    let mut t = Tlv::new()
        .u16(0x01, (id & 0xFFFF) as u16)
        .u8(0x02, msg_type)
        .u8(0x03, u8::from(msg_type == 0x01))
        .sub(0x84, &Tlv::new().sub(0x8C, &list))
        .str(0x11, "com.android.incallui")
        .str(0x12, "call")
        .u32(0x15, unix_secs as u32)
        .empty(0x18)
        .str(0x19, &format!("0|com.android.incallui|{id}||0"))
        .u32(0x1A, id)
        .str(0x1B, "default");
    if msg_type == 0x01 {
        t = t.u8(0x1C, 0);
    }
    t.u64(0x32, unix_ms)
}

/// Builds a Watch D3 `02/06` notification-delete TLV (`deleteMessageToTlv`).
pub fn build_delete_notification(id: u32) -> Tlv {
    Tlv::new().u32(0x01, id)
}

/// Builds a `0x34/0x01` Huawei P2P command (`cmdId = 2`) addressed to `in.huawei.NotificationAppIcon`.
pub fn build_p2p_icon_packet(seq: u16, json: &[u8]) -> Tlv {
    Tlv::new()
        .u8(0x01, 2)
        .u16(0x02, seq)
        .str(0x03, P2P_ICON_SRC_PKG)
        .str(0x04, P2P_ICON_DST_PKG)
        .str(0x05, P2P_ICON_SRC_FP)
        .str(0x06, P2P_ICON_DST_FP)
        .add(0x07, json.to_vec())
}

/// Deterministic 8-char lowercase hex hash for Huawei `NotificationAppIcon` cache keys (`appInfoHash`).
pub fn p2p_icon_hash(pkg: &str, bgra: &[u8]) -> String {
    let mut h: u32 = 0x811C_9DC5;
    for &b in pkg.as_bytes().iter().chain(bgra.iter()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// Step 1 (`msgType: 6001, retCode: 10000`): asks Watch D3 if it needs the icon for `pkg`.
pub fn build_p2p_icon_query_json(pkg: &str, app_name: &str, hash: &str) -> Vec<u8> {
    let short_name: String = app_name.trim().chars().take(32).collect();
    format!(
        "{{\"msgType\":6001,\"msgBody\":{{\"appInfoHash\":\"{}\",\"appPkgName\":\"{}\",\"appName\":\"{}\",\"retCode\":10000}}}}",
        json_escape(hash),
        json_escape(pkg),
        json_escape(&short_name),
    )
    .into_bytes()
}

/// Step 3 (`msgType: 6002`): tells Watch D3 that the `.bin` icon transfer finished (or failed).
pub fn build_p2p_icon_result_json(pkg: &str, hash: &str, ret_code: i64) -> Vec<u8> {
    format!(
        "{{\"msgType\":6002,\"msgBody\":{{\"appPkgName\":\"{}\",\"retCode\":{ret_code},\"appInfoHash\":\"{}\"}}}}",
        json_escape(pkg),
        json_escape(hash),
    )
    .into_bytes()
}

/// Builds the exact `.bin` upload filename expected by Watch D3 `NotificationAppIcon`:
/// `<8hex>_<pkgWithoutDots>_<iconType>.bin` (`10001 -> 1`, `10002 -> 2`, `10003 -> 3`).
pub fn p2p_icon_filename(hash: &str, pkg: &str, req_ret_code: i64) -> String {
    let icon_type = match req_ret_code {
        10001 => 1,
        10003 => 3,
        _ => 2,
    };
    let clean_pkg: String = pkg.chars().filter(|&c| c != '.').collect();
    format!("{hash}_{clean_pkg}_{icon_type}.bin")
}

/// Maps a Watch D3 icon request code (`10001/10002/10003`) to its upload-complete `msgType: 6002` code.
pub const fn p2p_icon_done_code(req_ret_code: i64) -> i64 {
    match req_ret_code {
        10001 => 10006,
        10003 => 10008,
        _ => 10007,
    }
}

pub fn build_app_switches(pkgs: &[&str]) -> Tlv {
    let mut outer = Tlv::new();
    for &p in pkgs {
        outer = outer.sub(0x82, &Tlv::new().str(0x03, p).u8(0x04, 1));
    }
    Tlv::new().sub(0x81, &outer)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveWeather {
    pub city: String,
    pub temp_c: i8,
    pub low_c: i8,
    pub high_c: i8,
    pub humidity: u8,
    pub wind_kmh: u8,
    pub icon: u8,
    /// `(unix_ts, temp_c, icon)` for up to 24 upcoming hours.
    pub hourly: Vec<(u32, i8, u8)>,
    /// `(unix_ts, high_c, low_c, icon)` for up to 8 upcoming days.
    pub daily: Vec<(u32, i8, i8, u8)>,
}

pub fn build_weather_current_live(w: &LiveWeather, now: u32) -> Tlv {
    let c: String = w.city.chars().take(WEATHER_CITY_CHARS).collect();
    Tlv::new()
        .sub(0x81, &Tlv::new().u8(0x02, w.icon).u16(0x03, (8u16 << 8) | 2))
        .sub(0x85, &Tlv::new().u8(0x06, w.low_c as u8).u8(0x07, w.high_c as u8))
        .u16(0x04, u16::from(w.wind_kmh.max(1)))
        .str(0x08, &c)
        .u8(0x09, w.temp_c as u8)
        .u8(0x0A, 0)
        .u16(0x0B, 25)
        .u32(0x0C, now)
        .str(0x0E, "Nyades Pulse")
        .u8(0x0F, 2)
        .u8(0x10, w.humidity.min(100))
        .u32(0x11, 10)
        .u32(0x12, i32::from(w.temp_c) as u32)
}

pub fn build_weather_forecast_live(w: &LiveWeather, now: u32) -> Tlv {
    let base_hr = (now / 3600) * 3600;
    let mut hrs = Tlv::new();
    for h in 0..24usize {
        let (ts, ht, ic) = w.hourly.get(h).copied().unwrap_or_else(|| {
            let delta = if (10..=16).contains(&h) { 2 } else { -1 };
            (base_hr + (h as u32) * 3600, w.temp_c.saturating_add(delta), w.icon)
        });
        hrs = hrs.sub(
            0x82,
            &Tlv::new().u32(0x03, ts).u8(0x04, ic).u8(0x05, ht as u8).u8(0x06, 0).u8(0x07, 2),
        );
    }
    let mut days = Tlv::new();
    for d in 0..8usize {
        let (ts, hi, lo, ic) = w
            .daily
            .get(d)
            .copied()
            .unwrap_or((now + (d as u32) * 86_400, w.high_c, w.low_c, w.icon));
        days = days.sub(
            0x91,
            &Tlv::new().u32(0x12, ts).u8(0x13, ic).u8(0x14, hi as u8).u8(0x15, lo as u8).u8(0x1E, 5),
        );
    }
    Tlv::new().sub(0x81, &hrs).sub(0x90, &days)
}

pub fn build_time_sync(now: u32, tz_secs: i32) -> Tlv {
    let q = tz_secs / 900;
    let hrs = q / 4;
    let rem = (q % 4).unsigned_abs() as u8;
    let hi = if hrs >= 0 { hrs as u8 } else { (128 + (-hrs)) as u8 };
    Tlv::new().u32(0x01, now).add(0x02, vec![hi, rem * 15])
}

pub fn build_music_info(artist: &str, title: &str, playing: bool) -> Tlv {
    let a: String = artist.chars().take(80).collect();
    let t: String = title.chars().take(80).collect();
    Tlv::new().str(0x01, &a).str(0x02, &t).u8(0x03, if playing { 3 } else { 2 }).u8(0x04, 100).u8(0x05, 50)
}

/// Verified Huawei Watch D3 Gallery Photo (`2183837713`) & Video (`2183837673`) corner widget complication.
/// Exact option IDs from Watch D3's official `watch_face_config.xml` (`0x91 -> 0x92` for Photo, `0x95 -> 0x96` for Video).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GalleryWidget {
    #[default]
    None,
    HeartRate,
    Steps,
    Battery,
    Weather,
    Calories,
    SpO2,
    Stress,
    Stand,
    Date,
    BloodPressure,
}

impl GalleryWidget {
    pub const ALL: [Self; 11] = [
        Self::None,
        Self::HeartRate,
        Self::Steps,
        Self::Battery,
        Self::Weather,
        Self::Calories,
        Self::SpO2,
        Self::Stress,
        Self::Stand,
        Self::Date,
        Self::BloodPressure,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::HeartRate => "hr",
            Self::Steps => "steps",
            Self::Battery => "bat",
            Self::Weather => "weather",
            Self::Calories => "cal",
            Self::SpO2 => "spo2",
            Self::Stress => "stress",
            Self::Stand => "stand",
            Self::Date => "date",
            Self::BloodPressure => "bp",
        }
    }

    pub fn from_key(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|w| w.key().eq_ignore_ascii_case(s.trim()))
            .unwrap_or(Self::None)
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::HeartRate => "HR",
            Self::Steps => "Steps",
            Self::Battery => "Battery",
            Self::Weather => "Weather",
            Self::Calories => "Calories",
            Self::SpO2 => "SpO2",
            Self::Stress => "Stress",
            Self::Stand => "Stand",
            Self::Date => "Date",
            Self::BloodPressure => "BP",
        }
    }

    pub const fn preview(self) -> &'static str {
        match self {
            Self::None => "",
            Self::HeartRate => "♥ 76",
            Self::Steps => "4,280",
            Self::Battery => "93%",
            Self::Weather => "14°C",
            Self::Calories => "320",
            Self::SpO2 => "98%",
            Self::Stress => "34",
            Self::Stand => "8/12",
            Self::Date => "Dec 8",
            Self::BloodPressure => "118/76",
        }
    }

    /// Official Watch D3 container-1 base option index (`value_type`: 1=Steps, 2=HR, 3=Cal, 6=Bat, 9/243=Weather,
    /// 15=SpO2, 16=Stand, 26=Stress, 502=Date, 1168=BloodPressure).
    const fn base_option(self) -> u8 {
        match self {
            Self::None => 0,
            Self::BloodPressure => 1,
            Self::Weather => 2,
            Self::SpO2 => 3,
            Self::Steps => 5,
            Self::HeartRate => 6,
            Self::Stress => 7,
            Self::Calories => 8,
            Self::Stand => 12,
            Self::Battery => 15,
            Self::Date => 21,
        }
    }

    /// Maps this widget to one of the 4 Watch D3 corner containers (`1=TL, 2=TR, 3=BL, 4=BR`, stride `+24`).
    pub const fn option_for_container(self, container: u8) -> u8 {
        let base = self.base_option();
        if base == 0 || container == 0 || container > 4 {
            0
        } else {
            (container - 1) * 24 + base
        }
    }

    /// Decodes a Watch D3 container option ID (`0..=96`) back to its `GalleryWidget`.
    pub const fn from_option(opt: u8) -> Self {
        if opt == 0 {
            return Self::None;
        }
        match ((opt - 1) % 24) + 1 {
            1 => Self::BloodPressure,
            2 => Self::Weather,
            3 => Self::SpO2,
            5 => Self::Steps,
            6 => Self::HeartRate,
            7 => Self::Stress,
            8 => Self::Calories,
            12 => Self::Stand,
            15 => Self::Battery,
            21 => Self::Date,
            _ => Self::None,
        }
    }
}

/// Complete Watch D3 native clock + 4-corner widget layout shared by Photo (`2183837713`) and Video (`2183837673`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchFaceLayout {
    pub style: u8,         // 1..=10 (official watch_face_config.xml timeStyles)
    pub font: u8,          // 1..=8  (official fontStyles)
    pub size: u8,          // 1=S, 2=M, 3=L (clamped by style)
    pub pos: u8,           // 1=Top, 2=Bottom, 3=Left, 4=Right, 6=TL, 7=TR, 8=BL, 9=BR
    pub color: String,     // "#FFRRGGBB" or "#01FFFFFF"
    pub wrist_switch: bool,
    pub widgets: [GalleryWidget; 4], // [TL, TR, BL, BR]
}

impl Default for WatchFaceLayout {
    fn default() -> Self {
        Self {
            style: 2,
            font: 1,
            size: 1,
            pos: 1,
            color: "#FFFFFFFF".into(),
            wrist_switch: false,
            widgets: [
                GalleryWidget::HeartRate,
                GalleryWidget::Battery,
                GalleryWidget::Steps,
                GalleryWidget::Weather,
            ],
        }
    }
}

impl WatchFaceLayout {
    /// Exact `available_size_position` positions from Watch D3's `config_2183837713.xml` & `config_2183837673.xml`.
    pub const fn valid_positions(style: u8) -> &'static [u8] {
        match style {
            1 | 8 | 9 => &[3, 4],
            3 | 4 => &[6, 7, 8, 9],
            _ => &[1, 2],
        }
    }

    /// Exact `available_size` sizes from Watch D3's `config_2183837713.xml` & `config_2183837673.xml`.
    pub const fn valid_sizes(style: u8) -> &'static [u8] {
        match style {
            7 | 10 => &[1, 2],
            _ => &[1, 2, 3],
        }
    }

    pub const fn style_name(style: u8) -> &'static str {
        match style {
            1 => "Vert Split",
            3 => "Compact",
            4 => "Bold Stack",
            5 => "Wide",
            6 => "Editorial",
            7 => "Panoramic",
            8 => "Vert Tall",
            9 => "Vert Bold",
            10 => "Minimal",
            // 2 and fallback
            _ => "Classic",
        }
    }

    pub const fn pos_name(pos: u8) -> &'static str {
        match pos {
            2 => "Bottom",
            3 => "Left",
            4 => "Right",
            6 => "Top-L",
            7 => "Top-R",
            8 => "Bot-L",
            9 => "Bot-R",
            // 1 and fallback
            _ => "Top",
        }
    }

    pub fn normalized(&self) -> Self {
        let style = self.style.clamp(1, 10);
        let font = self.font.clamp(1, 8);
        let vs = Self::valid_sizes(style);
        let size = if vs.contains(&self.size) { self.size } else { vs.first().copied().unwrap_or(1) };
        let vp = Self::valid_positions(style);
        let pos = if vp.contains(&self.pos) { self.pos } else { vp.first().copied().unwrap_or(1) };
        let color = if self.color.starts_with('#') && self.color.len() == 9 {
            self.color.clone()
        } else {
            "#FFFFFFFF".into()
        };
        Self { style, font, size, pos, color, wrist_switch: self.wrist_switch, widgets: self.widgets }
    }

    pub const fn corner_pairs(&self) -> [(u8, u8); 4] {
        [
            (1, self.widgets[0].option_for_container(1)),
            (2, self.widgets[1].option_for_container(2)),
            (3, self.widgets[2].option_for_container(3)),
            (4, self.widgets[3].option_for_container(4)),
        ]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GalleryPhoto {
    pub index: u8,
    pub name: String,
    pub layout: u8,
    pub color: String,
}

pub fn parse_gallery_photos(tlv: &Tlv) -> (u8, Vec<GalleryPhoto>) {
    let max_n = tlv.get_u64(0x01).unwrap_or(20) as u8;
    let Some(outer) = tlv.get(0x84).and_then(Tlv::parse) else {
        return (max_n, Vec::new());
    };
    let list = outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x85)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let name = it.get_str(0x07);
            let layout = it.get_u64(0x0C).unwrap_or(1) as u8;
            (!name.is_empty()).then(|| GalleryPhoto {
                index: it.get_u64(0x06).unwrap_or(0) as u8,
                name,
                layout,
                color: {
                    let c = it.get_str(0x0F);
                    if c.is_empty() { "#01FFFFFF".into() } else { c }
                },
            })
        })
        .collect();
    (max_n, list)
}

/// Reads Watch D3's 4 corner widget slots (`0x93 -> 0x94 { 0x15, 0x16 }` in `27/08`, `0x95 -> 0x96 { 0x17, 0x18 }` in `27/0F`).
pub fn parse_corner_widgets(tlv: &Tlv, list_tag: u8, item_tag: u8, c_tag: u8, o_tag: u8) -> [(u8, u8); 4] {
    let mut out = [(1u8, 0u8), (2, 0), (3, 0), (4, 0)];
    let Some(outer) = tlv.get(list_tag).and_then(Tlv::parse) else {
        return out;
    };
    for (t, v) in outer.items {
        if t == item_tag
            && let Some(it) = Tlv::parse(&v)
            && let Some(c) = it.get_u64(c_tag)
            && (1..=4).contains(&c)
            && let Some(slot) = out.get_mut((c - 1) as usize)
        {
            slot.1 = it.get_u64(o_tag).unwrap_or(0) as u8;
        }
    }
    out
}

pub fn parse_gallery_layout(tlv: &Tlv) -> WatchFaceLayout {
    let pairs = parse_corner_widgets(tlv, 0x93, 0x94, 0x15, 0x16);
    let first = tlv
        .get(0x84)
        .and_then(Tlv::parse)
        .and_then(|o| o.get(0x85).and_then(Tlv::parse));
    let style = first.as_ref().and_then(|f| f.get_u64(0x0E)).or_else(|| tlv.get_u64(0x09)).unwrap_or(2) as u8;
    let pos = first.as_ref().and_then(|f| f.get_u64(0x0C)).or_else(|| tlv.get_u64(0x08)).unwrap_or(1) as u8;
    let font = first.as_ref().and_then(|f| f.get_u64(0x19)).unwrap_or(1) as u8;
    let size = first.as_ref().and_then(|f| f.get_u64(0x29)).unwrap_or(1) as u8;
    let color = first.as_ref().map_or_else(|| "#FFFFFFFF".into(), |f| f.get_str(0x0F));
    let wrist_switch = tlv.get_u64(0x11).unwrap_or(0) != 0;
    WatchFaceLayout {
        style,
        font,
        size,
        pos,
        color,
        wrist_switch,
        widgets: [
            GalleryWidget::from_option(pairs[0].1),
            GalleryWidget::from_option(pairs[1].1),
            GalleryWidget::from_option(pairs[2].1),
            GalleryWidget::from_option(pairs[3].1),
        ],
    }
    .normalized()
}

pub fn parse_video_layout(tlv: &Tlv) -> WatchFaceLayout {
    let pairs = parse_corner_widgets(tlv, 0x95, 0x96, 0x17, 0x18);
    let first = tlv
        .get(0x83)
        .and_then(Tlv::parse)
        .and_then(|o| o.get(0x84).and_then(Tlv::parse));
    let style = first.as_ref().and_then(|f| f.get_u64(0x10)).or_else(|| tlv.get_u64(0x0B)).unwrap_or(2) as u8;
    let pos = first.as_ref().and_then(|f| f.get_u64(0x14)).or_else(|| tlv.get_u64(0x0A)).unwrap_or(1) as u8;
    let font = first.as_ref().and_then(|f| f.get_u64(0x11)).unwrap_or(1) as u8;
    let size = first.as_ref().and_then(|f| f.get_u64(0x12)).unwrap_or(1) as u8;
    let color = first.as_ref().map_or_else(|| "#FFFFFFFF".into(), |f| f.get_str(0x13));
    let wrist_switch = tlv.get_u64(0x0D).unwrap_or(0) != 0;
    WatchFaceLayout {
        style,
        font,
        size,
        pos,
        color,
        wrist_switch,
        widgets: [
            GalleryWidget::from_option(pairs[0].1),
            GalleryWidget::from_option(pairs[1].1),
            GalleryWidget::from_option(pairs[2].1),
            GalleryWidget::from_option(pairs[3].1),
        ],
    }
    .normalized()
}

/// Builds exact Huawei Health `DiyWatchFaceDeviceService.makeNewPhotoInfoCommand` (`27/09`) TLV.
/// Supports all 10 Watch D3 clock styles, 8 fonts, 3 sizes, 9 positions, custom `#FFRRGGBB` color,
/// wrist-raise screen switching (`0x0F`), 4 independent corner widgets (`0x91 -> 0x92`), multi-photo add, and real delete.
pub fn build_gallery_save(photos: &[GalleryPhoto], layout: &WatchFaceLayout) -> Tlv {
    let l = layout.normalized();
    let mut bg_list = Tlv::new();
    for (i, ph) in photos.iter().enumerate() {
        let bg = Tlv::new()
            .u8(0x04, i as u8)
            .str(0x05, &ph.name)
            .u8(0x0A, l.pos)
            .u8(0x0B, 0)
            .u8(0x0C, l.style)
            .str(0x0D, &l.color)
            .str(0x0E, "#00000000")
            .u8(0x29, l.size)
            .u8(0x15, l.style)
            .u8(0x16, l.font)
            .u8(0x17, l.pos)
            .u8(0x1C, 0);
        bg_list = bg_list.sub(0x83, &bg);
    }
    let mut w_list = Tlv::new();
    for (cidx, opt) in l.corner_pairs() {
        w_list = w_list.sub(0x92, &Tlv::new().u8(0x13, cidx).u8(0x14, opt));
    }
    let opt_sel = Tlv::new()
        .sub(0x9E, &Tlv::new().u8(0x1F, 0))
        .sub(0x9E, &Tlv::new().u8(0x1F, 0));
    Tlv::new()
        .u8(0x01, photos.len() as u8)
        .sub(0x82, &bg_list)
        .u8(0x06, l.pos)
        .u8(0x07, l.style)
        .u8(0x09, 0)
        .u8(0x0F, u8::from(l.wrist_switch))
        .u8(0x10, 1)
        .sub(0x91, &w_list)
        .u8(0x1C, 0)
        .sub(0x9D, &opt_sel)
}

/// Video Watch Face slot (`27/0F` read / `27/10` save on Watch D3 `2183837673`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GalleryVideo {
    pub index: u8,
    pub mp4: String,
    pub kind: u8, // 1 = built-in preset, 2 = custom user video
    pub png: String,
    pub hidden: bool, // tag 0x09: 1 = hidden/disabled ROM preset, 0 = active/shown
    pub style: u8,
    pub pos: u8,
    pub color: String,
}

impl GalleryVideo {
    pub fn is_custom(&self) -> bool {
        !self.mp4.starts_with("A100_")
    }
}

pub fn parse_gallery_videos(tlv: &Tlv) -> (u8, Vec<GalleryVideo>) {
    let max_n = tlv.get_u64(0x01).unwrap_or(11) as u8;
    let Some(outer) = tlv.get(0x83).and_then(Tlv::parse) else {
        return (max_n, Vec::new());
    };
    let list = outer
        .items
        .into_iter()
        .filter(|(t, _)| *t == 0x84)
        .filter_map(|(_, v)| Tlv::parse(&v))
        .filter_map(|it| {
            let mp4 = it.get_str(0x06);
            (!mp4.is_empty()).then(|| GalleryVideo {
                index: it.get_u64(0x05).unwrap_or(1) as u8,
                mp4,
                kind: it.get_u64(0x07).unwrap_or(1) as u8,
                png: it.get_str(0x08),
                hidden: it.get_u64(0x09).unwrap_or(0) != 0,
                style: it.get_u64(0x10).unwrap_or(2) as u8,
                pos: it.get_u64(0x14).unwrap_or(1) as u8,
                color: {
                    let c = it.get_str(0x13);
                    if c.is_empty() { "#FFFFFFFF".into() } else { c }
                },
            })
        })
        .collect();
    (max_n, list)
}

/// Builds exact Huawei Health `VideoWatchFaceDeviceService.sendWatchVideoInfoCommand` (`27/10`) TLV.
/// Sets `0x01 = videos.len()`, empty `0x08 = ""` preview strings, full style/font/size/pos/color/wristSwitch,
/// and `0x95 -> 0x96` 4-corner widget containers matching Watch D3 `2183837673`.
pub fn build_video_save(videos: &[GalleryVideo], layout: &WatchFaceLayout) -> Tlv {
    let l = layout.normalized();
    let mut list = Tlv::new();
    for (i, v) in videos.iter().enumerate() {
        let it = Tlv::new()
            .u8(0x05, (i + 1) as u8)
            .str(0x06, &v.mp4)
            .u8(0x07, v.kind)
            .str(0x08, "")
            .u8(0x09, u8::from(v.hidden))
            .u8(0x10, l.style)
            .u8(0x11, l.font)
            .u8(0x12, l.size)
            .str(0x13, &l.color)
            .u8(0x14, l.pos);
        list = list.sub(0x84, &it);
    }
    let mut w_list = Tlv::new();
    for (cidx, opt) in l.corner_pairs() {
        w_list = w_list.sub(0x96, &Tlv::new().u8(0x17, cidx).u8(0x18, opt));
    }
    Tlv::new()
        .sub(0x83, &list)
        .u8(0x01, videos.len() as u8)
        .u8(0x02, 1)
        .u8(0x0A, l.pos)
        .u8(0x0B, l.style)
        .u8(0x0C, 0)
        .u8(0x0F, u8::from(l.wrist_switch))
        .sub(0x95, &w_list)
}

/// Encodes `w × h` BGRA pixels into Huawei escape-code RLE `.bin` matching Watch D3 firmware:
/// - `option = 0`: 32-bit BGRA (`45 23 88 88`, escape `89 67 45 23` + BGRA + `u32` LE run)
/// - `option = 1`: 24-bit BGR (`45 23 88 08`, escape `89 67 45` + BGR + 24-bit LE run)
/// - `option = 2`: 16-bit RGB565 (`45 23 65 F5`, escape `89 67` + RGB565 + `u16` LE run)
pub fn encode_photo_bin(width: u16, height: u16, bgra: &[u8], option: i32) -> Vec<u8> {
    let (magic, escape, bpp, max_run): ([u8; 4], &[u8], usize, usize) = match option {
        0 => ([0x45, 0x23, 0x88, 0x88], &[0x89, 0x67, 0x45, 0x23], 4, u32::MAX as usize),
        2 => ([0x45, 0x23, 0x65, 0xF5], &[0x89, 0x67], 2, usize::from(u16::MAX)),
        _ => ([0x45, 0x23, 0x88, 0x08], &[0x89, 0x67, 0x45], 3, 0x00FF_FFFF),
    };
    let count = usize::from(width) * usize::from(height);
    let mut raw = Vec::with_capacity(count * bpp);
    let (pixels, _) = bgra.as_chunks::<4>();
    for &[blue, green, red, alpha] in pixels.iter().take(count) {
        let premul = |c: u8| -> u8 {
            if alpha == 255 {
                c
            } else {
                ((u16::from(c) * u16::from(alpha)) / 255) as u8
            }
        };
        match bpp {
            4 => raw.extend_from_slice(&[blue, green, red, alpha]),
            2 => {
                let (r, g, b) = (premul(red), premul(green), premul(blue));
                let rgb565 = ((u16::from(r) & 0xF8) << 8)
                    | ((u16::from(g) & 0xFC) << 3)
                    | (u16::from(b) >> 3);
                raw.extend_from_slice(&rgb565.to_le_bytes());
            }
            _ => raw.extend_from_slice(&[premul(blue), premul(green), premul(red)]),
        }
    }
    let mut out = Vec::with_capacity(raw.len() + 8);
    out.extend_from_slice(&magic);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    let mut i = 0usize;
    while i < count {
        let Some(cur) = raw.get(i * bpp..(i + 1) * bpp) else { break };
        let mut run = 1usize;
        while run < max_run
            && i + run < count
            && raw.get((i + run) * bpp..(i + run + 1) * bpp) == Some(cur)
        {
            run += 1;
        }
        if run >= 4 || cur == escape {
            out.extend_from_slice(escape);
            out.extend_from_slice(cur);
            let cnt_le = (run as u32).to_le_bytes();
            if let Some(cnt_slice) = cnt_le.get(..bpp) {
                out.extend_from_slice(cnt_slice);
            }
        } else {
            for _ in 0..run {
                out.extend_from_slice(cur);
            }
        }
        i += run;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    use crate::crypto::{aes_cbc_decrypt, aes_cbc_encrypt, aes_gcm_decrypt, aes_gcm_encrypt, hkdf_sha256, hmac_sha256, sha256};

    #[test]
    fn crypto_gcm_12_and_16_byte_nonces_and_vectors() {
        let key = [0x42u8; 32];
        let msg = b"Huawei Watch D3 Notification & LinkLayer AES-GCM test payload (>16B)";
        for nlen in [12usize, 16usize] {
            let nonce = vec![0xABu8; nlen];
            let ct = aes_gcm_encrypt(&key, &nonce, msg, b"aad").ok();
            assert!(ct.is_some());
            if let Some(c) = ct {
                assert_eq!(aes_gcm_decrypt(&key, &nonce, &c, b"aad").ok().as_deref(), Some(&msg[..]));
            }
        }
        let iv = [0x11u8; 16];
        if let Ok(cbc) = aes_cbc_encrypt(&key[..16], &iv, msg) {
            assert_eq!(aes_cbc_decrypt(&key[..16], &iv, &cbc).ok().as_deref(), Some(&msg[..]));
        }
        assert_eq!(
            crypto::hex_encode(&sha256(b"abc").unwrap_or([0; 32])),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert!(hmac_sha256(b"key", b"data").is_ok());
        assert_eq!(hkdf_sha256(b"ikm", b"salt", b"info", 32).map(|v| v.len()), Ok(32));
    }

    #[test]
    fn framing_notif_weather_and_rle_roundtrip() {
        let notif = build_notification(301, NotifStyle::Sms, None, "Nyades Pulse", "Hello Watch D3!", 1_796_697_900, 1_796_697_900_000);
        assert_eq!(notif.get_u64(0x02), Some(0x02)); // SMS banner type
        assert_eq!(notif.get_str(0x12), "msg");
        let app_n = build_notification(302, NotifStyle::Telegram, Some("Telegram Desktop"), "Nyades Pulse", "TG Alert", 1_796_697_900, 1_796_697_900_000);
        assert_eq!(app_n.get_u64(0x02), Some(0x7F));
        assert_eq!(app_n.get_str(0x11), "org.telegram.messenger");
        let silent_n = build_notification(303, NotifStyle::Silent, None, "Nyades Pulse", "Quiet", 1_796_697_900, 1_796_697_900_000);
        assert!(silent_n.get(0x12).is_none());
        let frames = serialize_sliced(0x02, 0x01, &notif.serialize(), 64);
        assert!(frames.len() >= 2);
        let mut p = PacketParser::default();
        let mut got = Vec::new();
        for f in frames {
            got.extend(p.feed(&f));
        }
        assert_eq!(got.len(), 1);
        assert_eq!(got.first().map(|x| (x.sid, x.cid)), Some((0x02, 0x01)));

        let lw = LiveWeather { city: "Moscow".into(), temp_c: 18, low_c: 14, high_c: 21, humidity: 55, wind_kmh: 10, icon: 0, hourly: Vec::new(), daily: Vec::new() };
        let cur_w = build_weather_current_live(&lw, 1_796_697_900);
        assert_eq!(cur_w.get_str(0x08), "Moscow");
        let fc = build_weather_forecast_live(&lw, 1_796_697_900);
        assert!(fc.get(0x81).is_some() && fc.get(0x90).is_some());

        // Verify Huawei escape-code RLE (BGR24 45 23 88 08 + BGRA32 45 23 88 88), including literal escape pixel
        let mut bgra = Vec::new();
        for _ in 0..5 { bgra.extend_from_slice(&[0x10, 0x20, 0x30, 0xFF]); } // run of 5 -> RLE escaped
        bgra.extend_from_slice(&[0x89, 0x67, 0x45, 0x23]);                   // literal escape color -> must escape!
        for _ in 0..2 { bgra.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0xFF]); } // run of 2 -> literal
        let b24 = encode_photo_bin(4, 2, &bgra, 1);
        assert_eq!(b24.get(..8), Some(&[0x45, 0x23, 0x88, 0x08, 4, 0, 2, 0][..]));
        // Run of 5 => [89 67 45] [10 20 30] [05 00 00]
        assert_eq!(b24.get(8..17), Some(&[0x89, 0x67, 0x45, 0x10, 0x20, 0x30, 5, 0, 0][..]));
        let b32 = encode_photo_bin(4, 2, &bgra, 0);
        assert_eq!(b32.get(..8), Some(&[0x45, 0x23, 0x88, 0x88, 4, 0, 2, 0][..]));
        // Run of 5 => [89 67 45 23] [10 20 30 FF] [05 00 00 00]
        assert_eq!(b32.get(8..20), Some(&[0x89, 0x67, 0x45, 0x23, 0x10, 0x20, 0x30, 0xFF, 5, 0, 0, 0][..]));
        // Literal escape pixel => [89 67 45 23] [89 67 45 23] [01 00 00 00]
        assert_eq!(b32.get(20..32), Some(&[0x89, 0x67, 0x45, 0x23, 0x89, 0x67, 0x45, 0x23, 1, 0, 0, 0][..]));
    }

    #[test]
    fn p2p_icon_builders_and_builtin_list() {
        assert!(BUILTIN_NOTIF_PACKAGES.len() >= 27);
        let h = p2p_icon_hash("com.nyades.win.powershell", &[1, 2, 3, 255]);
        assert_eq!(h.len(), 8);
        assert_eq!(
            p2p_icon_filename(&h, "com.nyades.win.powershell", 10002),
            format!("{h}_comnyadeswinpowershell_2.bin")
        );
        assert_eq!(p2p_icon_done_code(10001), 10006);
        assert_eq!(p2p_icon_done_code(10002), 10007);
        assert_eq!(p2p_icon_done_code(10003), 10008);
        let qj = build_p2p_icon_query_json("com.nyades.win.powershell", "PowerShell", &h);
        assert_eq!(json_i64(&qj, "msgType"), Some(6001));
        assert_eq!(json_i64(&qj, "retCode"), Some(10000));
        assert_eq!(json_str(&qj, "appPkgName").as_deref(), Some("com.nyades.win.powershell"));
        let rj = build_p2p_icon_result_json("com.nyades.win.powershell", &h, 10007);
        assert_eq!(json_i64(&rj, "msgType"), Some(6002));
        assert_eq!(json_i64(&rj, "retCode"), Some(10007));
        let pkt_tlv = build_p2p_icon_packet(7, &qj);
        assert_eq!(pkt_tlv.get_u64(0x01), Some(2));
        assert_eq!(pkt_tlv.get_u64(0x02), Some(7));
        assert_eq!(pkt_tlv.get_str(0x04), P2P_ICON_DST_PKG);
        let call_on = build_call_state(401, 0x01, 1_796_697_900, 1_796_697_900_000);
        assert_eq!(call_on.get_u64(0x02), Some(0x01));
        assert_eq!(call_on.get_u64(0x03), Some(1));
        assert_eq!(call_on.get_u64(0x1C), Some(0));
        let call_off = build_call_state(401, 0x0D, 1_796_697_905, 1_796_697_905_000);
        assert_eq!(call_off.get_u64(0x02), Some(0x0D));
        assert_eq!(call_off.get_u64(0x03), Some(0));
        assert!(call_off.get(0x84).is_some());
        assert_eq!(build_delete_notification(401).get_u64(0x01), Some(401));
    }

    #[test]
    fn settings_keep_notification_preference_across_restarts() {
        let mut s = Settings::default();
        s.theme.index = 4;
        s.watch.weather_city = "Tokyo".into();
        s.watch.weather_temp_c = 7;
        let rt = Settings::parse(&s.serialize());
        assert_eq!(rt.theme.index, 4);
        assert_eq!(rt.watch.weather_city, "Tokyo");
        assert_eq!(rt.watch.weather_temp_c, 7);
        assert!(!rt.watch.flags.has(crate::config::WatchFlags::WIN_NOTIFS));
        // Existing legacy flags are retained, but do not grant new access.
        let legacy = Settings::parse("watch_flags=118\n");
        assert!(!legacy.watch.flags.has(crate::config::WatchFlags::WIN_NOTIFS));
        let enabled = Settings::parse("watch_flags=118\nwin_notifs=1\n");
        assert!(enabled.watch.flags.has(crate::config::WatchFlags::WIN_NOTIFS));
        // Explicit win_notifs=0 stays OFF across restarts
        let off = Settings::parse("watch_flags=118\nwin_notifs=0\n");
        assert!(!off.watch.flags.has(crate::config::WatchFlags::WIN_NOTIFS));
        // All ten production pages are exercised without disk or GUI in ui::production_tests.
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn gallery_and_video_apk_wire_spec() {
        let photos = vec![
            GalleryPhoto { index: 0, name: "a.png".into(), layout: 1, color: "#01FFFFFF".into() },
            GalleryPhoto { index: 1, name: "b.png".into(), layout: 2, color: "#01FFFFFF".into() },
        ];
        let layout = WatchFaceLayout {
            style: 3,
            font: 4,
            size: 2,
            pos: 6,
            color: "#FF6CB8FF".into(),
            wrist_switch: true,
            widgets: [GalleryWidget::HeartRate, GalleryWidget::Battery, GalleryWidget::Steps, GalleryWidget::Weather],
        };
        let p_tlv = build_gallery_save(&photos, &layout);
        assert_eq!(p_tlv.get_u64(0x01), Some(2));
        assert_eq!(p_tlv.get_u64(0x06), Some(6));
        assert_eq!(p_tlv.get_u64(0x07), Some(3));
        assert_eq!(p_tlv.get_u64(0x0F), Some(1));
        assert!(p_tlv.get(0x91).is_some());
        assert!(p_tlv.get(0x9D).is_some());
        assert_eq!(parse_corner_widgets(&p_tlv, 0x91, 0x92, 0x13, 0x14), [(1, 6), (2, 39), (3, 53), (4, 74)]);
        if let Some(bg_outer) = p_tlv.get(0x82).and_then(Tlv::parse)
            && let Some(first) = bg_outer.get(0x83).and_then(Tlv::parse)
        {
            assert_eq!(first.get_u64(0x15), Some(3));
            assert_eq!(first.get_u64(0x16), Some(4));
            assert_eq!(first.get_u64(0x17), Some(6));
            assert_eq!(first.get_u64(0x29), Some(2));
            assert_eq!(first.get_str(0x0D), "#FF6CB8FF");
            assert!(first.get(0x18).is_none() && first.get(0x1B).is_none());
        }

        let vids = vec![
            GalleryVideo { index: 1, mp4: "20261208120000.mp4".into(), kind: 2, png: "ignored.png".into(), hidden: false, style: 2, pos: 1, color: "#FFFFFFFF".into() },
            GalleryVideo { index: 2, mp4: "A100_163.mp4".into(), kind: 1, png: String::new(), hidden: true, style: 2, pos: 1, color: "#FFFFFFFF".into() },
        ];
        let v_layout = WatchFaceLayout {
            style: 5,
            font: 3,
            size: 2,
            pos: 2,
            color: "#FFFFB554".into(),
            wrist_switch: true,
            widgets: [GalleryWidget::SpO2, GalleryWidget::Stress, GalleryWidget::BloodPressure, GalleryWidget::Date],
        };
        let v_tlv = build_video_save(&vids, &v_layout);
        assert_eq!(v_tlv.get_u64(0x01), Some(2));
        assert_eq!(v_tlv.get_u64(0x02), Some(1));
        assert_eq!(v_tlv.get_u64(0x0A), Some(2));
        assert_eq!(v_tlv.get_u64(0x0B), Some(5));
        assert_eq!(v_tlv.get_u64(0x0F), Some(1));
        assert_eq!(parse_corner_widgets(&v_tlv, 0x95, 0x96, 0x17, 0x18), [(1, 3), (2, 31), (3, 49), (4, 93)]);
        if let Some(v_outer) = v_tlv.get(0x83).and_then(Tlv::parse)
            && let Some(v0) = v_outer.get(0x84).and_then(Tlv::parse)
        {
            assert_eq!(v0.get_str(0x08), "");
            assert_eq!(v0.get_u64(0x10), Some(5));
            assert_eq!(v0.get_u64(0x11), Some(3));
            assert_eq!(v0.get_str(0x13), "#FFFFB554");
        }
    }
}
