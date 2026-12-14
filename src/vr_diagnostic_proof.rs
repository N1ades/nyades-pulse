//! Smoke-only entry for the private QA binary. Never starts the normal app,
//! a VR worker, a watch session, a sender, or an external process.
use std::{env,fs,os::windows::fs::MetadataExt,path::Path,time::Duration};

const FLAG: &str = "--pulse-vr-diagnostic-proof";
const MARKER: &[u8] = b"nyades-vr-diagnostic-proof-v1";
const REPARSE: u32 = 0x400;

fn fresh_profile(root: &Path) -> bool {
    if !root.is_absolute() ||
       !root.file_name().and_then(|n| n.to_str()).is_some_and(|s| s.starts_with("vr-diagnostic-proof-")) {
        return false;
    }
    let Ok(parent) = fs::symlink_metadata(root) else { return false; };
    if !parent.file_type().is_dir() || parent.file_attributes() & REPARSE != 0 { return false; }
    let marker = root.join(".nyades-vr-proof");
    let Ok(meta) = fs::symlink_metadata(&marker) else { return false; };
    if !meta.file_type().is_file() || meta.file_attributes() & REPARSE != 0 || meta.len() != MARKER.len() as u64 {
        return false;
    }
    let Ok(mut children) = fs::read_dir(root) else { return false; };
    // Empty except for the exact marker. No profile, build or remembered app data can be reused.
    if !children.next().is_some_and(|p| p.is_ok_and(|e| e.path() == marker)) || children.next().is_some() { return false; }
    fs::read(marker).is_ok_and(|contents| contents == MARKER)
}

pub(crate) fn early_entry() -> Option<i32> {
    let mut args = env::args_os().skip(1);
    if args.next()?.as_os_str() != FLAG { return None; }
    if args.next().is_some() { return Some(64); }
    let Some(profile) = env::var_os("NYADES_DIAGNOSTIC_PROOF_PROFILE") else { return Some(64); };
    if ["LOCALAPPDATA","APPDATA","USERPROFILE"].iter().any(|k| env::var_os(k).as_ref()!=Some(&profile))
        || !fresh_profile(Path::new(&profile)) {
        return Some(64);
    }

    use crate::diagnostics::{Operation as Op,Outcome as Out,Subsystem as Sub,forensics,record};
    record(Sub::App,Op::Startup,Out::Started);
    forensics::lifecycle(None,None);
    forensics::sensor(77,42,0,101,0,&[[0,0,1024];10]);
    forensics::sensor(77,42,1,101,0,&[[0,0,0];10]);
    forensics::paired(77,42,10,10,101,101);
    forensics::preview_gate(forensics::StartGate::SensorsUnavailable,Some(true),0);
    forensics::preview_stop("Open SteamVR yourself to continue",Some(true));
    record(Sub::App,Op::Shutdown,Out::Complete);
    if !crate::diagnostics::flush(Duration::from_millis(250)) { return Some(71); }
    let dir = Path::new(&profile).join("NyadesPulse");
    let done = ["pulse.log","vr-replay.jsonl"].iter()
        .all(|p| fs::metadata(dir.join(p)).is_ok_and(|m| m.is_file() && m.len()>0));
    Some(if done {0} else {71})
}
