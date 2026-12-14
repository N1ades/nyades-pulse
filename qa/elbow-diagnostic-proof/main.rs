//! Isolated client for the independent Win32 fake-host harness.
//! Builds directly with rustc: cannot start Pulse, SteamVR, VRChat or BLE.
#![allow(dead_code)]
#[path = "../../src/crypto.rs"]
mod crypto;
mod fixture_key;
#[path = "../../src/elbow_diagnostic/windows.rs"]
mod windows;
#[path = "../../src/elbow_diagnostic/wire.rs"]
mod wire;
use std::io;
use std::time::{Duration, Instant};
use windows::{Pipe, Qpc};
use wire::{Hand, Observation, Quality, Session};

fn fixture_report(status: &str, hand: Hand, now: Instant) -> Option<wire::Report> {
    if status == "stop" {
        return Some(wire::observe(None, now));
    }
    let (optical, watch, quality) = match status {
        "waiting" => (None, None, Quality::Missing),
        "ambiguous" => (Some((now, 42)), Some(now), Quality::Ambiguous),
        "diagnostic" => (Some((now, 42)), Some(now), Quality::Candidate),
        "stale" => (Some((now, 42)), Some(now), Quality::Stale),
        _ => return None,
    };
    Some(wire::observe(
        Some(Observation {
            hand,
            epoch: 42,
            optical,
            watch,
            oldest: Some(now),
            quality,
        }),
        now,
    ))
}
fn qa_server(name: &str) -> Option<u32> {
    let (pid, suffix) = name
        .strip_prefix(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.")?
        .split_once('.')?;
    if suffix.is_empty()
        || suffix.len() > 30
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    pid.parse().ok().filter(|&p| p != 0)
}
fn run() -> Result<(), i32> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [name, status, hand, rest @ ..] = args.as_slice() else {
        return Err(64);
    };
    let hold_ms = match rest {
        [] => 0,
        [n] => n.parse::<u64>().ok().filter(|&n| n <= 1800).ok_or(64)?,
        _ => return Err(64),
    };
    let hand = match hand.as_str() {
        "left" => Hand::Left,
        "right" => Hand::Right,
        _ => return Err(64),
    };
    let pid = qa_server(name).ok_or(64)?;
    if windows::session_id(pid) != windows::session_id(std::process::id()) {
        return Err(65);
    }
    let start = Instant::now();
    if fixture_report(status, hand, start).is_none() {
        return Err(64);
    }
    let key = fixture_key::Ephemeral::import(io::stdin().lock()).ok_or(67)?;
    let clock = Qpc::get().ok_or(69)?;
    let pipe = Pipe::open(name).ok_or(65)?;
    if pipe.server_pid() != Some(pid) {
        return Err(65);
    }
    let challenge = pipe.read::<{ wire::CHALLENGE_BYTES }>(500).ok_or(66)?;
    let mut session = Session::new(challenge).ok_or(66)?;
    let at = Instant::now();
    let tick = clock.now().ok_or(69)?;
    let report = fixture_report(status, hand, at).ok_or(64)?;
    if pipe.server_pid() != Some(pid) {
        return Err(65);
    }
    let packet = session.packet(report, tick, |d| key.sign(d)).ok_or(67)?;
    if !pipe.write(&packet, 500) {
        return Err(68);
    }
    if hold_ms != 0 {
        std::thread::sleep(Duration::from_millis(hold_ms))
    }
    Ok(())
}
fn main() {
    if let Err(code) = run() {
        std::process::exit(code)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qa_never_addresses_a_production_endpoint() {
        assert_eq!(
            qa_server(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.1"),
            None
        );
        assert_eq!(
            qa_server(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.123.test"),
            Some(123)
        );
        assert_eq!(
            qa_server(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.0.test"),
            None
        );
        assert_eq!(
            qa_server(r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.123.other\endpoint"),
            None
        );
    }
}
