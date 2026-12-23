//! JNI bridge exposing Nyades Pulse's pure-Rust core (`libnyades_pulse_android.so`)
//! to `com.nyades.pulse.NativeCore` on Android ARM64 (16 KB page aligned for Pixel 7 Pro) & x86_64.

pub mod bridge;
pub mod crypto;
pub mod engine;
pub mod health_proto;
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
            let dst = tlv.get_str(0x04);
            let cmd = tlv.get_u64(0x01);
            let seq = tlv.get_u64(0x02);
            let data = tlv.get(0x07).unwrap_or_default();
            if src == "com.huawei.BatteryEventMgr" {
                serde_json::json!({
                    "p2p": "battery",
                    "cmd": cmd,
                    "seq": seq,
                    "src": src,
                    "dst": dst,
                    "battery": proto::json_i64(data, "powerValue"),
                    "charging": proto::json_str(data, "chargingStatus"),
                })
            } else if src.contains("filesync") && cmd == Some(2) {
                serde_json::json!({
                    "p2p": "dict_sync",
                    "cmd": cmd,
                    "seq": seq,
                    "src": src,
                    "dst": dst,
                    "records": health_proto::parse_dict_sync_payload(data),
                })
            } else if (src.contains("smsquick") || dst.contains("smsquick")) && cmd == Some(2) {
                serde_json::json!({
                    "p2p": "quick_replies",
                    "cmd": cmd,
                    "seq": seq,
                    "src": src,
                    "dst": dst,
                    "replies": health_proto::parse_quick_replies_payload(data),
                })
            } else {
                serde_json::json!({ "p2p": src, "cmd": cmd, "seq": seq, "code": tlv.get_u64(0x08) })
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

// ============================================================================
// Watch D3 Health Suite Parsers & Sensor Control Builders
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildArchiveCountReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    start_secs: jlong,
    end_secs: jlong,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_archive_count_req(start_secs as u32, end_secs as u32))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildArchiveFrameReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_archive_frame_req(idx.max(0) as u16))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseArchiveCount<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jint {
    let raw = read_jbytes(&env, body);
    Tlv::parse(&raw)
        .and_then(|t| health_proto::parse_archive_count(&t))
        .map(i32::from)
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseArchiveSamples<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let samples = Tlv::parse(&raw)
        .map(|t| health_proto::parse_archive_samples(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&samples).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFileInitReq<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    filename: JString<'local>,
    file_type: jint,
    start_secs: jlong,
    end_secs: jlong,
    dict_id: jint,
) -> jbyteArray {
    let fname = read_jstr(&mut env, filename);
    let bytes = health_proto::build_file_init_req(
        &fname,
        file_type as u8,
        start_secs as u32,
        end_secs as u32,
        dict_id.max(0) as u32,
    );
    jbytes(&env, &bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseFileInitReply<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw)
        .map(|t| health_proto::parse_file_init_reply(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&info).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFileParamsReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_id: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_file_params_req(file_id as u8))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseFileParamsReply<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw)
        .map(|t| health_proto::parse_file_params_reply(&t))
        .unwrap_or(health_proto::FileParamsInfo {
            max_block: 1024,
            no_encrypt: false,
        });
    jstr(&mut env, &serde_json::to_string(&info).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFileChunkReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_id: jint,
    offset: jint,
    length: jint,
    file_type: jint,
    dict_id: jint,
) -> jbyteArray {
    let bytes = health_proto::build_file_chunk_req(
        file_id as u8,
        offset.max(0) as u32,
        length.max(0) as u32,
        file_type as u8,
        dict_id.max(0) as u32,
    );
    jbytes(&env, &bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseFileChunkMeta<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    raw_body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, raw_body);
    let j = match health_proto::parse_file_chunk(&raw) {
        Some((fid, off, data)) => serde_json::json!({
            "ok": true,
            "file_id": fid,
            "offset": off,
            "data_offset": 6,
            "data_len": data.len(),
        }),
        None => serde_json::json!({ "ok": false }),
    };
    jstr(&mut env, &j.to_string())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildFileDoneReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_id: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_file_done_req(file_id as u8))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseTruSleepSequence<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_bytes: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, file_bytes);
    let sessions = health_proto::parse_trusleep_sequence(&raw);
    jstr(&mut env, &serde_json::to_string(&sessions).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseStressBin<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_bytes: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, file_bytes);
    let entries = health_proto::parse_stress_bin(&raw);
    jstr(&mut env, &serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildWorkoutCountReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    start_secs: jlong,
    end_secs: jlong,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_workout_count_req(start_secs as u32, end_secs as u32))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseWorkoutIndices<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let idx = Tlv::parse(&raw)
        .map(|t| health_proto::parse_workout_indices(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&idx).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildWorkoutDetailReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_workout_detail_req(idx.max(0) as u16))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseWorkoutDetail<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let w = Tlv::parse(&raw).and_then(|t| health_proto::parse_workout_detail(idx.max(0) as u16, &t));
    match w {
        Some(item) => jstr(&mut env, &serde_json::to_string(&item).unwrap_or_default()),
        None => jstr(&mut env, ""),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildP2pPing<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seq: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_p2p_ping(seq as u16))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildDictSyncQuery<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seq: jint,
    dict_class: jint,
    start_ms: jlong,
    end_ms: jlong,
) -> jbyteArray {
    jbytes(
        &env,
        &health_proto::build_dict_sync_query(
            seq as u16,
            dict_class.max(0) as u32,
            start_ms.max(0) as u64,
            end_ms.max(0) as u64,
        ),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildP2pAck<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seq: jint,
    src: JString<'local>,
    dst: JString<'local>,
    code: jint,
) -> jbyteArray {
    let s = read_jstr(&mut env, src);
    let d = read_jstr(&mut env, dst);
    jbytes(&env, &health_proto::build_p2p_ack(seq as u16, &s, &d, code as u32))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildSensorToggle<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    enabled: jboolean,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_sensor_toggle(enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildThresholdAlert<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    enabled: jboolean,
    threshold: jint,
) -> jbyteArray {
    jbytes(
        &env,
        &health_proto::build_threshold_alert(enabled != 0, threshold.clamp(30, 220) as u8),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildStepGoal<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    goal: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_step_goal(goal.max(1000) as u32))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildUserProfile<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    height_cm: jint,
    weight_kg: jint,
    age: jint,
    male: jboolean,
) -> jbyteArray {
    jbytes(
        &env,
        &health_proto::build_user_profile(
            height_cm.clamp(100, 230) as u8,
            weight_kg.clamp(30, 220) as u8,
            age.clamp(10, 110) as u8,
            male != 0,
        ),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildWatchLanguage<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    locale: JString<'local>,
    imperial: jboolean,
) -> jbyteArray {
    let loc = read_jstr(&mut env, locale);
    jbytes(&env, &health_proto::build_watch_language(&loc, imperial != 0))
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

    #[test]
    fn health_proto_archive_sleep_stress_dict_and_sensors() {
        // 1. Archive HR + SpO2 + RHR (07/0B)
        let base_ts: u32 = 1_797_800_000;
        let row1 = Tlv::new()
            .u8(5, 10) // +10 min
            .add(6, vec![0xC0, 0x03, 74, 98, 62]); // lo=0x80|0x40 (bpm), hi=0x03 (spo2+rhr)
        let outer = Tlv::new().u32(3, base_ts).sub(0x84, &row1);
        let frame = Tlv::new().sub(0x81, &outer);
        let samples = health_proto::parse_archive_samples(&frame);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].epoch_secs, u64::from(base_ts) + 600);
        assert_eq!(samples[0].bpm, Some(74));
        assert_eq!(samples[0].spo2, Some(98));
        assert_eq!(samples[0].rest_hr, Some(62));

        // 2. TruSleep sequence_data (700013) with sentinel SpO2=0xFFFFFFFF filtered out
        let mut sbuf = vec![0u8; 32];
        let st_ts: u32 = 1_797_810_000;
        let en_ts: u32 = st_ts + 28_800; // 8h
        let mk_field = |id: u32, dtype: u8, val: Vec<u8>| {
            Tlv::new().sub(0x82, &Tlv::new().u32(3, id).u8(4, dtype).add(5, val))
        };
        let mut inner = Tlv::new();
        for (id, dt, v) in [
            (700_013_245u32, 2u8, 88u32.to_be_bytes().to_vec()),
            (700_013_232, 2, 94u32.to_be_bytes().to_vec()),
            (700_013_580, 2, 68u32.to_be_bytes().to_vec()),
            (700_013_468, 2, u32::MAX.to_be_bytes().to_vec()), // sentinel -> must become None!
            (700_013_878, 2, 54u32.to_be_bytes().to_vec()),
            (700_013_886, 2, 13u32.to_be_bytes().to_vec()),
        ] {
            inner = inner.sub(0x81, &mk_field(id, dt, v));
        }
        let summary = inner.serialize();
        let mut details = Vec::new();
        for (dur_min, stage) in [(60u32, 1u8), (60, 1), (110, 2), (90, 3), (20, 4)] {
            details.extend_from_slice(&(dur_min * 60).to_le_bytes());
            details.push(stage);
            details.extend_from_slice(&[0, 0, 0]);
        }
        let mut hdr = vec![0u8; 32];
        hdr[0..4].copy_from_slice(&st_ts.to_be_bytes());
        hdr[4..8].copy_from_slice(&en_ts.to_be_bytes());
        hdr[10..12].copy_from_slice(&(summary.len() as u16).to_be_bytes());
        hdr[12..16].copy_from_slice(&(details.len() as u32).to_be_bytes());
        sbuf.extend_from_slice(&hdr);
        sbuf.extend_from_slice(&summary);
        sbuf.extend_from_slice(&details);
        let nights = health_proto::parse_trusleep_sequence(&sbuf);
        assert_eq!(nights.len(), 1);
        let n = &nights[0];
        assert_eq!(n.score, Some(88));
        assert_eq!(n.efficiency, Some(94));
        assert_eq!(n.avg_hr, Some(68));
        assert_eq!(n.avg_spo2, None);
        assert_eq!(n.avg_hrv, Some(54));
        assert_eq!(n.avg_breath_rate, Some(13));
        assert_eq!((n.light_min, n.deep_min, n.rem_min, n.awake_min), (120, 110, 90, 20));
        // Consecutive Light segments coalesced -> 4 total segments instead of 5
        assert_eq!(n.stages.len(), 4);

        // 3. Stress rrisqi_data.bin (version 3, 48B header + 66B record)
        let mut rbuf = vec![0u8; 48 + 66];
        let mut rec = vec![0u8; 66];
        rec[0..4].copy_from_slice(&st_ts.to_be_bytes());
        rec[4..8].copy_from_slice(&(st_ts + 60).to_be_bytes());
        rec[12] = 42;
        rec[13] = 2;
        rec[15] = 1;
        rbuf[48..48 + 66].copy_from_slice(&rec);
        let stress = health_proto::parse_stress_bin(&rbuf);
        assert_eq!(stress.len(), 1);
        assert_eq!((stress[0].score, stress[0].level), (42, 2));

        // 4. DictSync Blood Pressure (10002)
        let bp_vals = Tlv::new()
            .sub(0x88, &Tlv::new().u16(9, 2006).add(0x0A, 118u16.to_be_bytes().to_vec()))
            .sub(0x88, &Tlv::new().u16(9, 2007).add(0x0A, 76u16.to_be_bytes().to_vec()));
        let bp_rec = Tlv::new()
            .u64(5, u64::from(st_ts) * 1000)
            .u64(6, u64::from(st_ts) * 1000)
            .sub(0x87, &bp_vals);
        let bp_root = Tlv::new()
            .u16(2, 10002)
            .sub(0x83, &Tlv::new().sub(0x84, &bp_rec))
            .serialize();
        let mut payload = vec![0x01];
        payload.extend_from_slice(&bp_root);
        let recs = health_proto::parse_dict_sync_payload(&payload);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].dict_class, 10002);
        assert_eq!(recs[0].values, vec![(2006, 118.0), (2007, 76.0)]);

        // 5. Sensor & profile builders
        assert!(!health_proto::build_step_goal(10_000).is_empty());
        assert!(!health_proto::build_user_profile(175, 70, 26, true).is_empty());
        assert!(!health_proto::build_watch_language("ru-RU", false).is_empty());

        // 6. ECG binary parser (version=0, 1 record, 4 samples)
        let mut ebuf = vec![0u8; 32];
        ebuf[6..8].copy_from_slice(&0u16.to_be_bytes());
        ebuf[8] = 3;
        ebuf.extend_from_slice(b"ecg");
        let mut ehdr = vec![0u8; 56];
        ehdr[0..4].copy_from_slice(&st_ts.to_be_bytes());
        ehdr[4..8].copy_from_slice(&(st_ts + 30).to_be_bytes());
        ehdr[8..12].copy_from_slice(&4u32.to_be_bytes());
        ehdr[12..17].copy_from_slice(b"1.2.3");
        ehdr[44..48].copy_from_slice(&0u32.to_be_bytes());
        ehdr[48..50].copy_from_slice(&72u16.to_be_bytes());
        ebuf.extend_from_slice(&ehdr);
        for v in [0.1f32, 0.85f32, -0.2f32, 0.05f32] {
            ebuf.extend_from_slice(&v.to_be_bytes());
        }
        let ecgs = health_proto::parse_ecg_bin(&ebuf);
        assert_eq!(ecgs.len(), 1);
        assert_eq!(ecgs[0].avg_hr, 72);
        assert_eq!(ecgs[0].arrhythmia_label, "Sinus Rhythm");
        assert_eq!(ecgs[0].samples.len(), 4);

        // 7. GPS binary parser + GPX 1.1 export
        let mut gbuf = vec![0u8; 70];
        gbuf[0x20] = 0x03;
        gbuf[0x21..0x25].copy_from_slice(&st_ts.to_le_bytes());
        gbuf[0x25..0x2D].copy_from_slice(&139.7671f64.to_le_bytes());
        gbuf[0x2D..0x35].copy_from_slice(&35.6812f64.to_le_bytes());
        let mut grec = vec![0u8; 19];
        grec[0..2].copy_from_slice(&5i16.to_le_bytes());
        grec[4..8].copy_from_slice(&10.0f32.to_le_bytes());
        grec[8..12].copy_from_slice(&20.0f32.to_le_bytes());
        grec[15..17].copy_from_slice(&45i16.to_le_bytes());
        gbuf.extend_from_slice(&grec);
        let gpts = health_proto::parse_gps_bin(&gbuf);
        assert_eq!(gpts.len(), 1);
        assert!((gpts[0].lat - 35.6812).abs() < 0.01);
        assert_eq!(gpts[0].alt, Some(45.0));
        let gpx = health_proto::build_gpx_xml("Morning Run", &gpts);
        assert!(gpx.contains("<gpx ") && gpx.contains("Morning Run") && gpx.contains("<ele>45.0</ele>"));

        // 8. Watch Music, Apps, .hwt bump, DND, RaiseToWake, Camera, Quick Replies
        let m_tlv = Tlv::new().sub(0x82, &Tlv::new().sub(0x83, &Tlv::new().u16(4, 7).str(5, "Track").str(6, "Artist")));
        let songs = health_proto::parse_music_page(&m_tlv);
        assert_eq!(songs.len(), 1);
        assert_eq!((songs[0].id, songs[0].title.as_str()), (7, "Track"));

        let a_tlv = Tlv::new().sub(0x81, &Tlv::new().sub(0x82, &Tlv::new().str(3, "com.test.app").str(4, "1.0").str(6, "Test")));
        let apps = health_proto::parse_apps(&a_tlv);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].package, "com.test.app");

        assert_eq!(health_proto::bump_version("1.0.3").as_deref(), Some("1.0.4"));
        assert!(!health_proto::build_raise_to_wake(true).is_empty());
        assert!(!health_proto::build_dnd_set(true, 23, 0, 7, 0, 0x7F).is_empty());
        assert!(!health_proto::build_camera_setup(1).is_empty());
        assert_eq!(health_proto::parse_camera_event(&Tlv::new().u8(1, 2)), 2);

        let qr_body = health_proto::build_quick_replies_update(4, &["On my way!".into(), "OK".into()]);
        let qr_outer = Tlv::parse(&qr_body).unwrap();
        let qr_parsed = health_proto::parse_quick_replies_payload(qr_outer.get(7).unwrap());
        assert_eq!(qr_parsed, vec!["On my way!", "OK"]);
    }
}

