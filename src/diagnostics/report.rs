//! Report is rebuilt from closed event names and numbers, never copied raw.
use super::{FILES, MAX_FILE, Operation, Outcome, Reason, Subsystem, VERSION, ordinary};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::VecDeque, fs::{File, OpenOptions}, io::{self, Read}, path::Path};

const LAST: usize = 750;
const DRIVER_EVENTS: &[&str] = &["factory","driver_init","register","activate","deactivate","cleanup",
    "state_changed","origin_change","role_change","standby","wake","pipe"];
const DRIVER_REASONS: &[&str] = &["none","disabled","waiting_role","waiting_source","unqualified",
    "awaiting_start","waiting_pose","valid","lost","host_rejected","client_verified","peer_rejected",
    "invalid_signature_or_frame","auth_challenge","parsed_stop","disconnected","policy_missing",
    "event_overflow","callback","origin_reset","fixed_role_changed","paused","ambiguous",
    "diagnostic_only","stale","wrong_interface","init_failed"];

fn closed<T: DeserializeOwned>(v: &Value, k: &str) -> Option<T> {
    serde_json::from_value(v.get(k)?.clone()).ok()
}
fn num(v: &Value, k: &str) -> Option<u64> { v.get(k)?.as_u64() }
fn version(v: &Value, k: &str) -> Option<String> {
    let ver = v.get(k)?.as_str()?;
    let stable_driver=if k == "driver" { ver.strip_suffix("-health") } else { None };
    let (main, tail) = stable_driver.map_or_else(
        || ver.split_once("-rc.").map_or((ver, None), |(a,b)| (a,Some(b))),
        |main| (main, None),
    );
    let digits = |s: &str| !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit());
    if main.split('.').count() != 3 || !main.split('.').all(digits) || !tail.is_none_or(digits) { return None; }
    Some(ver.to_owned())
}
fn allow<'a>(v: &Value, k: &str, list: &'a [&'a str]) -> Option<&'a str> {
    let field = v.get(k)?.as_str()?;
    list.iter().copied().find(|&s| s == field)
}
fn sanitize(v: &Value) -> Option<Value> {
    if num(v,"schema")? != 1 { return None; }
    if v.get("kind").and_then(Value::as_str) == Some("dropped") {
        return Some(json!({"event":"dropped","count":num(v,"count")?,"utc_unix_ms":num(v,"utc_unix_ms")}));
    }
    let timestamp = num(v,"utc_unix_ms");
    if v.get("subsystem").and_then(Value::as_str) == Some("WristCalibration") {
        let op=allow(v,"operation",&["start","phase","reason","accept","retry","timeout","stop","rotation_window","rest_window","paired_windows"])?;
        let reason = v.get("reason").and_then(Value::as_str).and_then(|s| Reason::from_code(s).0);
        return Some(json!({"subsystem":"WristCalibration","operation":op,"reason":reason,
            "utc_unix_ms":timestamp,"elapsed_ms":num(v,"elapsed_ms"),"step":num(v,"step"),
            "version":version(v,"version")}));
    }
    let (sub,op,out): (Subsystem,Operation,Outcome) = (closed(v,"subsystem")?,closed(v,"operation")?,closed(v,"outcome")?);
    Some(json!({"subsystem":format!("{sub:?}"),"operation":format!("{op:?}"),"outcome":format!("{out:?}"),
        "utc_unix_ms":timestamp,"elapsed_ms":num(v,"elapsed_ms"),"version":version(v,"version")}))
}
fn sanitize_driver(v: &Value) -> Option<Value> {
    Some(json!({"event":allow(v,"event",DRIVER_EVENTS)?,
        "reason":allow(v,"reason",DRIVER_REASONS)?,
        "side":allow(v,"side",&["left","right","none"])?,
        "elapsed_ms":num(v,"elapsed_ms")?,
        "repeat":num(v,"repeat"),"startup":v.get("startup").and_then(Value::as_bool)}))
}
fn open_read(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Hold the final name; don't follow a substituted reparse point.
        options.share_mode(3).custom_flags(0x0020_0000 | 0x0010_0000);
    }
    options.open(path)
}
fn input(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let f = open_read(path).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() || !ordinary(&meta) || meta.len() > cap { return None; }
    let mut out = Vec::new();
    f.take(cap + 1).read_to_end(&mut out).ok()?;
    ((out.len() as u64) <= cap).then_some(out)
}
#[cfg(windows)]
fn driver_dir_guard(dir: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let f = OpenOptions::new().access_mode(0x80).share_mode(3)
        .custom_flags(0x0200_0000 | 0x0020_0000 | 0x0010_0000).open(dir)?;
    let meta=f.metadata()?;
    if !meta.is_dir() || !ordinary(&meta) { return Err(io::Error::from(io::ErrorKind::PermissionDenied)); }
    Ok(f)
}
#[cfg(not(windows))]
fn driver_dir_guard(dir: &Path) -> io::Result<File> {
    if !ordinary(&std::fs::symlink_metadata(dir)?) { return Err(io::Error::from(io::ErrorKind::PermissionDenied)); }
    File::open(dir)
}
fn records(blob: &[u8]) -> impl Iterator<Item=Value> + '_ {
    blob.split(|b| *b == b'\n').filter_map(|line| {
        if line.len() > 4096 { return None; }
        serde_json::from_slice::<Value>(line).ok()
    })
}
pub(super) fn gather(dir: &Path) -> Option<String> {
    let mut app = VecDeque::new();
    let mut limited = false;
    for name in FILES.into_iter().rev() {
        let Some(blob)=input(&dir.join(name),MAX_FILE) else { continue };
        for event in records(&blob).filter_map(|v| sanitize(&v)) {
            if app.len() == LAST { app.pop_front(); limited=true; }
            app.push_back(event);
        }
    }
    let mut driver = Vec::new();
    let health = dir.join("DriverHealth");
    if let Ok(_guard)=driver_dir_guard(&health) {
        for (slot,file) in [("previous","elbow-driver-previous.jsonl"),("current","elbow-driver-current.jsonl")] {
            let Some(blob)=input(&health.join(file),16*1024) else { continue; };
            let mut rows=records(&blob);
            let Some(head)=rows.next() else {continue};
            if head.get("schema").and_then(Value::as_str) != Some("nyades-elbow-health/v1") {continue;}
            let events=rows.filter_map(|v|sanitize_driver(&v)).take(80).collect::<Vec<_>>();
            driver.push(json!({"slot":slot,"driver_version":version(&head,"driver"),"protocol":num(&head,"protocol"),
                "events":events}));
        }
    }
    if app.is_empty() && driver.is_empty() { return None; }
    let report=json!({"report_schema":"nyades-pulse-bug-report/v1","pulse_version":VERSION,
        "older_events_omitted":limited,"app_events":app,"driver_runs":driver});
    serde_json::to_string_pretty(&report).ok()
}

