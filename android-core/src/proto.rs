//! Huawei LinkLayer v2 framing, TLV codec, health/HR/fitness/alarm/face parsers,
//! command builders, and Watch D3 BGR24/BGRA32 RLE encoder shared with desktop Nyades Pulse.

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
    tmp[n] = (v & 0x7F) as u8;
    n += 1;
    v >>= 7;
    while v != 0 {
        tmp[n] = ((v & 0x7F) as u8) | 0x80;
        n += 1;
        v >>= 7;
    }
    for i in (0..n).rev() {
        out.push(tmp[i]);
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
    pub raw_body: Vec<u8>,
    pub tlv: Option<Tlv>,
}

impl Packet {
    pub fn new(sid: u8, cid: u8, body: &[u8]) -> Self {
        let non_tlv = matches!((sid, cid), (0x0A | 0x2C | 0x1C, 0x05) | (0x28, 0x06));
        Self {
            sid,
            cid,
            raw_body: body.to_vec(),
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
        f.extend_from_slice(&body[off..end]);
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
    pub fn clear(&mut self) {
        self.buf.clear();
        self.slices.clear();
    }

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
    let Some(k) = key else {
        return pkt;
    };
    let parsed_tlv;
    let tlv = if let Some(t) = pkt.tlv.as_ref() {
        t
    } else if pkt.raw_body.len() >= 3
        && pkt.raw_body[0] == 0x7C
        && pkt.raw_body[1] == 0x01
        && pkt.raw_body[2] == 0x01
    {
        parsed_tlv = Tlv::parse(&pkt.raw_body);
        match parsed_tlv.as_ref() {
            Some(t) => t,
            None => return pkt,
        }
    } else {
        return pkt;
    };
    if tlv.get(0x7C) != Some(&[1]) {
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

#[derive(Clone, Debug, Default)]
pub struct LinkInfo {
    pub slice_size: usize,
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
            slice_size: (tlv.get_u64(0x02).unwrap_or(0xF4) as usize).clamp(64, 1022),
            auth_version: tlv.get(0x05).and_then(|v| v.get(1).copied()).unwrap_or(1),
            support_type: tlv.get_u64(0x07).unwrap_or(4) as u8,
            encrypt_method: tlv.get_u64(0x0C).unwrap_or(0) as u8,
        }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct WatchAlarm {
    pub index: u8,
    pub enabled: bool,
    pub hour: u8,
    pub minute: u8,
    pub repeat: u8,
    pub name: String,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct InstalledFace {
    pub name: String,
    pub version: String,
    pub face_type: u32,
    #[serde(default)]
    pub expand_type: u32,
    pub title: String,
    pub active: bool,
    pub is_photo: bool,
    #[serde(default)]
    pub replaceable: bool,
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
            let ft = it.get_u64(0x05).unwrap_or(0) as u32;
            let et = it.get_u64(0x10).unwrap_or(0) as u32;
            let replaceable = (ft & !0xFF) == 0
                && (ft & 0x04) != 0
                && (ft & (0x02 | 0x10 | 0x20 | 0x40 | 0x80)) == 0
                && et == 0;
            (!name.is_empty()).then(|| InstalledFace {
                name,
                version: it.get_str(0x04),
                face_type: ft,
                expand_type: et,
                title: String::new(),
                active: (ft & 1) == 1,
                is_photo: (ft & 0x20) != 0,
                replaceable,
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

pub fn build_alarms_tlv(alarms: &[WatchAlarm]) -> Tlv {
    if alarms.is_empty() {
        return Tlv::new().sub(0x81, &Tlv::new().sub(0x82, &Tlv::new().u8(0x03, 1)));
    }
    let mut outer = Tlv::new();
    for (i, a) in alarms.iter().take(5).enumerate() {
        let hm = (u16::from(a.hour.min(23)) << 8) | u16::from(a.minute.min(59));
        let mut e = Tlv::new()
            .u8(0x03, (i + 1) as u8)
            .u8(0x04, u8::from(a.enabled))
            .u16(0x05, hm)
            .u8(0x06, a.repeat);
        let label: String = a.name.chars().take(24).collect();
        if !label.is_empty() {
            e = e.str(0x07, &label);
        }
        outer = outer.sub(0x82, &e);
    }
    Tlv::new().sub(0x81, &outer)
}

pub fn fitness_fields(tlv: &Tlv) -> (Option<u32>, Option<u32>, Option<u32>) {
    let mut totals: [Option<u32>; 3] = [None, None, None];
    if let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) {
        for (t, v) in outer.items {
            if t == 0x83
                && let Some(p) = Tlv::parse(&v)
            {
                for (field, tag) in totals.iter_mut().zip([5u8, 6, 7]) {
                    if let Some(val) = p.get_u64(tag).and_then(|n| u32::try_from(n).ok()) {
                        *field = Some(field.unwrap_or(0).saturating_add(val));
                    }
                }
            }
        }
    }
    (totals[0], totals[1], totals[2])
}

pub fn parse_hr_19_03(tlv: &Tlv) -> Vec<u16> {
    let mut out = Vec::new();
    for (t, data) in &tlv.items {
        if *t == 0x81
            && let Some(group) = Tlv::parse(data)
        {
            for (gt, gdata) in group.items {
                if gt == 0x82
                    && let Some(row) = Tlv::parse(&gdata)
                    && let Some(bpm) = row.get_u64(3).and_then(|v| u16::try_from(v).ok())
                    && (30..=230).contains(&bpm)
                {
                    out.push(bpm);
                }
            }
        }
    }
    out
}

pub fn parse_hr_beats_19_05(tlv: &Tlv) -> Vec<u16> {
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
            (300..=1800).contains(&rr).then_some(rr)
        })
        .collect()
}

pub fn parse_archive_spo2_rhr(tlv: &Tlv) -> (Option<u8>, Option<u8>) {
    let mut spo2 = None;
    let mut rhr = None;
    for (t, data) in &tlv.items {
        if *t == 0x81
            && let Some(outer) = Tlv::parse(data)
        {
            for (rt, rbytes) in outer.items {
                if rt == 0x84
                    && let Some(row) = Tlv::parse(&rbytes)
                    && let Some(packed) = row.get(6)
                    && let Some((&lo, rest)) = packed.split_first()
                {
                    let (hi, rest) = if lo & 0x80 != 0 {
                        let Some((&h, r)) = rest.split_first() else { continue };
                        if h & !0x03 != 0 { continue; }
                        (h, r)
                    } else {
                        (0, rest)
                    };
                    let skip = (lo & 0x1F).count_ones() as usize * 2;
                    let Some(tail) = rest.get(skip..) else { continue };
                    let mut it = tail.iter().copied();
                    if lo & 0x20 != 0 {
                        if let Some(v) = it.next()
                            && (30..=140).contains(&v)
                        {
                            rhr = Some(v);
                        }
                    }
                    if lo & 0x40 != 0 {
                        let _ = it.next();
                    }
                    if hi & 0x01 != 0 {
                        if let Some(v) = it.next()
                            && (70..=100).contains(&v)
                        {
                            spo2 = Some(v);
                        }
                    }
                    if hi & 0x02 != 0 {
                        if let Some(v) = it.next()
                            && (30..=140).contains(&v)
                        {
                            rhr = Some(v);
                        }
                    }
                }
            }
        }
    }
    (spo2, rhr)
}

pub fn build_time_sync(now: u32, tz_secs: i32) -> Tlv {
    let q = tz_secs / 900;
    let hrs = q / 4;
    let rem = (q % 4).unsigned_abs() as u8;
    let hi = if hrs >= 0 { hrs as u8 } else { (128 + (-hrs)) as u8 };
    Tlv::new().u32(0x01, now).add(0x02, vec![hi, rem * 15])
}

pub fn build_find_watch(start: bool) -> Tlv {
    let cfg = Tlv::new().u32(0x05, 900_100_002).u8(0x06, if start { 2 } else { 1 });
    Tlv::new()
        .str(0x01, "hw.unitedevice.finddevice")
        .str(0x02, "findDevice")
        .sub(0x83, &Tlv::new().sub(0x84, &cfg))
}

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
    "com.Slack",
    "com.microsoft.teams",
    "com.spotify.music",
    "com.google.android.gm",
    "com.android.mms",
    "com.tencent.mm",
    "org.thoughtcrime.securesms",
];

pub fn build_app_switches(pkgs: &[&str]) -> Tlv {
    let mut outer = Tlv::new();
    for &p in pkgs {
        outer = outer.sub(0x82, &Tlv::new().str(0x03, p).u8(0x04, 1));
    }
    Tlv::new().sub(0x81, &outer)
}

pub fn build_notification(
    id: u32,
    pkg: &str,
    app_name: &str,
    title: &str,
    text: &str,
    silent: bool,
    unix_secs: u64,
    unix_ms: u64,
) -> Tlv {
    let tc: String = title.chars().take(60).collect();
    let bc: String = text.chars().take(360).collect();
    let sub: String = app_name.trim().chars().take(32).collect();
    let mut list = Tlv::new();
    for (tt, s) in [(3u8, tc.as_str()), (2u8, sub.as_str()), (1u8, bc.as_str())] {
        let mut el = Tlv::new().u8(0x0E, tt).u8(0x0F, 2);
        if !s.is_empty() {
            el = el.str(0x10, s);
        }
        list = list.sub(0x8D, &el);
    }
    let mut t = Tlv::new()
        .u16(0x01, (id & 0xFFFF) as u16)
        .u8(0x02, 0x7F)
        .u8(0x03, 1)
        .sub(0x84, &Tlv::new().sub(0x8C, &list))
        .str(0x11, pkg);
    if !silent {
        t = t.str(0x12, "msg");
    }
    t.u32(0x15, unix_secs as u32)
        .empty(0x18)
        .str(0x19, &format!("0|{pkg}|{id}||0"))
        .u32(0x1A, id)
        .str(0x1B, "default")
        .u64(0x32, unix_ms)
}

pub fn build_call_state(id: u32, msg_type: u8, title: &str, unix_secs: u64, unix_ms: u64) -> Tlv {
    let mut list = Tlv::new();
    if msg_type == 0x01 {
        let t: String = if title.is_empty() { "Nyades Pulse".into() } else { title.chars().take(40).collect() };
        for (tt, s) in [(3u8, t.as_str()), (2u8, "Touch"), (1u8, "Alert")] {
            list = list.sub(0x8D, &Tlv::new().u8(0x0E, tt).u8(0x0F, 2).str(0x10, s));
        }
    } else {
        list = list.sub(0x8D, &Tlv::new().u8(0x0E, 1).u8(0x0F, 2));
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

pub fn build_weather_current(city: &str, temp_c: i8, low_c: i8, high_c: i8, humidity: u8, wind_kmh: u8, icon: u8, now: u32) -> Tlv {
    let c: String = city.chars().take(40).collect();
    Tlv::new()
        .sub(0x81, &Tlv::new().u8(0x02, icon).u16(0x03, (8u16 << 8) | 2))
        .sub(0x85, &Tlv::new().u8(0x06, low_c as u8).u8(0x07, high_c as u8))
        .u16(0x04, u16::from(wind_kmh.max(1)))
        .str(0x08, &c)
        .u8(0x09, temp_c as u8)
        .u8(0x0A, 0)
        .u16(0x0B, 25)
        .u32(0x0C, now)
        .str(0x0E, "Nyades Pulse")
        .u8(0x0F, 2)
        .u8(0x10, humidity.min(100))
        .u32(0x11, 10)
        .u32(0x12, i32::from(temp_c) as u32)
}

pub fn build_music_info(artist: &str, title: &str, playing: bool) -> Tlv {
    let a: String = artist.chars().take(80).collect();
    let t: String = title.chars().take(80).collect();
    Tlv::new()
        .str(0x01, &a)
        .str(0x02, &t)
        .u8(0x03, if playing { 3 } else { 2 })
        .u8(0x04, 100)
        .u8(0x05, 50)
}

pub fn build_gallery_save(photo_names: &[String], style: u8, font: u8, size: u8, pos: u8, color: &str, widgets: [u8; 4]) -> Tlv {
    let mut bg_list = Tlv::new();
    for (i, name) in photo_names.iter().enumerate() {
        let bg = Tlv::new()
            .u8(0x04, i as u8)
            .str(0x05, name)
            .u8(0x0A, pos)
            .u8(0x0B, 0)
            .u8(0x0C, style)
            .str(0x0D, color)
            .str(0x0E, "#00000000")
            .u8(0x29, size)
            .u8(0x15, style)
            .u8(0x16, font)
            .u8(0x17, pos)
            .u8(0x1C, 0);
        bg_list = bg_list.sub(0x83, &bg);
    }
    let mut w_list = Tlv::new();
    for (idx, &opt) in widgets.iter().enumerate() {
        let cidx = (idx + 1) as u8;
        let encoded = if opt == 0 { 0 } else { (cidx - 1) * 24 + opt };
        w_list = w_list.sub(0x92, &Tlv::new().u8(0x13, cidx).u8(0x14, encoded));
    }
    let opt_sel = Tlv::new()
        .sub(0x9E, &Tlv::new().u8(0x1F, 0))
        .sub(0x9E, &Tlv::new().u8(0x1F, 0));
    Tlv::new()
        .u8(0x01, photo_names.len() as u8)
        .sub(0x82, &bg_list)
        .u8(0x06, pos)
        .u8(0x07, style)
        .u8(0x09, 0)
        .u8(0x0F, 0)
        .u8(0x10, 1)
        .sub(0x91, &w_list)
        .u8(0x1C, 0)
        .sub(0x9D, &opt_sel)
}

/// Encodes `w × h` RGBA8888 (Android `Bitmap.Config.ARGB_8888` bytes `[R, G, B, A]`) into
/// Huawei escape-code RLE `.bin` (`option=1`: BGR24, `option=0`: BGRA32, `option=2`: RGB565).
pub fn encode_photo_bin_rgba(width: u16, height: u16, rgba: &[u8], option: i32) -> Vec<u8> {
    let (magic, escape, bpp, max_run): ([u8; 4], &[u8], usize, usize) = match option {
        0 => ([0x45, 0x23, 0x88, 0x88], &[0x89, 0x67, 0x45, 0x23], 4, u32::MAX as usize),
        2 => ([0x45, 0x23, 0x65, 0xF5], &[0x89, 0x67], 2, usize::from(u16::MAX)),
        _ => ([0x45, 0x23, 0x88, 0x08], &[0x89, 0x67, 0x45], 3, 0x00FF_FFFF),
    };
    let count = usize::from(width) * usize::from(height);
    let mut raw = Vec::with_capacity(count * bpp);
    for px in rgba.chunks_exact(4).take(count) {
        let (red, green, blue, alpha) = (px[0], px[1], px[2], px[3]);
        let premul = |c: u8| -> u8 {
            if alpha == 255 { c } else { ((u16::from(c) * u16::from(alpha)) / 255) as u8 }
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
            out.extend_from_slice(&cnt_le[..bpp]);
        } else {
            for _ in 0..run {
                out.extend_from_slice(cur);
            }
        }
        i += run;
    }
    out
}

pub const fn wmo_to_huawei_icon(wmo: u32) -> u8 {
    match wmo {
        0 => 0x00,
        1 | 2 => 0x01,
        3 | 45 | 48 => 0x02,
        51..=67 | 80..=82 => 0x08,
        71..=77 | 85 | 86 => 0x0F,
        95..=99 => 0x04,
        _ => 0x01,
    }
}
