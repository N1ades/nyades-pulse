//! Clean-room Rust binary parsers and command builders for Huawei Watch D3 health data:
//! - 24h continuous archive (`0x07/0x0A` + `0x07/0x0B`: HR, resting HR, SpO2 with UTC timestamps)
//! - `0x2C` file download protocol (`sequence_data` TruSleep 700013, `rrisqi_data.bin` Stress v3)
//! - Workouts (`0x17/0x07` + `0x17/0x08`)
//! - P2P DataDictionarySync (`0x34/0x01`: Blood Pressure 10002, Skin Temp 400012, HRV 500044, Emotion 500031, Apnea 500002)
//! - Watch sensor & device control TLVs (`0x07/*`, `0x20/0x09`, `0x0C/0x01`).

use crate::proto::Tlv;
use serde::{Deserialize, Serialize};

fn single_field<'a>(tlv: &'a Tlv, tag: u8) -> Option<&'a [u8]> {
    let mut it = tlv.items.iter().filter(|(k, _)| *k == tag);
    let val = &it.next()?.1;
    it.next().is_none().then_some(val.as_slice())
}

fn be_u32_var(bytes: &[u8]) -> Option<u32> {
    (1..=4)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b)))
}

fn valid_epoch_secs(epoch: u64) -> Option<u64> {
    // 2000-01-01 .. 2100-01-01
    (946_684_800..4_102_444_800).contains(&epoch).then_some(epoch)
}

fn int_min_bytes(v: u32) -> Vec<u8> {
    if v < 0x100 {
        vec![v as u8]
    } else if v < 0x1_0000 {
        (v as u16).to_be_bytes().to_vec()
    } else if v < 0x100_0000 {
        let b = v.to_be_bytes();
        vec![b[1], b[2], b[3]]
    } else {
        v.to_be_bytes().to_vec()
    }
}

// ============================================================================
// 1. 24h Continuous Archive (0x07/0x0A + 0x07/0x0B)
// ============================================================================

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveSample {
    pub epoch_secs: u64,
    pub bpm: Option<u8>,
    pub rest_hr: Option<u8>,
    pub spo2: Option<u8>,
}

pub fn build_archive_count_req(start_secs: u32, end_secs: u32) -> Vec<u8> {
    Tlv::new()
        .empty(0x81)
        .u32(3, start_secs)
        .u32(4, end_secs)
        .serialize()
}

pub fn build_archive_frame_req(idx: u16) -> Vec<u8> {
    Tlv::new().sub(0x81, &Tlv::new().u16(2, idx)).serialize()
}

pub fn parse_archive_count(tlv: &Tlv) -> Option<u16> {
    let outer = tlv.get(0x81).and_then(Tlv::parse)?;
    let cnt = outer.get_u64(2)?;
    u16::try_from(cnt).ok()
}

fn unpack_archive_packed(data: &[u8]) -> Option<(Option<u8>, Option<u8>, Option<u8>)> {
    let (&lo, rest) = data.split_first()?;
    let (hi, rest) = if lo & 0x80 != 0 {
        let (&h, r) = rest.split_first()?;
        if h & !0x03 != 0 {
            return None;
        }
        (h, r)
    } else {
        (0, rest)
    };
    let skip = (lo & 0x1F).count_ones() as usize * 2;
    let mut it = rest.get(skip..)?.iter().copied();
    let mut legacy_rest: Option<u8> = None;
    let mut bpm: Option<u8> = None;
    let mut spo2: Option<u8> = None;
    let mut rest_hr: Option<u8> = None;

    if lo & 0x20 != 0 {
        let v = it.next()?;
        if (30..=140).contains(&v) {
            legacy_rest = Some(v);
        }
    }
    if lo & 0x40 != 0 {
        let v = it.next()?;
        if (30..=230).contains(&v) {
            bpm = Some(v);
        }
    }
    if hi & 0x01 != 0 {
        let v = it.next()?;
        if (70..=100).contains(&v) {
            spo2 = Some(v);
        }
    }
    if hi & 0x02 != 0 {
        let v = it.next()?;
        if (30..=140).contains(&v) {
            rest_hr = Some(v);
        }
    }
    if it.next().is_some() {
        return None;
    }
    Some((bpm, rest_hr.or(legacy_rest), spo2))
}