#[cfg(test)]
mod tests {
use super::*;
#[test]
fn report_exports_only_known_data_and_no_raw_trace() {
    use serde_json::json;
    let entry = json!({"schema":1,"version":"0.3.0-rc.32","subsystem":"Bluetooth",
        "operation":"Connect","outcome":"Failed","elapsed_ms":20,"utc_unix_ms":12345,
        "pairing_key":"PRIVATE_SECRET","path":"C:\\Users\\private","values":[7,8,9]});
    let safe = sanitize(&entry).unwrap();
    assert_eq!(safe["subsystem"], "Bluetooth");
    assert_eq!(safe["utc_unix_ms"], 12345);
    assert!(!safe.to_string().contains("PRIVATE_SECRET"));
    assert!(sanitize(&json!({"schema":1,"subsystem":"unique_username","operation":"Connect","outcome":"Failed"})).is_none());
    assert!(sanitize(&json!({"schema":1,"kind":"optical","head":[1.,2.,3.]})).is_none());
}


}
#[cfg(test)]
#[test]
fn report_reads_stable_app_and_driver_but_never_qa_replay() {
    let dir = std::env::temp_dir().join(format!("pulse-safe-report-test-{}-{}",
        std::process::id(), super::utc().unwrap()));
    let health = dir.join("DriverHealth");
    std::fs::create_dir_all(&health).unwrap();
    let row = "{\"schema\":1,\"subsystem\":\"App\",\"operation\":\"Panic\",\"outcome\":\"Failed\",\"private\":\"RAW_PANIC_TEXT\"}\n";
    std::fs::write(dir.join("pulse.log"),row.repeat(LAST+1)).unwrap();
    std::fs::write(dir.join("vr-replay.jsonl"),"{\"raw_axes\":[777,888,999]}\n").unwrap();
    std::fs::write(health.join("elbow-driver-current.jsonl"), concat!(
        "{\"schema\":\"nyades-elbow-health/v1\",\"driver\":\"0.1.0-health\",\"protocol\":1}\n",
        "{\"event\":\"register\",\"reason\":\"host_rejected\",\"elapsed_ms\":2,\"side\":\"left\",\"authentication_secret\":\"MUST_NOT_EXPORT\"}\n",
        "{\"event\":\"pose_accepted\",\"reason\":\"valid\",\"elapsed_ms\":3,\"side\":\"left\"}\n",
    )).unwrap();
    let report = gather(&dir).unwrap();
    let value: Value=serde_json::from_str(&report).unwrap();
    assert_eq!(value["app_events"].as_array().unwrap().len(), LAST);
    assert_eq!(value["older_events_omitted"], true);
    assert_eq!(value["driver_runs"][0]["events"][0]["reason"], "host_rejected");
    assert_eq!(value["driver_runs"][0]["driver_version"], "0.1.0-health");
    assert_eq!(value["driver_runs"][0]["events"].as_array().unwrap().len(), 1);
    for marker in ["RAW_PANIC_TEXT","raw_axes","MUST_NOT_EXPORT","pose_accepted"] {
        assert!(!report.contains(marker));
    }
}

