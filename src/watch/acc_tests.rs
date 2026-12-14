//! Constructed descriptors and values only. No raw device captures.
use super::*;
fn msg(json: &str) -> Vec<u8> {
    let mut v = vec![0u8; 11];
    v[1] = 1;
    let mut n = json.len() + 1;
    while n >= 128 {
        v.push(n as u8 & 127);
        n >>= 7
    }
    v.push((n as u8) | 128);
    v.extend_from_slice(json.as_bytes());
    v.push(0);
    v
}
pub(in crate::watch) fn descriptor(slot: u8, kind: u8) -> Vec<u8> {
    msg(&format!(
        r#"{{"properties":{{11:true,12:true,13:true,14:true,15:true,16:true,2017:{{"sensorId":{slot},"sensorType":{kind},"accuracy":2,"resolution":0.0023928226}}}},"isSupportUTC":true}}"#
    ))
}
fn catalogue(m: &mut Motion, now: Instant) {
    for (slot, kind) in [(7, 1), (32, 4), (43, 5), (71, 3), (90, 6), (91, 8)] {
        m.input(2, &descriptor(slot, kind), now);
    }
}
pub(in crate::watch) fn ack(seq: u16, code: u16) -> Vec<u8> {
    format!("\0\x02DMSDP/1.0 {code} Reply\r\nDataSessionID: 71\r\nCSeq: {seq}\r\n\r\n\0")
        .into_bytes()
}
pub(in crate::watch) fn data(slot: u8, tick: u64) -> Vec<u8> {
    let mut v = vec![slot];
    v.extend_from_slice(&tick.to_be_bytes());
    v.extend_from_slice(&(1_800_000_000_000 + tick).to_be_bytes());
    for _ in 0..10 {
        for x in [-17i16, 518, -959] {
            v.extend_from_slice(&x.to_le_bytes());
        }
    }
    v
}
pub(in crate::watch) fn inspect(msg: Option<Tlv>, verb: &str, seq: u16) {
    let tlv = msg.expect("expected exactly one control write");
    let raw = tlv.get(1).unwrap();
    let s = std::str::from_utf8(raw).unwrap();
    assert!(s.contains("DataSessionID: 71\r\n") && s.contains(&format!("CSeq: {seq}\r\n")));
    assert!(s.ends_with(&format!("msdp_trigger_method: {verb}\0")));
}
fn begin(m: &mut Motion, at: Instant) -> Request {
    let req = Request::new(100);
    assert!(m.begin(req.clone(), at));
    let msg = m.step(at).unwrap();
    assert_eq!(msg.get(1).unwrap().len(), 16);
    assert!(m.step(at).is_none());
    req
}
fn open() -> (Motion, Request, Instant) {
    let mut m = Motion::default();
    let at = Instant::now();
    m.supported();
    let req = begin(&mut m, at);
    catalogue(&mut m, at);
    assert!(m.step(at + Duration::from_millis(449)).is_none());
    let t = at + Duration::from_millis(450);
    inspect(m.step(t), "ENABLE", 20000);
    m.input(2, &ack(20000, 200), t);
    assert_eq!(m.view.phase, Phase::Live);
    (m, req, t)
}
#[test]
fn acc_foreground_exact_17_frames_170_xyz_and_160_intervals_at_host() {
    let (mut m, req, t) = open();
    for i in 0..17 {
        let now = t + Duration::from_millis(102 * i);
        m.input(1, &data(71, 101 * i + 1), now);
        assert!(m.step(now).is_none());
    }
    assert_eq!(m.view.axes, Some([-17, 518, -959]));
    assert_eq!(m.view.count, 170);
    assert_eq!(m.view.rate_tenths, Some(980)); // 160 / 1.632
    let end = t + Duration::from_millis(1650);
    req.cancel();
    inspect(m.step(end), "DISABLE", 20001);
    assert_eq!(m.view.axes, None);
    m.input(2, &ack(20001, 200), end);
    assert!(m.step(end + Duration::from_millis(450)).is_none());
    assert_eq!(m.view.phase, Phase::Stopped);
    assert!(req.done());
}
#[test]
fn acc_no_auto_arm_and_no_start_while_catalogue_missing_or_conflicted() {
    let mut m = Motion::default();
    let now = Instant::now();
    assert!(!m.begin(Request::new(3), now));
    m.supported();
    for _ in 0..4 {
        assert!(m.step(now).is_none());
    }
    let req = begin(&mut m, now);
    assert!(!m.begin(Request::new(100), now));
    catalogue(&mut m, now);
    m.input(2, &descriptor(71, 4), now);
    assert!(m.step(now + Duration::from_secs(12)).is_none());
    assert!(req.done());
    assert_eq!(m.view.phase, Phase::Blocked);
}
#[test]
fn acc_late_enable_ok_is_not_stop_ack_and_no_automatic_recovery() {
    let (mut m, req, t) = open();
    req.cancel();
    inspect(m.step(t), "DISABLE", 20001);
    m.input(2, &ack(20000, 200), t);
    assert!(m.step(t + Duration::from_secs(4)).is_none());
    assert_eq!(m.view.phase, Phase::Unverified);
    assert!(!m.begin(Request::new(100), t));
}