pub fn parse_archive_samples(tlv: &Tlv) -> Vec<ArchiveSample> {
    let mut out = Vec::new();
    for (tag, data) in &tlv.items {
        if *tag != 0x81 {
            continue;
        }
        let Some(outer) = Tlv::parse(data) else {
            continue;
        };
        let base_secs = single_field(&outer, 3)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(|arr| u64::from(u32::from_be_bytes(arr)))
            .and_then(valid_epoch_secs);
        let Some(base) = base_secs else {
            continue;
        };
        for (rtag, rbytes) in &outer.items {
            if *rtag != 0x84 {
                continue;
            }
            let Some(row) = Tlv::parse(rbytes) else {
                continue;
            };
            let Some(off_min) = single_field(&row, 5).and_then(be_u32_var) else {
                continue;
            };
            let Some(epoch_secs) = base
                .checked_add(u64::from(off_min).saturating_mul(60))
                .and_then(valid_epoch_secs)
            else {
                continue;
            };
            let Some(packed) = single_field(&row, 6) else {
                continue;
            };
            let Some((bpm, rest_hr, spo2)) = unpack_archive_packed(packed) else {
                continue;
            };
            if bpm.is_some() || rest_hr.is_some() || spo2.is_some() {
                out.push(ArchiveSample {
                    epoch_secs,
                    bpm,
                    rest_hr,
                    spo2,
                });
            }
        }
    }
    out
}

// ============================================================================
// 2. 0x2C File Download Protocol
// ============================================================================