// ============================================================================
// Watch D3 Pro Suite JNI (ECG, GPS/GPX, Music, Apps, .hwt, DND, Camera, Quick Replies)
// ============================================================================

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseEcgBin<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_bytes: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, file_bytes);
    let recs = health_proto::parse_ecg_bin(&raw);
    jstr(&mut env, &serde_json::to_string(&recs).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseWorkoutIndicesEx<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let list = Tlv::parse(&raw)
        .map(|t| health_proto::parse_workout_indices_ex(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&list).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseGpsBin<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    file_bytes: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, file_bytes);
    let pts = health_proto::parse_gps_bin(&raw);
    jstr(&mut env, &serde_json::to_string(&pts).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildGpxXml<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    title: JString<'local>,
    points_json: JString<'local>,
) -> jstring {
    let t = read_jstr(&mut env, title);
    let raw = read_jstr(&mut env, points_json);
    let pts: Vec<health_proto::GpsPoint> = serde_json::from_str(&raw).unwrap_or_default();
    jstr(&mut env, &health_proto::build_gpx_xml(&t, &pts))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildMusicInfoReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_music_info_req())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseMusicInfoReply<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw)
        .map(|t| health_proto::parse_music_info_reply(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&info).unwrap_or_else(|_| "{}".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildMusicListReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    frame: jint,
    end_frame: jint,
) -> jbyteArray {
    jbytes(
        &env,
        &health_proto::build_music_list_req(frame.max(0) as u16, end_frame.clamp(0, 65_535) as u16),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseMusicPage<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let songs = Tlv::parse(&raw)
        .map(|t| health_proto::parse_music_page(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&songs).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildMusicDeleteReq<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    song_id: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_music_delete_req(song_id.max(0) as u16))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildMusicMetaReply<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    idx: jint,
    title: JString<'local>,
    artist: JString<'local>,
) -> jbyteArray {
    let t = read_jstr(&mut env, title);
    let a = read_jstr(&mut env, artist);
    jbytes(&env, &health_proto::build_music_meta_reply(idx.max(0) as u16, &t, &a))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseAppParams<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let info = Tlv::parse(&raw)
        .map(|t| health_proto::parse_app_params(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&info).unwrap_or_else(|_| "{}".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseApps<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jstring {
    let raw = read_jbytes(&env, body);
    let apps = Tlv::parse(&raw)
        .map(|t| health_proto::parse_apps(&t))
        .unwrap_or_default();
    jstr(&mut env, &serde_json::to_string(&apps).unwrap_or_else(|_| "[]".into()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildAppUninstallReq<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    pkg: JString<'local>,
) -> jbyteArray {
    let p = read_jstr(&mut env, pkg);
    jbytes(&env, &health_proto::build_app_uninstall_req(&p))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBumpFaceVersion<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    ver: JString<'local>,
) -> jstring {
    let v = read_jstr(&mut env, ver);
    jstr(&mut env, &health_proto::bump_version(&v).unwrap_or_default())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildRaiseToWake<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    enabled: jboolean,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_raise_to_wake(enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildDndSet<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    enabled: jboolean,
    start_hour: jint,
    start_min: jint,
    end_hour: jint,
    end_min: jint,
    cycle_mask: jint,
) -> jbyteArray {
    jbytes(
        &env,
        &health_proto::build_dnd_set(
            enabled != 0,
            start_hour.clamp(0, 23) as u8,
            start_min.clamp(0, 59) as u8,
            end_hour.clamp(0, 23) as u8,
            end_min.clamp(0, 59) as u8,
            cycle_mask.clamp(0, 0x7F) as u8,
        ),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildDndDelete<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_dnd_delete())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildCameraSetup<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    state: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_camera_setup(state.clamp(0, 2) as u8))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeParseCameraEvent<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    body: JByteArray<'local>,
) -> jint {
    let raw = read_jbytes(&env, body);
    Tlv::parse(&raw)
        .map(|t| i32::from(health_proto::parse_camera_event(&t)))
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildQuickRepliesQuery<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seq: jint,
) -> jbyteArray {
    jbytes(&env, &health_proto::build_quick_replies_query(seq.max(0) as u16))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_nyades_pulse_NativeCore_nativeBuildQuickRepliesUpdate<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    seq: jint,
    replies_json: JString<'local>,
) -> jbyteArray {
    let raw = read_jstr(&mut env, replies_json);
    let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    jbytes(&env, &health_proto::build_quick_replies_update(seq.max(0) as u16, &list))
}
