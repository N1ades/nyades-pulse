//! JNI bridge exposing Nyades Pulse's pure-Rust core (`libnyades_pulse_android.so`)
//! to `com.nyades.pulse.NativeCore` on Android ARM64 (16 KB page aligned for Pixel 7 Pro) & x86_64.

pub mod bridge;
pub mod crypto;
pub mod engine;
pub mod proto;

use bridge::BridgeCrypto;
use engine::{
    GalleryReadInfo, GestureDetector, HiChainState, HrTracker, OscTickInput, ProductInfo,
    TouchPollConfig, TouchReceiver, VrchatOscEngine,
};
use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jbyteArray, jdouble, jint, jlong, jshort, jstring};
use proto::{InstalledFace, LinkInfo, PacketParser, Tlv, WatchAlarm};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);

fn next_handle() -> i64 {
    NEXT_HANDLE.fetch_add(1, Ordering::Relaxed)
}

struct CoreState {
    bridges: HashMap<i64, BridgeCrypto>,
    parsers: HashMap<i64, PacketParser>,
    hichains: HashMap<i64, HiChainState>,
    hr: HrTracker,
    gesture: GestureDetector,
    osc: Option<VrchatOscEngine>,
    touch: TouchReceiver,
}

impl Default for CoreState {
    fn default() -> Self {
        Self {
            bridges: HashMap::new(),
            parsers: HashMap::new(),
            hichains: HashMap::new(),
            hr: HrTracker::default(),
            gesture: GestureDetector::default(),
            osc: VrchatOscEngine::new().ok(),
            touch: TouchReceiver::default(),
        }
    }
}

static STATE: OnceLock<Mutex<CoreState>> = OnceLock::new();

fn state() -> &'static Mutex<CoreState> {
    STATE.get_or_init(|| Mutex::new(CoreState::default()))
}

fn jstr(env: &mut JNIEnv<'_>, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_jstr(env: &mut JNIEnv<'_>, s: JString<'_>) -> String {
    env.get_string(&s)
        .map(|js| js.into())
        .unwrap_or_default()
}

