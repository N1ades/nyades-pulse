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
const MOTION_KINDS: &[&str]=&["d3_batch","d3_paired","optical"];
fn motion_session(v: &Value) -> Option<&str> {
    let session=v.get("session")?.as_str()?;
    let (a,b)=session.split_once('-')?;
    if a.is_empty() || b.is_empty() || session.len()>32
        || ![a,b].iter().all(|s| s.bytes().all(|c|c.is_ascii_digit())) { return None; }
    Some(session)
}

fn motion_row(v: &Value) -> Option<(u64,u64,Value)> {
    let time=num(v,"logged_utc_ms")?;
    let mono=num(v,"session_us")?;
    let kind=allow(v,"kind",MOTION_KINDS)?;
    let qpc=v.get("qpc_ns").and_then(Value::as_str).and_then(|s| s.parse::<u64>().ok());
    let payload=match kind {
        "d3_batch" => {
            let axes:Vec<[i16;3]>=closed(v,"samples")?;
            if axes.is_empty() || axes.len()>64 {return None;}
            json!({"sensor":allow(v,"sensor",&["acc","gyro"])?,"samples":axes,"watch_utc_ms":num(v,"watch_utc_ms"),
                "tick":num(v,"tick"),"link_generation":num(v,"link_generation"),"stream_generation":num(v,"stream_generation")})
        }
        "d3_paired" => json!({"link_generation":num(v,"link_generation"),"stream_generation":num(v,"stream_generation"),
            "acc_tick":num(v,"acc_tick"),"gyro_tick":num(v,"gyro_tick"),
            "end_sequence":num(v,"end_sequence"),"count":num(v,"count")?.min(64)}),
        _ => {
            let axis=|k| {
                let x:[f64;3]=closed(v,k)?;
                x.iter().all(|n|n.is_finite() && n.abs()<10_000.).then_some(x)
            };
            json!({"left":v.get("left")?.as_bool()?,"head":axis("head")?,"hand":axis("hand")?,
                "right":axis("right")?,"up":axis("up")?,"forward":axis("forward")?,
                "origin_generation":num(v,"origin_generation"),"age_us":num(v,"age_us")})
        }
    };
    let mut entry=payload;
    entry["kind"]=json!(kind);
    entry["logged_utc_ms"]=json!(time);
    entry["qpc_ns"]=json!(qpc.map(|n| n.to_string()));
    entry["session_us"]=json!(mono);
    Some((time,mono,entry))
}