use crate::crypto;
use crate::crypto::sha256;
#[test]
fn positive_and_truncated() {
    let mut list = List::default();
    let acc = msg(
        r#"{"properties":{11:true,12:true,13:false,2017:{"sensorId":35,"sensorType":3,"accuracy":2,"resolution":0.0024}},"isSupportUTC":true,"FrequencyList":"variable"}"#,
    );
    let gyro = msg(
        r#"{"properties":{"11":true,"12":true,"2017":"{\"sensorId\":42,\"sensorType\":4,\"accuracy\":2,\"resolution\":0.01}"}}"#,
    );
    list.ingest(&acc);
    assert_eq!(list.rows.len(), 1);
    assert!(!list.complete());
    list.ingest(&acc);
    list.ingest(&gyro);
    assert!(list.complete());
    assert_eq!(list.rows.len(), 2);
    assert_eq!(list.rows[0].kind, 3);
    assert_eq!(list.rows[0].id, 35);
    assert_eq!(list.rows[1].kind, 4);
    let mut broken = acc.clone();
    broken.truncate(19);
    assert!(desc(&broken).is_err());
    let mut alt = acc.clone();
    alt[1] = 2;
    assert!(desc(&alt).is_err());
    let mismatch = msg(
        r#"{"properties":{11:true,12:true,2017:{"sensorId":35,"sensorType":4,"accuracy":2,"resolution":0.01}}}"#,
    );
    list.ingest(&mismatch);
    assert!(list.conflict);
    assert!(!list.complete());
}
#[test]
fn unknown_is_not_absent() {
    assert!(!List::default().complete());
    let mut list = List::default();
    list.ingest(&msg(
        r#"{"properties":{2017:{"sensorId":3,"sensorType":1,"accuracy":1,"resolution":1}}}"#,
    ));
    assert_eq!(list.rows.len(), 1);
    assert!(!list.complete());
    assert_eq!(list.rows[0].kind, 1);
    list.ingest(&msg(
        r#"{"properties":{2017:{"sensorId":31,"sensorType":3}}}"#,
    ));
    assert_eq!(list.unknown, 1);
    assert!(!list.complete());
}
#[test]
fn apk_escapes_are_handled_but_not_ambiguous_values() {
    let text = r#"{\"properties\":{14:true,15:false,2017:\"{\\\"sensorType\\\":3,\\\"sensorId\\\":35,\\\"accuracy\\\":3,\\\"resolution\\\":0.0024}\"},\"isSupportUTC\":true}"#;
    let mut b = msg(text);
    *b.last_mut().unwrap() = 0x9a;
    let mut list = List::default();
    list.ingest(&b);
    assert_eq!(selected(&list, true).unwrap().id, 35);
    assert_eq!(selected(&list, true).unwrap().utc, Some(true));
    assert_eq!(selected(&list, false), None);
    list.ingest(&b);
    assert_eq!(selected(&list, true), None);
    for t in [
        r#"{"properties":{9:true,2017:{"sensorType":3,"sensorType":4,"sensorId":35,"accuracy":3,"resolution":1}}}"#,
        r#"{"properties":{9:true,2017:{"sensorType":3,"sensorId":35,"accuracy":3,"resolution":1}},"isSupportUTC":"maybe"}"#,
        r#"{"properties":{9:true,2017:{"sensorType":3,"sensorId":200,"accuracy":3,"resolution":1}}}"#,
        r#"{"properties":{9:true,2017:{"sensorType":3,"sensorId":35,"accuracy":3,"resolution":0}}}"#,
        r#"{"properties":{9:true,2017:{"sensorType":9,"sensorId":35,"accuracy":3,"resolution":1}}}"#,
    ] {
        let mut list = List::default();
        list.ingest(&msg(t));
        assert!(selected(&list, true).is_none());
    }
}
#[test]
fn independent_fixture_proves_previous_not_json_by_dropping_open_brace() {
    let mut list = List::default();
    for (len, kind, slot, prefix, hash) in [
        (
            330,
            1,
            70,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":1,\"sensorId\":70,\"accuracy\":0,\"resolution\":0.00052}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "7d8250db96b13edd4bcd0377a1f7f3abe56a8f1f914717efaac52e869a9bd41c",
        ),
        (
            336,
            3,
            71,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":3,\"sensorId\":71,\"accuracy\":1,\"resolution\":0.00062}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "da388e59a7d1cf77682326bb4cca8b89daddcf150790f83a01b9a22f5f2bf1d4",
        ),
        (
            338,
            4,
            72,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":4,\"sensorId\":72,\"accuracy\":2,\"resolution\":0.0007199999999999999}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "c0966bce419f0bbc3ebf81588feecefd94e08b52e98be1b7740cb82f5e6e1cfe",
        ),
        (
            329,
            5,
            73,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":5,\"sensorId\":73,\"accuracy\":3,\"resolution\":0.00082}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "a24a1c3545c7f4ebb0170eb71211bd86eec31a75fe46c78b93088f1de3e8850b",
        ),
        (
            328,
            8,
            74,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":8,\"sensorId\":74,\"accuracy\":4,\"resolution\":0.00092}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "561448b32cd4d22e869bd88557e359d011952ecbe1415ebb1e2e62414a68a308",
        ),
        (
            329,
            6,
            75,
            r#"{"properties":{2000:true,2001:true,2002:true,2003:true,2004:true,2005:true,2017:"{\"sensorType\":6,\"sensorId\":75,\"accuracy\":5,\"resolution\":0.00102}"},"isSupportUTC":true,"FrequencyList":"demo","mock":""#,
            "ec99d761e6d6114381014c4f5cd33bb6c9879d5782f84112c7bbede750b3987f",
        ),
    ] {
        let mut b = vec![0u8; 11];
        b[1] = 1;
        b.push(0x91);
        b.extend_from_slice(prefix.as_bytes());
        b.resize(len - 3, b'X');
        b.extend_from_slice(b"\"}\0");
        assert_eq!(
            crypto::hex_encode(&sha256(&b).unwrap()).to_lowercase(),
            hash
        );
        assert_eq!((b[11] & 128, b[12]), (128, b'{'));
        let old = std::str::from_utf8(&b[13..len - 1]).unwrap();
        assert!(read_json(old).is_none());
        list.ingest(&b);
        let it = list.rows.last().unwrap();
        assert_eq!((it.kind, it.id), (kind, slot));
        assert_eq!(it.utc, Some(true));
    }
    assert_eq!(
        (list.seen, list.rows.len(), list.expected, list.unknown),
        (6, 6, Some(6), 0)
    );
    let a = selected(&list, true).unwrap();
    assert_eq!((a.id, a.kind), (71, 3));
}
#[test]
fn strict_projection_ignores_only_unrelated_header_values() {
    let body = r#"{model:watch,"properties":{2000:true,2001:false,2017:"{\"sensorType\":3,\"sensorId\":35,\"accuracy\":2,\"resolution\":2.4e-3}"},"isSupportUTC":true,other:demo}"#;
    assert!(read_json(body).is_none());
    let mut list = List::default();
    list.ingest(&msg(body));
    let it = selected(&list, true).unwrap();
    assert_eq!((it.id, it.kind, it.utc), (35, 3, Some(true)));
    for v in [
        body.replace("properties", "unrelated"),
        body.replace("2017:", "2018:"),
        body.replace("2001:false", "2000:true"),
        body.replace("sensorType", "differentType"),
        body.replace("35,", "35.5,"),
        body.replace("isSupportUTC\":true", "isSupportUTC\":unknown"),
    ] {
        let mut bad = List::default();
        bad.ingest(&msg(&v));
        assert!(selected(&bad, true).is_none());
    }
}