#[derive(Clone, Debug, Default, Serialize)]
pub struct FileInitInfo {
    pub ok: bool,
    pub file_id: Option<u8>,
    pub file_size: u32,
    pub result_code: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FileParamsInfo {
    pub max_block: u32,
    pub no_encrypt: bool,
}

pub fn build_file_init_req(
    filename: &str,
    file_type: u8,
    start_secs: u32,
    end_secs: u32,
    dict_id: u32,
) -> Vec<u8> {
    let mut t = Tlv::new()
        .str(1, filename)
        .u8(2, file_type)
        .u32(5, start_secs)
        .u32(6, end_secs);
    if dict_id > 0 {
        t = t.u32(0x0C, dict_id);
    }
    t.serialize()
}

pub fn parse_file_init_reply(tlv: &Tlv) -> FileInitInfo {
    let rc = tlv.get_u64(0x7F);
    let fid = tlv.get_u64(3).and_then(|v| u8::try_from(v).ok());
    let fsize = tlv.get_u64(4).unwrap_or(0) as u32;
    let ok = rc.is_none_or(|c| c == 100_000) && fid.is_some() && fsize > 0;
    FileInitInfo {
        ok,
        file_id: fid,
        file_size: fsize,
        result_code: rc,
    }
}

pub fn build_file_params_req(file_id: u8) -> Vec<u8> {
    Tlv::new()
        .u8(1, file_id)
        .empty(2)
        .empty(3)
        .empty(4)
        .empty(5)
        .serialize()
}

pub fn parse_file_params_reply(tlv: &Tlv) -> FileParamsInfo {
    let max_block = (tlv.get_u64(4).unwrap_or(1024) as u32).clamp(128, 8192);
    let no_encrypt = tlv.get_u64(5).unwrap_or(0) != 0;
    FileParamsInfo {
        max_block,
        no_encrypt,
    }
}

pub fn build_file_chunk_req(
    file_id: u8,
    offset: u32,
    length: u32,
    file_type: u8,
    dict_id: u32,
) -> Vec<u8> {
    let mut t = Tlv::new().u8(1, file_id).u32(2, offset).u32(3, length);
    if dict_id > 0 && file_type == 0x16 {
        t = t.u32(4, dict_id);
    }
    t.serialize()
}

pub fn parse_file_chunk(raw: &[u8]) -> Option<(u8, u32, &[u8])> {
    if raw.len() < 6 {
        return None;
    }
    let fid = raw[0];
    let off = u32::from_be_bytes([raw[1], raw[2], raw[3], raw[4]]);
    Some((fid, off, &raw[6..]))
}

pub fn build_file_done_req(file_id: u8) -> Vec<u8> {
    Tlv::new().u8(1, file_id).u8(2, 1).serialize()
}

// ============================================================================
// 3. TruSleep Sequence Parser (sequence_data, fileType=0x16, dictId=700013)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepStageSegment {
    pub start_secs: u64,
    pub end_secs: u64,
    /// 1=Light, 2=Deep, 3=REM, 4=Awake, 5=Nap
    pub stage: u8,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SleepSession {
    pub start_secs: u64,
    pub end_secs: u64,
    pub bed_time_secs: Option<u64>,
    pub wakeup_time_secs: Option<u64>,
    pub score: Option<u8>,
    pub efficiency: Option<u8>,
    pub latency_min: Option<u16>,
    pub deep_min: u32,
    pub light_min: u32,
    pub rem_min: u32,
    pub awake_min: u32,
    pub nap_min: u32,
    pub total_sleep_min: u32,
    pub avg_hr: Option<u8>,
    pub min_hr: Option<u8>,
    pub max_hr: Option<u8>,
    pub avg_spo2: Option<u8>,
    pub min_spo2: Option<u8>,
    pub max_spo2: Option<u8>,
    pub avg_hrv: Option<u16>,
    pub avg_breath_rate: Option<u8>,
    pub rdi: Option<f32>,
    pub wake_count: Option<u16>,
    pub turnover_count: Option<u16>,
    pub stages: Vec<SleepStageSegment>,
}

fn read_u32_be(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

fn read_u16_be(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

pub fn parse_trusleep_sequence(buf: &[u8]) -> Vec<SleepSession> {
    if buf.len() < 32 {
        return Vec::new();
    }
    let mut sessions = Vec::new();
    let mut pos = 32usize;
    while pos + 32 <= buf.len() {
        let Some(st_raw) = read_u32_be(buf, pos) else { break };
        let Some(en_raw) = read_u32_be(buf, pos + 4) else { break };
        let Some(summary_len) = read_u16_be(buf, pos + 10) else { break };
        let Some(detail_len) = read_u32_be(buf, pos + 12) else { break };
        pos += 32;

        let slen = usize::from(summary_len);
        let dlen = detail_len as usize;
        if pos.saturating_add(slen).saturating_add(dlen) > buf.len() {
            break;
        }
        let summary_bytes = &buf[pos..pos + slen];
        pos += slen;
        let detail_bytes = &buf[pos..pos + dlen];
        pos += dlen;

        let (Some(start_secs), Some(end_secs)) =
            (valid_epoch_secs(u64::from(st_raw)), valid_epoch_secs(u64::from(en_raw)))
        else {
            continue;
        };
        if end_secs <= start_secs {
            continue;
        }

        let mut s = SleepSession {
            start_secs,
            end_secs,
            ..Default::default()
        };

        // Parse nested TLV summary fields
        if let Some(outer) = Tlv::parse(summary_bytes) {
            for (_, cv) in outer.items {
                if let Some(mid) = Tlv::parse(&cv) {
                    for (_, cv2) in mid.items {
                        if let Some(entry) = Tlv::parse(&cv2) {
                            let Some(key) = entry.get_u64(3) else { continue };
                            let dtype = entry.get_u64(4).unwrap_or(0);
                            let Some(val) = entry.get(5) else { continue };
                            let uval = if matches!(dtype, 1..=4) && !val.is_empty() && val.len() <= 8 {
                                Some(val.iter().fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
                            } else {
                                None
                            };
                            let fval = if dtype == 6 && val.len() == 8 {
                                <[u8; 8]>::try_from(val).ok().map(f64::from_be_bytes)
                            } else if dtype == 5 && val.len() == 4 {
                                <[u8; 4]>::try_from(val)
                                    .ok()
                                    .map(|a| f64::from(f32::from_be_bytes(a)))
                            } else {
                                None
                            };

                            match key {
                                700_013_298 => {
                                    s.bed_time_secs = uval.and_then(valid_epoch_secs);
                                }
                                700_013_156 | 700_013_973 => {
                                    if s.wakeup_time_secs.is_none() {
                                        s.wakeup_time_secs = uval.and_then(valid_epoch_secs);
                                    }
                                }
                                700_013_245 => {
                                    s.score = uval.filter(|&v| (1..=100).contains(&v)).map(|v| v as u8);
                                }
                                700_013_232 => {
                                    s.efficiency = uval.filter(|&v| (1..=100).contains(&v)).map(|v| v as u8);
                                }
                                700_013_713 => {
                                    s.latency_min = uval.filter(|&v| v <= 300).map(|v| v as u16);
                                }
                                700_013_580 => {
                                    s.avg_hr = uval.filter(|&v| (30..=220).contains(&v)).map(|v| v as u8);
                                }
                                700_013_436 => {
                                    s.min_hr = uval.filter(|&v| (30..=220).contains(&v)).map(|v| v as u8);
                                }
                                700_013_502 => {
                                    s.max_hr = uval.filter(|&v| (30..=220).contains(&v)).map(|v| v as u8);
                                }
                                700_013_468 => {
                                    s.avg_spo2 = uval.filter(|&v| (70..=100).contains(&v)).map(|v| v as u8);
                                }
                                700_013_340 => {
                                    s.min_spo2 = uval.filter(|&v| (70..=100).contains(&v)).map(|v| v as u8);
                                }
                                700_013_026 => {
                                    s.max_spo2 = uval.filter(|&v| (70..=100).contains(&v)).map(|v| v as u8);
                                }
                                700_013_878 => {
                                    s.avg_hrv = uval.filter(|&v| (1..=300).contains(&v)).map(|v| v as u16);
                                }
                                700_013_886 => {
                                    s.avg_breath_rate =
                                        uval.filter(|&v| (4..=60).contains(&v)).map(|v| v as u8);
                                }
                                700_013_759 => {
                                    s.rdi = fval
                                        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 100.0)
                                        .map(|v| v as f32)
                                        .or_else(|| {
                                            uval.filter(|&v| v <= 100).map(|v| v as f32)
                                        });
                                }
                                700_013_635 => {
                                    s.wake_count = uval.filter(|&v| v <= 200).map(|v| v as u16);
                                }
                                700_013_670 => {
                                    s.turnover_count = uval.filter(|&v| v <= 500).map(|v| v as u16);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }

        // Parse 8-byte LE detail segments: [dur_sec: u32 LE, stage: u8, extra: 3B]
        let mut cursor = start_secs;
        let mut off = 0usize;
        while off + 8 <= detail_bytes.len() {
            let dur = u64::from(read_u32_le(detail_bytes, off).unwrap_or(0));
            let stage = detail_bytes[off + 4];
            off += 8;
            if dur == 0 || dur > 86_400 {
                continue;
            }
            let seg_end = cursor.saturating_add(dur).min(end_secs);
            if seg_end <= cursor {
                continue;
            }
            let mins = ((seg_end - cursor) / 60) as u32;
            match stage {
                1 => s.light_min = s.light_min.saturating_add(mins),
                2 => s.deep_min = s.deep_min.saturating_add(mins),
                3 => s.rem_min = s.rem_min.saturating_add(mins),
                4 => s.awake_min = s.awake_min.saturating_add(mins),
                5 => s.nap_min = s.nap_min.saturating_add(mins),
                _ => {}
            }
            if (1..=5).contains(&stage) {
                if let Some(last) = s.stages.last_mut()
                    && last.stage == stage
                    && last.end_secs == cursor
                {
                    last.end_secs = seg_end;
                } else {
                    s.stages.push(SleepStageSegment {
                        start_secs: cursor,
                        end_secs: seg_end,
                        stage,
                    });
                }
            }
            cursor = seg_end;
        }

        s.total_sleep_min = s
            .deep_min
            .saturating_add(s.light_min)
            .saturating_add(s.rem_min)
            .saturating_add(s.nap_min);
        if s.total_sleep_min == 0 {
            s.total_sleep_min = ((end_secs - start_secs) / 60) as u32;
        }
        sessions.push(s);
    }
    sessions
}

// ============================================================================
// 4. Continuous Stress Binary Parser (rrisqi_data.bin, fileType=0x10)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StressEntry {
    pub start_secs: u64,
    pub end_secs: u64,
    pub score: u8,
    /// 1=Relaxed, 2=Normal, 3=Moderate, 4=High
    pub level: u8,
    pub measure_type: u8,
}

pub fn parse_stress_bin(buf: &[u8]) -> Vec<StressEntry> {
    if buf.len() < 48 + 66 {
        return Vec::new();
    }
    let count = (buf.len() - 48) / 66;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 48 + i * 66;
        let Some(st_raw) = read_u32_be(buf, off) else { break };
        let Some(en_raw) = read_u32_be(buf, off + 4) else { break };
        let score = buf[off + 12];
        let level = buf[off + 13];
        let measure_type = buf[off + 15];
        let Some(start_secs) = valid_epoch_secs(u64::from(st_raw)) else {
            continue;
        };
        let end_secs = valid_epoch_secs(u64::from(en_raw))
            .filter(|&e| e >= start_secs)
            .unwrap_or(start_secs + 60);
        if !(1..=99).contains(&score) {
            continue;
        }
        let norm_level = if (1..=4).contains(&level) {
            level
        } else if score < 30 {
            1
        } else if score < 60 {
            2
        } else if score < 80 {
            3
        } else {
            4
        };
        out.push(StressEntry {
            start_secs,
            end_secs,
            score,
            level: norm_level,
            measure_type,
        });
    }
    out
}

// ============================================================================
// 5. Workouts (0x17/0x07 + 0x17/0x08)
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkoutSummary {
    pub workout_index: u16,
    pub sport_type: u32,
    pub start_secs: u64,
    pub end_secs: u64,
    pub duration_secs: u32,
    pub calories: u32,
    pub distance_m: u32,
    pub steps: u32,
    pub avg_hr: Option<u8>,
    pub max_hr: Option<u8>,
}

pub fn build_workout_count_req(start_secs: u32, end_secs: u32) -> Vec<u8> {
    Tlv::new()
        .sub(0x81, &Tlv::new().u32(3, start_secs).u32(4, end_secs))
        .serialize()
}

pub fn parse_workout_indices(tlv: &Tlv) -> Vec<u16> {
    let Some(outer) = tlv.get(0x81).and_then(Tlv::parse) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (tag, val) in outer.items {
        if tag == 0x85
            && let Some(item) = Tlv::parse(&val)
            && let Some(num) = item.get_u64(6).and_then(|v| u16::try_from(v).ok())
        {
            out.push(num);
        }
    }
    out
}

pub fn build_workout_detail_req(idx: u16) -> Vec<u8> {
    Tlv::new().sub(0x81, &Tlv::new().u16(2, idx)).serialize()
}

pub fn parse_workout_detail(idx: u16, tlv: &Tlv) -> Option<WorkoutSummary> {
    let outer = tlv.get(0x81).and_then(Tlv::parse)?;
    let start_secs = outer.get_u64(4).and_then(valid_epoch_secs)?;
    let end_secs = outer
        .get_u64(5)
        .and_then(valid_epoch_secs)
        .filter(|&e| e > start_secs)?;
    let duration_secs = outer
        .get_u64(9)
        .map(|v| v as u32)
        .filter(|&d| d > 0)
        .unwrap_or((end_secs - start_secs) as u32);
    Some(WorkoutSummary {
        workout_index: idx,
        sport_type: outer.get_u64(3).unwrap_or(0) as u32,
        start_secs,
        end_secs,
        duration_secs,
        calories: outer.get_u64(6).unwrap_or(0) as u32,
        distance_m: outer.get_u64(7).unwrap_or(0) as u32,
        steps: outer.get_u64(8).unwrap_or(0) as u32,
        avg_hr: outer
            .get_u64(0x0D)
            .filter(|&v| (30..=230).contains(&v))
            .map(|v| v as u8),
        max_hr: outer
            .get_u64(0x0E)
            .filter(|&v| (30..=230).contains(&v))
            .map(|v| v as u8),
    })
}

// ============================================================================
// 6. P2P DataDictionarySync (0x34/0x01: BP 10002, Skin Temp 400012, HRV 500044)
// ============================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DictHealthRecord {
    pub dict_class: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub values: Vec<(u32, f64)>,
}

pub fn build_p2p_ping(seq: u16) -> Vec<u8> {
    Tlv::new()
        .u8(1, 1)
        .u16(2, seq)
        .str(3, "com.huawei.health")
        .str(4, "hw.watch.health.filesync")
        .serialize()
}

pub fn build_dict_sync_query(seq: u16, dict_class: u32, start_ms: u64, end_ms: u64) -> Vec<u8> {
    let req = Tlv::new()
        .u8(1, 1)
        .add(2, int_min_bytes(dict_class))
        .u64(5, start_ms)
        .u64(6, end_ms)
        .u8(0x0D, 1)
        .serialize();
    let mut payload = Vec::with_capacity(1 + req.len());
    payload.push(0x01);
    payload.extend_from_slice(&req);
    Tlv::new()
        .u8(1, 2)
        .u16(2, seq)
        .str(3, "hw.unitedevice.datadictionarysync")
        .str(4, "hw.watch.health.filesync")
        .str(5, "UniteDeviceManagement")
        .str(6, "SystemApp")
        .add(7, payload)
        .serialize()
}

pub fn build_p2p_ack(seq: u16, src: &str, dst: &str, code: u32) -> Vec<u8> {
    Tlv::new()
        .u8(1, 3)
        .u16(2, seq)
        .str(3, src)
        .str(4, dst)
        .u32(8, code)
        .serialize()
}

fn decode_dict_number(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        8 => <[u8; 8]>::try_from(bytes)
            .ok()
            .map(f64::from_be_bytes)
            .filter(|v| v.is_finite()),
        4 => {
            let as_f32 = <[u8; 4]>::try_from(bytes)
                .ok()
                .map(f32::from_be_bytes)
                .unwrap_or(f32::NAN);
            let as_u32 = <[u8; 4]>::try_from(bytes)
                .ok()
                .map(u32::from_be_bytes)
                .unwrap_or(0);
            if as_f32.is_finite() && as_f32.abs() > 0.001 && as_f32.abs() < 10_000.0 && as_u32 > 100_000 {
                Some(f64::from(as_f32))
            } else {
                Some(f64::from(as_u32))
            }
        }
        1..=3 => Some(f64::from(
            bytes.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b)),
        )),
        _ => None,
    }
}

pub fn parse_dict_sync_payload(data: &[u8]) -> Vec<DictHealthRecord> {
    if data.len() < 2 || data[0] != 0x01 {
        return Vec::new();
    }
    let Some(root) = Tlv::parse(&data[1..]) else {
        return Vec::new();
    };
    let dict_class = root.get_u64(2).unwrap_or(0) as u32;
    let mut out = Vec::new();
    for (bt, bv) in &root.items {
        if *bt != 0x83 {
            continue;
        }
        let Some(block) = Tlv::parse(bv) else { continue };
        for (it, iv) in &block.items {
            if *it != 0x84 {
                continue;
            }
            let Some(rec) = Tlv::parse(iv) else { continue };
            let mut start_ms = rec.get_u64(5).unwrap_or(0);
            let mut end_ms = rec.get_u64(6).unwrap_or(start_ms);
            if start_ms > 946_684_800 && start_ms < 4_102_444_800 {
                start_ms *= 1000;
            }
            if end_ms > 946_684_800 && end_ms < 4_102_444_800 {
                end_ms *= 1000;
            }
            if start_ms < 946_684_800_000 {
                continue;
            }
            let mut values = Vec::new();
            for (g1t, g1v) in &rec.items {
                if *g1t != 0x87 {
                    continue;
                }
                let Some(g1) = Tlv::parse(g1v) else { continue };
                for (g2t, g2v) in &g1.items {
                    if *g2t != 0x88 {
                        continue;
                    }
                    let Some(vrec) = Tlv::parse(g2v) else { continue };
                    let Some(vtype) = vrec.get_u64(9).map(|v| v as u32) else {
                        continue;
                    };
                    if let Some(raw) = vrec.get(0x0A).or_else(|| vrec.get(0x0B))
                        && let Some(num) = decode_dict_number(raw)
                    {
                        values.push((vtype, num));
                    }
                }
            }
            if !values.is_empty() {
                out.push(DictHealthRecord {
                    dict_class,
                    start_ms,
                    end_ms,
                    values,
                });
            }
        }
    }
    out
}

// ============================================================================
// 7. Watch D3 Sensor & Device Settings Builders (Full Parity with Windows)
// ============================================================================

pub fn build_sensor_toggle(enabled: bool) -> Vec<u8> {
    Tlv::new().u8(1, u8::from(enabled)).serialize()
}

pub fn build_threshold_alert(enabled: bool, threshold: u8) -> Vec<u8> {
    let mut t = Tlv::new().u8(1, u8::from(enabled));
    if enabled {
        t = t.u8(2, threshold);
    }
    t.serialize()
}

pub fn build_step_goal(goal: u32) -> Vec<u8> {
    Tlv::new()
        .sub(0x81, &Tlv::new().u8(2, 1).u32(4, goal.clamp(1000, 50_000)))
        .serialize()
}

pub fn build_user_profile(height_cm: u8, weight_kg: u8, age: u8, male: bool) -> Vec<u8> {
    let h = height_cm.clamp(100, 230);
    let w = weight_kg.clamp(30, 220);
    let walk_step = ((u32::from(h) * 415) / 1000).clamp(40, 110) as u8;
    let run_step = ((u32::from(h) * 650) / 1000).clamp(60, 160) as u8;
    Tlv::new()
        .u8(1, h)
        .u8(2, w)
        .u8(3, age.clamp(10, 110))
        .u8(4, if male { 1 } else { 2 })
        .u8(5, walk_step)
        .u8(6, run_step)
        .serialize()
}

pub fn build_watch_language(locale: &str, imperial: bool) -> Vec<u8> {
    Tlv::new()
        .str(1, locale.trim())
        .u8(2, u8::from(imperial))
        .serialize()
}