fn motion(dir: &Path) -> String {
    const WINDOW_MS:u64=600_000;
    const BUDGET:usize=11*1024*1024;
    let (names,file_limit)=if cfg!(feature="vr-diagnostic-capture") {
        (super::REPLAY_FILES,32*1024*1024)
    } else {
        (super::MOTION_FILES,8*1024*1024)
    };
    let mut latest=None;
    let mut min=None;
    let mut bytes=0;
    let mut session=None;
    let mut output=Vec::new();
    let mut truncated=false;
    let mut capture_incomplete=false;
    'files: for (i,name) in names.into_iter().enumerate() {
        let path=dir.join(name);
        let Some(blob)=input(&path,file_limit) else {
            if i == 0 { capture_incomplete=std::fs::symlink_metadata(path).is_ok(); break; }
            continue;
        };
        let mut malformed=false;
        for line in blob.rsplit(|x|*x==b'\n').filter(|s|!s.iter().all(u8::is_ascii_whitespace)) {
            let Some(v)= (line.len()<=4096).then(||serde_json::from_slice::<Value>(line).ok()).flatten() else {
                malformed=true;
                continue;
            };
            if allow(&v,"kind",MOTION_KINDS).is_none() {continue;}
            if num(&v,"schema") != Some(1) {capture_incomplete=true; break 'files;}
            let Some(id)=motion_session(&v) else {
                capture_incomplete=true;
                if session.is_none() {break 'files;}
                continue;
            };
            let target=session.get_or_insert_with(||id.to_owned());
            if target!=id {continue;}
            let Some((at,mono,row))=motion_row(&v) else {capture_incomplete=true;continue;};
            let (end,_)=*latest.get_or_insert((mono,at));
            // File order can differ slightly across producers. Never admit future or old samples.
            if !end.checked_sub(mono).is_some_and(|age_us| age_us<=WINDOW_MS*1000) {continue;}
            let row=row.to_string();
            if bytes+1+row.len()>BUDGET {
                truncated=true;
                break 'files;
            }
            if min.is_none_or(|(t,_)| mono<t) { min=Some((mono,at)); }
            bytes+=1+row.len();
            output.push((mono,row));
        }
        // No recovery from older runs when current data are damaged without a run ID.
        if i==0 && malformed {
            capture_incomplete=true;
            if session.is_none(){break;}
        }
    }
    output.sort_by_key(|(mono,_)| *mono);
    let span=latest.zip(min).map_or(0,|((b,_),(a,_))|b.saturating_sub(a)/1000);
    let start_wall=min.map(|(_,utc)|utc);
    let end_wall=latest.map(|(_,utc)|utc);
    let changed=end_wall.zip(start_wall).is_some_and(|(b,a)| b.checked_sub(a).is_none_or(|d| d.abs_diff(span)>2000));
    let mut metadata=json!({"start_utc_ms":start_wall,"end_utc_ms":end_wall,"window_ms":span,"wall_clock_jump_observed":changed,
        "max_window_ms":WINDOW_MS,"export_limit_reached":truncated,"capture_incomplete":capture_incomplete,"count":output.len()}).to_string();
    let _=metadata.pop(); // Remove the canonical object's closing brace.
    format!("{metadata},\"records\":[{}]}}",output.into_iter().map(|(_,row)|row).collect::<Vec<_>>().join(","))
}

#[cfg(test)]
fn gather(dir: &Path) -> Option<String> { gather_report(dir,false) }

pub(super) fn gather_report(dir: &Path, include_motion: bool) -> Option<String> {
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
    if !include_motion && app.is_empty() && driver.is_empty() { return None; }
    let report=json!({"report_schema":"nyades-pulse-bug-report/v1","pulse_version":VERSION,
        "older_events_omitted":limited,"app_events":app,"driver_runs":driver});
    if !include_motion { return serde_json::to_string_pretty(&report).ok(); }
    let mut report=serde_json::to_string(&report).ok()?;
    let _=report.pop();
    report.push_str(",\"motion\":");
    report.push_str(&motion(dir));
    report.push('}');
    Some(report)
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

#[cfg(test)]
#[test]
fn raw_movement_requires_explicit_report_and_uses_recent_window() {
    let dir = std::env::temp_dir().join(format!("pulse-motion-report-{}-{}",
        std::process::id(), super::utc().unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pulse.log"),"{\"schema\":1,\"subsystem\":\"App\",\"operation\":\"Panic\",\"outcome\":\"Failed\"}\n").unwrap();
    std::fs::write(dir.join("motion-replay.jsonl"), concat!(
        "{\"schema\":1,\"kind\":\"d3_batch\",\"session\":\"400-77\",\"logged_utc_ms\":400,\"session_us\":1000,\"sensor\":\"acc\",\"samples\":[[77,78,79]]}\n",
        "{\"schema\":1,\"kind\":\"d3_batch\",\"session\":\"700000-78\",\"logged_utc_ms\":700000,\"session_us\":700000000,\"sensor\":\"gyro\",\"samples\":[[111,-222,333]],\"personal_message\":\"SECRET_CAM\"}\n",
        "{\"schema\":1,\"kind\":\"d3_batch\",\"session\":\"700000-78\",\"logged_utc_ms\":700450,\"session_us\":700450000,\"sensor\":\"acc\",\"samples\":[[1,2,3]]}\n",
        "{\"schema\":1,\"kind\":\"camera\",\"logged_utc_ms\":700000,\"payload\":\"camera_image\"}\n",
    )).unwrap();
    let normal = gather_report(&dir,false).unwrap();
    assert!(!normal.contains("samples"));
    let detailed = gather_report(&dir,true).unwrap();
    let v:Value=serde_json::from_str(&detailed).unwrap();
    assert_eq!(v["motion"]["window_ms"],450);
    assert_eq!(v["motion"]["records"].as_array().unwrap().len(),2);
    assert_eq!(v["motion"]["records"][0]["samples"][0],json!([111,-222,333]));
    assert!(!detailed.contains("SECRET_CAM") && !detailed.contains("camera_image"));
}

#[cfg(test)]
#[test]
fn raw_movement_window_ignores_backward_wall_clock_jump() {
    let dir = std::env::temp_dir().join(format!("pulse-motion-clock-{}-{}",
        std::process::id(), super::utc().unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    let row = |wall,mono,axes| json!({"schema":1,"kind":"d3_batch","session":"123-45",
        "logged_utc_ms":wall,"session_us":mono,"sensor":"acc","samples":[axes]}).to_string();
    let rows = [row(3_000_000,1000,[900,0,0]), row(2_900_000,610_100_000,[10,20,30]),
        row(2_000_000,620_100_000,[40,50,60])].join("\n");
    std::fs::write(dir.join("motion-replay.jsonl"), rows).unwrap();
    let detail:Value=serde_json::from_str(&gather_report(&dir,true).unwrap()).unwrap();
    assert_eq!(detail["motion"]["count"],2);
    assert_eq!(detail["motion"]["window_ms"],10_000);
    assert_eq!(detail["motion"]["records"][0]["samples"][0],json!([10,20,30]));
}


#[cfg(test)]
#[test]
fn damaged_latest_motion_never_falls_back_to_older_session() {
    let dir = std::env::temp_dir().join(format!("pulse-motion-damaged-{}-{}",
        std::process::id(), super::utc().unwrap()));
    std::fs::create_dir_all(&dir).unwrap();
    let old = r#"{"schema":1,"kind":"d3_batch","session":"123-45","sensor":"acc","session_us":100,"logged_utc_ms":700000,"samples":[[99,99,99]]}"#;
    std::fs::write(dir.join("motion-replay.jsonl.1"),old).unwrap();
    for current in [
        r#"{"schema":1,"kind":"d3_batch","session":"124-46","sensor":"acc","logged_utc_ms":700100,"samples":[[1,2,3]]}"#,
        r#"{"schema":1,"kind":"d3_batch","session":"124-46","logg"#,
    ] {
        std::fs::write(dir.join("motion-replay.jsonl"),current).unwrap();
        let data:Value=serde_json::from_str(&gather_report(&dir,true).unwrap()).unwrap();
        assert_eq!(data["motion"]["capture_incomplete"],true);
        assert_eq!(data["motion"]["count"],0);
        assert!(!data.to_string().contains("[99,99,99]"));
    }
}