#[test]
fn acc_control_verified_envelopes() {
    assert_eq!(
        crypto::hex_encode(&sha256(&SYNC).unwrap_or_default()).to_lowercase(),
        "6db576842877dbb4e52a9981a9c7bb6e87d74aecd0f5a6e1dfcd80a6abba4c42"
    );
    for (start, n, h) in [
        (
            true,
            186,
            "10c3076f0e77806ad87598d7f7e74c0a9f622b9ec158f30bdcce452839a970e5",
        ),
        (
            false,
            187,
            "f58c26c79701a215c56ce64a2d71e866f3d73084440a286a5d73164cb2d08000",
        ),
    ] {
        let v = method(35, start, if start { 20000 } else { 20001 });
        assert_eq!(v.len(), n);
        assert_eq!(
            crypto::hex_encode(&sha256(&v).unwrap_or_default()).to_lowercase(),
            h
        );
    }
}

#[test]
fn acc_plain_result_requires_matching_sequence_and_unambiguous_metadata() {
    let bare = b"\0\x02DMSDP/1.0 200 OK\r\nCSeq: 20000\r\n\r\n\0";
    assert_eq!(response(bare, 71), Some((20000, 200)));
    for head in [
        "CSeq: 20000\r\nCSeq: 20000",
        "CSeq: 20000\r\ncseq: 20001",
        "CSeq: +20000",
        "CSeq: 20000\r\nDataSessionID: 73",
        "CSeq: 20000\r\nDataSessionID: 71\r\nDataSessionID: 71",
        "CSeq: 20000\r\nServiceType: 4096",
        "CSeq: 20000\r\nCSeq 19999",
        "CSeq: 20000\r\nCSeq\0: 20000",
    ] {
        let body = format!("\0\x02DMSDP/1.0 200 OK\r\n{head}\r\n\r\n\0");
        assert!(response(body.as_bytes(), 71).is_none(), "ambiguous header");
    }
}
#[test]
fn acc_duplicate_catalogue_keys_cannot_invent_a_complete_catalogue() {
    let ambiguous = msg(
        r#"{"properties":{11:false,11:true,2017:{"sensorId":35,"sensorType":3,"accuracy":3,"resolution":1}},"isSupportUTC":true}"#,
    );
    assert!(desc(&ambiguous).is_err());
    let mut unbounded = descriptor(71, 3);
    let at = prefix_width(&unbounded[11..]).unwrap();
    unbounded.splice(11..11 + at, [0u8; 4]);
    assert!(desc(&unbounded).is_err());
}
#[test]
fn acc_drops_bad_samples_and_requests_one_stop_before_any_recovery() {
    for mode in 0..5 {
        let (mut m, r, t) = open();
        m.input(1, &data(71, 10), t);
        let mut sample = data(71, 11);
        match mode {
            0 => sample[0] = 0x7e,
            1 => sample[0] = 35,
            2 => {
                sample.pop();
            }
            3 => sample[..9].copy_from_slice(&data(71, 10)[..9]),
            _ => sample[9..17].copy_from_slice(&data(71, 9)[9..17]),
        }
        m.input(1, &sample, t);
        assert!(m.view.axes.is_none());
        inspect(m.step(t), "DISABLE", 20001);
        assert!(m.step(t).is_none());
        m.input(2, &ack(20001, 200), t);
        m.step(t + Duration::from_secs(1));
        assert!(r.done() && m.view.can_start());
        assert_eq!(m.view.count, 10);
    }
}
#[test]
fn acc_manual_reopen_reads_a_new_catalogue_advances_cseq_and_rejects_late_reports() {
    let (mut m, r, t) = open();
    r.cancel();
    inspect(m.step(t), "DISABLE", 20001);
    m.input(2, &ack(20001, 200), t);
    let now = t + Duration::from_secs(1);
    m.step(now);
    let r2 = begin(&mut m, now);
    catalogue(&mut m, now);
    let t2 = now + Duration::from_millis(451);
    inspect(m.step(t2), "ENABLE", 20002);
    m.input(2, &ack(20000, 200), t2);
    m.input(1, &data(71, 4), t2);
    assert!(m.view.axes.is_none());
    m.input(2, &ack(20002, 200), t2);
    m.input(1, &data(71, 5), t2);
    assert_eq!(m.view.count, 10);
    r2.cancel();
    inspect(m.step(t2), "DISABLE", 20003);
    m.input(2, &ack(20003, 200), t2);
    m.input(1, &data(71, 6), t2);
    assert_eq!(m.view.phase, Phase::Unverified);
    assert!(!m.view.can_start() && r2.done());
}
#[test]
fn acc_unclaimed_request_cancels_without_waiting_for_worker_or_shutdown_timeout() {
    let req = Request::new(1);
    req.cancel();
    assert!(req.done());
    let mut m = Motion::default();
    m.supported();
    assert!(!m.begin(req, Instant::now()));
}