fn jbytes(env: &JNIEnv<'_>, data: &[u8]) -> jbyteArray {
    env.byte_array_from_slice(data)
        .map(|a| a.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_jbytes(env: &JNIEnv<'_>, arr: JByteArray<'_>) -> Vec<u8> {
    env.convert_byte_array(arr).unwrap_or_default()
}

// ============================================================================
// Version & Utility
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeVersion<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    jstr(&mut env, concat!("nyades-pulse-rust/", env!("CARGO_PKG_VERSION")))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeSha256<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    data: JByteArray<'local>,
) -> jbyteArray {
    let raw = read_jbytes(&env, data);
    jbytes(&env, &crypto::sha256(&raw))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeRandomHex<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    n_bytes: jint,
) -> jstring {
    let n = (n_bytes.clamp(1, 64)) as usize;
    let mut buf = vec![0u8; n];
    let _ = crypto::random_bytes(&mut buf);
    jstr(&mut env, &crypto::hex_encode(&buf))
}

// ============================================================================
// NPB1 Encrypted PC Bridge Server
// ============================================================================

#[derive(Serialize)]
struct BridgeAcceptJson {
    ok: bool,
    handle: i64,
    server_hello_hex: String,
    error: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeAcceptHello<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    pin: JString<'local>,
    client_hello: JByteArray<'local>,
) -> jstring {
    let pin_s = read_jstr(&mut env, pin);
    let hello = read_jbytes(&env, client_hello);
    let resp = match BridgeCrypto::accept_hello(&pin_s, &hello) {
        Ok((bc, srv_hello)) => {
            let h = next_handle();
            if let Ok(mut st) = state().lock() {
                st.bridges.insert(h, bc);
            }
            BridgeAcceptJson {
                ok: true,
                handle: h,
                server_hello_hex: crypto::hex_encode(&srv_hello),
                error: None,
            }
        }
        Err(e) => BridgeAcceptJson {
            ok: false,
            handle: 0,
            server_hello_hex: String::new(),
            error: Some(e),
        },
    };
    jstr(&mut env, &serde_json::to_string(&resp).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeVerifyAuth<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
    client_auth: JByteArray<'local>,
) -> jint {
    let auth = read_jbytes(&env, client_auth);
    let Ok(st) = state().lock() else {
        return -1;
    };
    let Some(bc) = st.bridges.get(&handle) else {
        return -2;
    };
    match bc.verify_client_auth(&auth) {
        Ok(mode) => i32::from(mode),
        Err(_) => -3,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeEncryptS2C<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
    msg_type: jint,
    payload: JByteArray<'local>,
) -> jbyteArray {
    let body = read_jbytes(&env, payload);
    let Ok(mut st) = state().lock() else {
        return jbytes(&env, &[]);
    };
    let Some(bc) = st.bridges.get_mut(&handle) else {
        return jbytes(&env, &[]);
    };
    match bc.encrypt_s2c(msg_type as u8, &body) {
        Ok(wire) => jbytes(&env, &wire),
        Err(_) => jbytes(&env, &[]),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeDecryptC2S<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
    ciphertext: JByteArray<'local>,
) -> jbyteArray {
    let ct = read_jbytes(&env, ciphertext);
    let Ok(mut st) = state().lock() else {
        return jbytes(&env, &[]);
    };
    let Some(bc) = st.bridges.get_mut(&handle) else {
        return jbytes(&env, &[]);
    };
    match bc.decrypt_c2s(&ct) {
        Ok(plain) => jbytes(&env, &plain),
        Err(_) => jbytes(&env, &[]),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeClose<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
) {
    if let Ok(mut st) = state().lock() {
        st.bridges.remove(&handle);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeBuildReady<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    mac_hex: JString<'local>,
    mode: jint,
    watch_name: JString<'local>,
) -> jbyteArray {
    let mac_s = read_jstr(&mut env, mac_hex);
    let name_s = read_jstr(&mut env, watch_name);
    let clean: String = mac_s.chars().filter(char::is_ascii_hexdigit).collect();
    let mut mac = [0u8; 6];
    if let Some(bytes) = crypto::hex_decode(&clean)
        && bytes.len() == 6
    {
        mac.copy_from_slice(&bytes);
    }
    let payload = BridgeCrypto::build_ready_payload(&mac, mode as u8, &name_s);
    jbytes(&env, &payload)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBridgeBuildBleSample<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    bpm: jint,
    contact_lost: jboolean,
    battery: jint,
    rr_ms_bytes: JByteArray<'local>,
) -> jbyteArray {
    let rr_raw = read_jbytes(&env, rr_ms_bytes);
    let mut rr = Vec::with_capacity(rr_raw.len() / 2);
    for ch in rr_raw.chunks_exact(2) {
        rr.push(u16::from_be_bytes([ch[0], ch[1]]));
    }
    let bat = if (0..=100).contains(&battery) {
        Some(battery as u8)
    } else {
        None
    };
    let payload =
        BridgeCrypto::build_ble_sample_payload(bpm.max(0) as u16, contact_lost != 0, bat, &rr);
    jbytes(&env, &payload)
}

// ============================================================================
// Huawei LinkLayer v2 PacketParser, Framing, Crypto & HiChain
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParserCreate<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jlong {
    let h = next_handle();
    if let Ok(mut st) = state().lock() {
        st.parsers.insert(h, PacketParser::default());
    }
    h
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParserClose<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
) {
    if let Ok(mut st) = state().lock() {
        st.parsers.remove(&handle);
    }
}

#[derive(Serialize)]
struct DecodedPacketJson {
    sid: u8,
    cid: u8,
    encrypted: bool,
    ok: bool,
    result_code: Option<u64>,
    body_hex: String,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParserFeed<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
    chunk: JByteArray<'local>,
    session_key: JByteArray<'local>,
    use_gcm: jboolean,
) -> jstring {
    let data = read_jbytes(&env, chunk);
    let key = read_jbytes(&env, session_key);
    let key_opt = (!key.is_empty()).then_some(key.as_slice());
    let gcm = use_gcm != 0;
    let pkts = if let Ok(mut st) = state().lock()
        && let Some(p) = st.parsers.get_mut(&handle)
    {
        p.feed(&data)
    } else {
        Vec::new()
    };
    let out: Vec<DecodedPacketJson> = pkts
        .into_iter()
        .map(|pkt| {
            let dec = proto::decrypt_packet(pkt, key_opt, gcm);
            DecodedPacketJson {
                sid: dec.sid,
                cid: dec.cid,
                encrypted: dec.is_encrypted(),
                ok: dec.ok(),
                result_code: dec.result_code(),
                body_hex: crypto::hex_encode(&dec.raw_body),
            }
        })
        .collect();
    jstr(&mut env, &serde_json::to_string(&out).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFrames<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    sid: jint,
    cid: jint,
    raw_body: JByteArray<'local>,
    session_key: JByteArray<'local>,
    use_gcm: jboolean,
    encrypt: jboolean,
    sliced: jboolean,
    slice_size: jint,
) -> jbyteArray {
    let raw = read_jbytes(&env, raw_body);
    let key = read_jbytes(&env, session_key);
    let body = if encrypt != 0 {
        match proto::encrypt_body(&raw, &key, use_gcm != 0) {
            Ok(b) => b,
            Err(_) => return jbytes(&env, &[]),
        }
    } else {
        raw
    };
    let frames = if sliced != 0 {
        proto::serialize_sliced(sid as u8, cid as u8, &body, (slice_size.clamp(64, 1022)) as usize)
    } else {
        vec![proto::serialize_unsliced(sid as u8, cid as u8, &body)]
    };
    // Concatenate all LinkLayer 0x5A frames back-to-back (RFCOMM is a byte stream)
    let total: usize = frames.iter().map(Vec::len).sum();
    let mut flat = Vec::with_capacity(total);
    for f in frames {
        flat.extend_from_slice(&f);
    }
    jbytes(&env, &flat)
}

#[derive(Serialize)]
struct LinkInfoJson {
    ok: bool,
    slice_size: usize,
    auth_version: u8,
    support_type: u8,
    encrypt_method: u8,
    uses_gcm: bool,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseLinkInfo<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw).map(|t| LinkInfo::parse(&t));
    let out = match info {
        Some(l) => LinkInfoJson {
            ok: true,
            slice_size: l.slice_size,
            auth_version: l.auth_version,
            support_type: l.support_type,
            encrypt_method: l.encrypt_method,
            uses_gcm: l.uses_gcm(),
        },
        None => LinkInfoJson {
            ok: false,
            slice_size: 244,
            auth_version: 1,
            support_type: 4,
            encrypt_method: 0,
            uses_gcm: true,
        },
    };
    jstr(&mut env, &serde_json::to_string(&out).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildSecurityNeg<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    dev_id: JString<'local>,
    encrypt_method: jint,
) -> jbyteArray {
    let dev = read_jstr(&mut env, dev_id);
    let mut sn = Tlv::new()
        .u8(1, 4)
        .u8(2, 1)
        .add(5, dev.into_bytes())
        .u8(3, 1)
        .u8(4, 0)
        .empty(6)
        .str(7, "Pixel 7 Pro");
    if encrypt_method == 1 {
        sn = sn.u8(0x0D, 1);
    }
    jbytes(&env, &sn.serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseAuthRoute<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jint {
    let raw = read_jbytes(&env, body);
    let Some(t) = Tlv::parse(&raw) else { return -1 };
    let kind = t.get_u64(1).unwrap_or(u64::MAX);
    let state = t.get_u64(2).unwrap_or(u64::MAX);
    let code = if t.get(0x0E).is_some() {
        t.get_u64(0x0E).unwrap_or(u64::MAX)
    } else {
        1
    };
    // 1 = FirstPair, 2 = Reconnect, 3 = Resend, 4 = Locked, -1 = Other
    match (code, kind, state) {
        (3, ..) => 3,
        (2, ..) => 4,
        (1, 4, 2) => 2,
        (1, 4, 1) => 1,
        _ => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeDerivePinKey<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    auth_version: jint,
    encrypt_method: jint,
    pin_body: JByteArray<'local>,
) -> jbyteArray {
    let raw = read_jbytes(&env, pin_body);
    match engine::derive_pin_op1_key(auth_version as u8, encrypt_method as u8, &raw) {
        Ok(k) => jbytes(&env, &k),
        Err(_) => jbytes(&env, &[]),
    }
}

#[derive(Serialize)]
struct HiChainStartJson {
    ok: bool,
    handle: i64,
    tlv_hex: String,
    error: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeHiChainStart<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    op: jint,
    key: JByteArray<'local>,
    dev_id: JString<'local>,
    req_id: jlong,
) -> jstring {
    let key_b = read_jbytes(&env, key);
    let dev = read_jstr(&mut env, dev_id);
    let resp = match HiChainState::start(op as u8, &key_b, &dev, req_id as u64) {
        Ok((hc, tlv)) => {
            let h = next_handle();
            if let Ok(mut st) = state().lock() {
                st.hichains.insert(h, hc);
            }
            HiChainStartJson {
                ok: true,
                handle: h,
                tlv_hex: crypto::hex_encode(&tlv),
                error: None,
            }
        }
        Err(e) => HiChainStartJson {
            ok: false,
            handle: 0,
            tlv_hex: String::new(),
            error: Some(e),
        },
    };
    jstr(&mut env, &serde_json::to_string(&resp).unwrap_or_default())
}

#[derive(Serialize)]
struct HiChainStepJson {
    ok: bool,
    done: bool,
    data_hex: String,
    error: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeHiChainStep<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    handle: jlong,
    reply_body: JByteArray<'local>,
) -> jstring {
    let body = read_jbytes(&env, reply_body);
    let resp = if let Ok(mut st) = state().lock()
        && let Some(hc) = st.hichains.get_mut(&handle)
    {
        match hc.process_reply(&body) {
            Ok((done, bytes)) => {
                if done == 1 {
                    st.hichains.remove(&handle);
                }
                HiChainStepJson {
                    ok: true,
                    done: done == 1,
                    data_hex: crypto::hex_encode(&bytes),
                    error: None,
                }
            }
            Err(e) => {
                st.hichains.remove(&handle);
                HiChainStepJson {
                    ok: false,
                    done: false,
                    data_hex: String::new(),
                    error: Some(e),
                }
            }
        }
    } else {
        HiChainStepJson {
            ok: false,
            done: false,
            data_hex: String::new(),
            error: Some("Invalid HiChain handle".into()),
        }
    };
    jstr(&mut env, &serde_json::to_string(&resp).unwrap_or_default())
}

// ============================================================================
// Watch D3 Protocol Builders & Parsers
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildD3PostAuth<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    step: jint,
    arg_str: JString<'local>,
    arg_bytes: JByteArray<'local>,
    now_secs: jlong,
    tz_secs: jint,
) -> jbyteArray {
    let s = read_jstr(&mut env, arg_str);
    let b = read_jbytes(&env, arg_bytes);
    let out = match step {
        0 => Tlv::new().empty(1).empty(2).empty(3).empty(4).serialize(), // 01/01 LinkParams
        1 => engine::build_d3_version_request(),                         // 01/07
        2 => proto::build_time_sync(now_secs as u32, tz_secs).serialize(), // 01/05
        3 => engine::build_d3_service_request(),                         // 01/02
        4 => engine::build_d3_command_request_from_reply(&b),            // 01/03
        5 => Tlv::new().empty(1).serialize(),                            // 01/37
        6 => Tlv::new().empty(0x81).serialize(),                         // 01/12
        7 => Tlv::new().empty(2).empty(1).serialize(),                   // 26/01
        8 => Tlv::new().str(1, s.trim()).u8(3, 1).serialize(),           // 1A/05 Huawei ID
        9 => engine::build_d3_setting_request(),                         // 01/31
        _ => Vec::new(),
    };
    jbytes(&env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseProductInfo<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw)
        .map(|t| ProductInfo::parse(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&info).unwrap_or_default())
}

/// Verifies `1A/05` Huawei ID binding reply: `0` = confirmed, `1` = Huawei ID mismatch, `-1` = malformed/unconfirmed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeCheckBinding<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jint {
    let raw = read_jbytes(&env, body);
    let Some(t) = Tlv::parse(&raw) else { return -1 };
    if t.items.iter().filter(|(k, _)| *k == 2).count() != 1 {
        return -1;
    }
    match t.get_u64(2) {
        Some(0) => 0,
        Some(1) => 1,
        _ => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildNotification<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    pkg: JString<'local>,
    app_name: JString<'local>,
    title: JString<'local>,
    text: JString<'local>,
    silent: jboolean,
    unix_secs: jlong,
    unix_ms: jlong,
) -> jbyteArray {
    let pkg_s = read_jstr(&mut env, pkg);
    let app_s = read_jstr(&mut env, app_name);
    let title_s = read_jstr(&mut env, title);
    let text_s = read_jstr(&mut env, text);
    let tlv = proto::build_notification(
        id as u32,
        &pkg_s,
        &app_s,
        &title_s,
        &text_s,
        silent != 0,
        unix_secs as u64,
        unix_ms as u64,
    );
    jbytes(&env, &tlv.serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildCallState<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: jint,
    msg_type: jint,
    title: JString<'local>,
    unix_secs: jlong,
    unix_ms: jlong,
) -> jbyteArray {
    let title_s = read_jstr(&mut env, title);
    let tlv = proto::build_call_state(
        id as u32,
        msg_type as u8,
        &title_s,
        unix_secs as u64,
        unix_ms as u64,
    );
    jbytes(&env, &tlv.serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildAppSwitches<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    extra_pkg: JString<'local>,
) -> jbyteArray {
    let extra = read_jstr(&mut env, extra_pkg);
    let mut list: Vec<&str> = proto::BUILTIN_NOTIF_PACKAGES.to_vec();
    if !extra.trim().is_empty() && !list.contains(&extra.trim()) {
        list.push(extra.trim());
    }
    let tlv = proto::build_app_switches(&list);
    jbytes(&env, &tlv.serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFindWatch<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    start: jboolean,
) -> jbyteArray {
    jbytes(&env, &proto::build_find_watch(start != 0).serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildWeather<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    is_forecast: jboolean,
    city: JString<'local>,
    temp_c: jint,
    low_c: jint,
    high_c: jint,
    humidity: jint,
    wind_kmh: jint,
    wmo_code: jint,
    now_secs: jlong,
) -> jbyteArray {
    let city_s = read_jstr(&mut env, city);
    let icon = proto::wmo_to_huawei_icon(wmo_code.max(0) as u32);
    let tlv = if is_forecast != 0 {
        engine::build_weather_forecast(
            temp_c.clamp(-60, 60) as i8,
            low_c.clamp(-60, 60) as i8,
            high_c.clamp(-60, 60) as i8,
            icon,
            now_secs as u32,
        )
    } else {
        proto::build_weather_current(
            &city_s,
            temp_c.clamp(-60, 60) as i8,
            low_c.clamp(-60, 60) as i8,
            high_c.clamp(-60, 60) as i8,
            humidity.clamp(0, 100) as u8,
            wind_kmh.clamp(1, 200) as u8,
            icon,
            now_secs as u32,
        )
    };
    jbytes(&env, &tlv.serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildMusicInfo<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    artist: JString<'local>,
    title: JString<'local>,
    playing: jboolean,
) -> jbyteArray {
    let a = read_jstr(&mut env, artist);
    let t = read_jstr(&mut env, title);
    jbytes(&env, &proto::build_music_info(&a, &t, playing != 0).serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseTelemetry<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    sid: jint,
    cid: jint,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let Some(tlv) = Tlv::parse(&raw) else {
        return jstr(&mut env, "{}");
    };
    let val = match (sid as u8, cid as u8) {
        (0x01, 0x08) => serde_json::json!({ "battery": tlv.get_u64(1) }),
        (0x07, 0x03) => {
            let (steps, cal, dist) = proto::fitness_fields(&tlv);
            serde_json::json!({ "steps": steps, "calories": cal, "distance": dist })
        }
        (0x07, 0x0B) => {
            let (spo2, rhr) = proto::parse_archive_spo2_rhr(&tlv);
            serde_json::json!({ "spo2": spo2, "rhr": rhr })
        }
        (0x19, 0x03) => serde_json::json!({ "bpms": proto::parse_hr_19_03(&tlv) }),
        (0x19, 0x05) => serde_json::json!({ "rr": proto::parse_hr_beats_19_05(&tlv) }),
        (0x08, 0x03) => serde_json::json!({ "alarms": proto::parse_alarms(&tlv) }),
        (0x27, 0x02) => serde_json::json!({ "faces": proto::parse_faces(&tlv) }),
        (0x27, 0x08) => serde_json::json!({ "gallery": engine::parse_gallery_read(&tlv) }),
        (0x34, 0x01) => {
            let src = tlv.get_str(0x03);
            let data = tlv.get(0x07).unwrap_or_default();
            if src == "com.huawei.BatteryEventMgr" {
                serde_json::json!({
                    "p2p": "battery",
                    "cmd": tlv.get_u64(0x01),
                    "seq": tlv.get_u64(0x02),
                    "src": src,
                    "dst": tlv.get_str(0x04),
                    "battery": proto::json_i64(data, "powerValue"),
                    "charging": proto::json_str(data, "chargingStatus"),
                })
            } else {
                serde_json::json!({ "p2p": src })
            }
        }
        _ => serde_json::json!({}),
    };
    jstr(&mut env, &val.to_string())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildAlarmsTlv<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    alarms_json: JString<'local>,
) -> jbyteArray {
    let raw = read_jstr(&mut env, alarms_json);
    let alarms: Vec<WatchAlarm> = serde_json::from_str(&raw).unwrap_or_default();
    jbytes(&env, &proto::build_alarms_tlv(&alarms).serialize())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeMergeFaceNames<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    faces_json: JString<'local>,
    names_body: JByteArray<'local>,
) -> jstring {
    let raw_faces = read_jstr(&mut env, faces_json);
    let mut faces: Vec<InstalledFace> = serde_json::from_str(&raw_faces).unwrap_or_default();
    let body = read_jbytes(&env, names_body);
    if let Some(tlv) = Tlv::parse(&body) {
        proto::merge_face_names(&mut faces, &tlv);
    }
    jstr(&mut env, &serde_json::to_string(&faces).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeEncodePhotoBinRgba<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    width: jint,
    height: jint,
    rgba: JByteArray<'local>,
    option: jint,
) -> jbyteArray {
    let px = read_jbytes(&env, rgba);
    let bin = proto::encode_photo_bin_rgba(width as u16, height as u16, &px, option);
    jbytes(&env, &bin)
}

#[derive(Deserialize)]
struct GallerySaveArgs {
    names: Vec<String>,
    style: u8,
    font: u8,
    size: u8,
    pos: u8,
    color: String,
    widgets: [u8; 4],
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildGallerySave<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    args_json: JString<'local>,
) -> jbyteArray {
    let raw = read_jstr(&mut env, args_json);
    let Ok(a) = serde_json::from_str::<GallerySaveArgs>(&raw) else {
        return jbytes(&env, &[]);
    };
    let tlv = proto::build_gallery_save(
        &a.names,
        a.style,
        a.font,
        a.size,
        a.pos,
        &a.color,
        a.widgets,
    );
    jbytes(&env, &tlv.serialize())
}

// ============================================================================
// BLE 0x2A37, HR/HRV/HeartSpike, Gestures, VRChat OSC & Touch Receiver
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseBleHr<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    data: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, data);
    match engine::parse_ble_hr_measurement(&raw) {
        Some(s) => jstr(&mut env, &serde_json::to_string(&s).unwrap_or_default()),
        None => jstr(&mut env, ""),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeHrIngest<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    bpm: jint,
    rr_be_bytes: JByteArray<'local>,
    smooth_pct: jint,
) -> jstring {
    let rr_raw = read_jbytes(&env, rr_be_bytes);
    let mut rr = Vec::with_capacity(rr_raw.len() / 2);
    for ch in rr_raw.chunks_exact(2) {
        rr.push(u16::from_be_bytes([ch[0], ch[1]]));
    }
    let snap = if let Ok(mut st) = state().lock() {
        st.hr.ingest(bpm.max(0) as u16, &rr, smooth_pct.clamp(0, 99) as u8);
        st.hr.snapshot()
    } else {
        engine::HrSnapshotJson::default()
    };
    jstr(&mut env, &serde_json::to_string(&snap).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeHrSnapshot<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let snap = if let Ok(mut st) = state().lock() {
        st.hr.snapshot()
    } else {
        engine::HrSnapshotJson::default()
    };
    jstr(&mut env, &serde_json::to_string(&snap).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeHrReset<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    if let Ok(mut st) = state().lock() {
        st.hr.reset();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeGestureIngest<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
    ax: jshort,
    ay: jshort,
    az: jshort,
    gx: jshort,
    gy: jshort,
    gz: jshort,
    gyro_res: jdouble,
    utc_ms: jlong,
    sensitivity_pct: jint,
) -> jint {
    if let Ok(mut st) = state().lock() {
        st.gesture.ingest_sample(
            [ax, ay, az],
            [gx, gy, gz],
            gyro_res,
            utc_ms.max(0) as u64,
            sensitivity_pct.clamp(20, 100) as u8,
        )
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeOscTick<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    input_json: JString<'local>,
) -> jstring {
    let raw = read_jstr(&mut env, input_json);
    let Ok(inp) = serde_json::from_str::<OscTickInput>(&raw) else {
        return jstr(&mut env, r#"{"ok":false,"sent_packets":0,"chatbox_preview":"","error":"Bad JSON"}"#);
    };
    let out = if let Ok(mut st) = state().lock() {
        if st.osc.is_none() {
            st.osc = VrchatOscEngine::new().ok();
        }
        if let Some(osc) = st.osc.as_mut() {
            osc.tick(&inp)
        } else {
            engine::OscTickOutput {
                ok: false,
                sent_packets: 0,
                chatbox_preview: String::new(),
                error: Some("UDP socket unavailable".into()),
            }
        }
    } else {
        engine::OscTickOutput {
            ok: false,
            sent_packets: 0,
            chatbox_preview: String::new(),
            error: Some("State lock poisoned".into()),
        }
    };
    jstr(&mut env, &serde_json::to_string(&out).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeOscSendBool<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    host: JString<'local>,
    port: jint,
    addr: JString<'local>,
    value: jboolean,
) -> jboolean {
    let h = read_jstr(&mut env, host);
    let a = read_jstr(&mut env, addr);
    if let Ok(mut st) = state().lock() {
        if st.osc.is_none() {
            st.osc = VrchatOscEngine::new().ok();
        }
        if let Some(osc) = st.osc.as_ref() {
            return u8::from(osc.send_bool(&h, port as u16, &a, value != 0).is_ok());
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeTouchPoll<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    config_json: JString<'local>,
) -> jstring {
    let raw = read_jstr(&mut env, config_json);
    let Ok(cfg) = serde_json::from_str::<TouchPollConfig>(&raw) else {
        return jstr(&mut env, "");
    };
    if let Ok(mut st) = state().lock() {
        match st.touch.poll(&cfg) {
            Ok(Some(ev)) => return jstr(&mut env, &serde_json::to_string(&ev).unwrap_or_default()),
            Ok(None) => return jstr(&mut env, ""),
            Err(e) => {
                return jstr(
                    &mut env,
                    &serde_json::json!({ "error": e }).to_string(),
                );
            }
        }
    }
    jstr(&mut env, "")
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeTouchStop<'local>(
    _env: JNIEnv<'local>,
    _cls: JClass<'local>,
) {
    if let Ok(mut st) = state().lock() {
        st.touch.stop();
    }
}

// Suppress dead-code warnings on helper structs when building cdylib
#[allow(dead_code)]
fn _keep_types(_: GalleryReadInfo) {}

// ============================================================================
// Comprehensive Host Unit Tests (cargo test in android-core/)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::UdpSocket;

    #[test]
    fn aes_gcm_supports_both_12b_and_16b_nonces() {
        let key16 = [0x11u8; 16];
        let key32 = [0x42u8; 32];
        let n12 = [0x01u8; 12];
        let n16 = [0x09u8; 16];
        let ct12 = crypto::aes_gcm_encrypt(&key32, &n12, b"NPB1-hello", b"NPB1").unwrap();
        let pt12 = crypto::aes_gcm_decrypt(&key32, &n12, &ct12, b"NPB1").unwrap();
        assert_eq!(pt12, b"NPB1-hello");

        let ct16 = crypto::aes_gcm_encrypt(&key16, &n16, b"huawei-linklayer", &[]).unwrap();
        let pt16 = crypto::aes_gcm_decrypt(&key16, &n16, &ct16, &[]).unwrap();
        assert_eq!(pt16, b"huawei-linklayer");
        assert!(crypto::aes_gcm_decrypt(&key16, &n16, &ct16, b"bad-aad").is_err());
    }

    #[test]
    fn npb1_bridge_server_client_handshake_and_frame_roundtrip() {
        let pin = "482915";
        let mut client_nonce = [0u8; 16];
        crypto::random_bytes(&mut client_nonce).unwrap();
        let mut hello = Vec::with_capacity(20);
        hello.extend_from_slice(bridge::MAGIC);
        hello.extend_from_slice(&client_nonce);

        let (mut srv, srv_hello) = BridgeCrypto::accept_hello(pin, &hello).unwrap();
        assert_eq!(srv_hello.len(), 52);
        assert_eq!(&srv_hello[..4], bridge::MAGIC);

        let server_nonce = &srv_hello[4..20];
        let mut salt = [0u8; 32];
        salt[..16].copy_from_slice(&client_nonce);
        salt[16..].copy_from_slice(server_nonce);
        let key = crypto::hkdf_sha256(pin.as_bytes(), &salt, bridge::KDF_INFO, 32).unwrap();

        let exp_srv = crypto::hmac_sha256(&key, &[b"server-auth".as_slice(), &salt].concat()).unwrap();
        assert_eq!(exp_srv.as_slice(), &srv_hello[20..52]);

        let cli_mac = crypto::hmac_sha256(&key, &[b"client-auth".as_slice(), &salt].concat()).unwrap();
        let mut auth = Vec::with_capacity(33);
        auth.extend_from_slice(&cli_mac);
        auth.push(1); // RFCOMM mode
        assert_eq!(srv.verify_client_auth(&auth).unwrap(), 1);

        // Server -> Client frame
        let wire = srv.encrypt_s2c(bridge::MSG_RFCOMM_DATA, b"\x5A\x00\x05hello").unwrap();
        let len = u32::from_be_bytes(wire[..4].try_into().unwrap()) as usize;
        assert_eq!(len, wire.len() - 4);
        let mut s2c_nonce = [0u8; 12];
        s2c_nonce[0] = bridge::DIR_S2C;
        let dec = crypto::aes_gcm_decrypt(&key, &s2c_nonce, &wire[4..], bridge::AAD).unwrap();
        assert_eq!(dec[0], bridge::MSG_RFCOMM_DATA);
        assert_eq!(&dec[1..], b"\x5A\x00\x05hello");

        // Client -> Server frame
        let mut c2s_nonce = [0u8; 12];
        c2s_nonce[0] = bridge::DIR_C2S;
        let ct = crypto::aes_gcm_encrypt(&key, &c2s_nonce, &[bridge::MSG_PING, 1, 2, 3], bridge::AAD).unwrap();
        let plain = srv.decrypt_c2s(&ct).unwrap();
        assert_eq!(plain, vec![bridge::MSG_PING, 1, 2, 3]);
    }

    #[test]
    fn linklayer_sliced_roundtrip_and_photo_rle() {
        let big_body: Vec<u8> = (0..600).map(|i| (i & 0xFF) as u8).collect();
        let frames = proto::serialize_sliced(0x28, 0x06, &big_body, 128);
        assert!(frames.len() >= 5);
        let mut parser = PacketParser::default();
        let mut out = Vec::new();
        for f in frames {
            out.extend(parser.feed(&f));
        }
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sid, 0x28);
        assert_eq!(out[0].cid, 0x06);
        assert_eq!(out[0].raw_body, big_body);

        // 16x16 solid cyan RGBA -> RLE BGR24 should compress massively
        let rgba = [0x20u8, 0xE0, 0xFF, 0xFF].repeat(256);
        let bin = proto::encode_photo_bin_rgba(16, 16, &rgba, 1);
        assert_eq!(&bin[..4], &[0x45, 0x23, 0x88, 0x08]);
        assert!(bin.len() < 40);
    }

    #[test]
    fn ble_hr_and_heart_spike_and_gestures() {
        // 8-bit BPM 78, contact detected, two RR intervals (800ms & 830ms)
        let rr1 = ((800u32 * 1024) / 1000) as u16;
        let rr2 = ((830u32 * 1024) / 1000) as u16;
        let mut payload = vec![0x16u8, 78];
        payload.extend_from_slice(&rr1.to_le_bytes());
        payload.extend_from_slice(&rr2.to_le_bytes());
        let sample = engine::parse_ble_hr_measurement(&payload).unwrap();
        assert_eq!(sample.bpm, 78);
        assert!(sample.contact_supported && sample.contact_detected);
        assert_eq!(sample.rr_ms.len(), 2);

        let mut hr = HrTracker::default();
        hr.ingest(70, &[850, 860, 840, 855, 845], 20);
        let s1 = hr.snapshot();
        assert!(s1.live && s1.hrv_ms.is_some() && !s1.heart_spike_active);
        for _ in 0..8 {
            hr.ingest(105, &[], 20);
        }
        let s2 = hr.snapshot();
        assert!(s2.heart_spike_active && s2.heart_spike > 0.7);

        let mut det = GestureDetector::default();
        assert_eq!(det.ingest_sample([0, 4096, 0], [4600, 0, 0], 0.001, 1000, 60), 0);
        assert_eq!(det.ingest_sample([0, 4096, 0], [-4600, 0, 0], 0.001, 1250, 60), 1);
        assert_eq!(det.ingest_sample([0, 4096, 0], [0, 0, 0], 0.001, 3000, 60), 0);
        assert_eq!(det.ingest_sample([0, 12500, 0], [0, 0, 0], 0.001, 3100, 60), 0);
        assert_eq!(det.ingest_sample([0, 4096, 0], [0, 0, 0], 0.001, 3220, 60), 0);
        assert_eq!(det.ingest_sample([0, 12500, 0], [0, 0, 0], 0.001, 3300, 60), 2);
    }

    #[test]
    fn osc_sender_and_touch_receiver_loopback() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_nonblocking(true).unwrap();
        let port = rx.local_addr().unwrap().port();
        let mut osc = VrchatOscEngine::new().unwrap();
        let inp = OscTickInput {
            host: "127.0.0.1".into(),
            port,
            pack_vrcosc: true,
            pack_nyades: true,
            pack_classic: false,
            pack_digits: false,
            chatbox: true,
            chatbox_smart: true,
            chatbox_music: true,
            chatbox_tpl: "{beat} {bpm} BPM".into(),
            chatbox_interval_ms: 1500,
            connected: true,
            bpm: 96,
            smoothed_bpm: 96.0,
            avg_bpm: 88,
            baseline_bpm: 72,
            heart_spike: 0.9,
            heart_spike_active: true,
            off_wrist: false,
            spo2: Some(98),
            battery: Some(85),
            hrv_ms: Some(42.0),
            steps: 3420,
            beat_pulse: true,
            beat_toggle: true,
            now_playing: "Nujabes - Feather".into(),
        };
        let out = osc.tick(&inp);
        assert!(out.ok && out.sent_packets >= 10);
        assert!(out.chatbox_preview.contains("96 BPM"));
        assert!(out.chatbox_preview.contains("Spike"));
        assert!(out.chatbox_preview.contains("Feather"));

        // Touch receiver test
        let mut touch = TouchReceiver::default();
        let cfg = TouchPollConfig {
            port: 0,
            threshold_pct: 65,
            cooldown_ms: 500,
            zones: vec![engine::TouchZoneCfg {
                enabled: true,
                address: "/avatar/parameters/Nyades/Contact/Head".into(),
                haptic: "soft".into(),
            }],
        };
        // Bind ephemeral port manually to test decoding
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let tport = probe.local_addr().unwrap().port();
        drop(probe);
        let cfg = TouchPollConfig { port: tport, ..cfg };
        assert!(touch.poll(&cfg).unwrap().is_none());
        osc.send_bool("127.0.0.1", tport, "/avatar/parameters/Nyades/Contact/Head", true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let ev = touch.poll(&cfg).unwrap().expect("expected Head touch trigger");
        assert_eq!(ev.zone_index, 0);
        assert_eq!(ev.haptic, "soft");
    }
}
