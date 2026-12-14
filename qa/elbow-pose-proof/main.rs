//! Offline process-to-process fixture. No framework/runtime/device dependencies.
//! The vetted C++ mock server generates and sends the temporary signing key.
#![allow(dead_code)]
#[path = "../../src/elbow_pose/client.rs"]
mod client;
#[path = "../../src/crypto.rs"]
mod crypto;
#[path = "../elbow-diagnostic-proof/fixture_key.rs"]
mod fixture_key;
mod peer;
#[path = "../../src/elbow_diagnostic/windows.rs"]
mod windows;
#[path = "../../src/elbow_pose/wire.rs"]
mod wire;
use std::io;
use std::time::Duration;
use wire::{Geometry, Hand, Identity, Lease, RawUpperArm, Times};

const PREFIX: &str = r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.";
const STEP: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    PoseStop,
    PoseDrop,
    ArmStop,
    ForeignEpoch,
}

struct Args<'a> {
    name: &'a str,
    pid: u32,
    hand: Hand,
    mode: Mode,
    hold_ms: u64,
}

fn parse_arg(args: &[String]) -> Option<Args<'_>> {
    let [name, pid, hand, mode, rest @ ..] = args else {
        return None;
    };
    let token = name.strip_prefix(PREFIX)?;
    if token.is_empty()
        || token.len() > 64
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || pid.starts_with('0')
        || !pid.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let pid = pid.parse::<u32>().ok()?;
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let hand = match hand.as_str() {
        "left" => Hand::Left,
        "right" => Hand::Right,
        _ => return None,
    };
    let mode = match mode.as_str() {
        "pose-stop" => Mode::PoseStop,
        "pose-drop" => Mode::PoseDrop,
        "arm-stop" => Mode::ArmStop,
        "foreign-epoch" => Mode::ForeignEpoch,
        _ => return None,
    };
    let hold_ms = match rest {
        [] => 0,
        [n] => n.parse::<u64>().ok().filter(|&n| n <= 500)?,
        _ => return None,
    };
    Some(Args {
        name,
        pid,
        hand,
        mode,
        hold_ms,
    })
}

fn identity() -> Identity {
    Identity {
        generation: 11,
        watch_session: 12,
        watch_stream: 13,
        optical_epoch: 14,
        origin_epoch: 15,
        mount_profile: 16,
        universe: 17,
    }
}

fn example(lease: Lease, hand: Hand, i: u8, optical: u64) -> Option<RawUpperArm> {
    let side = if hand == Hand::Left { -1. } else { 1. };
    let i = f64::from(i);
    let half_yaw = side * (0.06 + 0.02 * i);
    RawUpperArm::new(
        lease,
        Times {
            fused: optical,
            optical,
            imu_lower: optical.checked_sub(2_000_000)?,
            imu_upper: optical.checked_sub(1_500_000)?,
            arrival: optical.checked_sub(1_000_000)?,
        },
        Geometry {
            position: [side * (0.28 + i * 0.004), 1.38, -0.16],
            rotation_xyzw: [0., half_yaw.sin(), 0., half_yaw.cos()],
            head: [0., 1.64, 0.],
            wrist: [side * 0.4, 1.30, -0.25],
        },
    )
}

fn run() -> Result<(), i32> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    let args = parse_arg(&argv).ok_or(64)?;
    let lease = Lease::new(args.hand, identity()).ok_or(64)?;
    let peer = peer::FixturePeer::claim(args.pid).ok_or(65)?;
    let pipe = windows::Pipe::open_pose_ephemeral(args.name).ok_or(65)?;
    if !peer.valid(&pipe) {
        return Err(65);
    }
    let key = fixture_key::Ephemeral::import(io::stdin().lock()).ok_or(67)?;
    let clock = windows::Qpc::get().ok_or(69)?;
    let mut transport =
        client::Client::arm(pipe, lease, clock, move |p| peer.valid(p), |b| key.sign(b))
            .map_err(exit_code)?;
    let sign = |b: &[u8; wire::BODY_BYTES]| key.sign(b);
    match args.mode {
        Mode::ArmStop => {}
        Mode::ForeignEpoch => {
            std::thread::sleep(STEP);
            let bad = Lease::new(
                args.hand,
                Identity {
                    origin_epoch: 32,
                    ..identity()
                },
            )
            .ok_or(64)?;
            let f = example(bad, args.hand, 0, clock.now().ok_or(69)?).ok_or(67)?;
            return match transport.offer(f, sign) {
                Err(client::Error::Rejected) => Ok(()), // The mock expects complete withdrawal.
                Err(e) => Err(exit_code(e)),
                Ok(()) => Err(70),
            };
        }
        Mode::PoseStop | Mode::PoseDrop => {
            for i in 0..4 {
                std::thread::sleep(STEP);
                let frame = example(lease, args.hand, i, clock.now().ok_or(69)?).ok_or(67)?;
                transport.offer(frame, sign).map_err(exit_code)?;
            }
            // Let the mock commit the last pose before explicit Stop or EOF.
            std::thread::sleep(STEP);
        }
    }
    if args.hold_ms != 0 {
        std::thread::sleep(Duration::from_millis(args.hold_ms));
    }
    if args.mode == Mode::PoseDrop {
        return Ok(());
    }
    transport.stop(sign).map_err(exit_code)
}

fn exit_code(e: client::Error) -> i32 {
    match e {
        client::Error::Peer => 65,
        client::Error::Handshake => 66,
        client::Error::Rejected => 67,
        client::Error::Io => 68,
        client::Error::NoClock => 69,
    }
}

fn main() {
    if let Err(code) = run() {
        std::process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_v1_remote_or_production_and_checks_fixture_pid_and_token() {
        let names = [
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit-2_TEST",
                "55561",
                true,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Local.1",
                "55561",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Diagnostic.v1.QA.55561.test",
                "55561",
                false,
            ),
            (
                r"\\remote\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit",
                "55561",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.",
                "55561",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit.local",
                "55561",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit:extra",
                "55561",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit",
                "0",
                false,
            ),
            (
                r"\\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.unit",
                "055561",
                false,
            ),
        ];
        for (name, pid, expected) in names {
            let args = [name, pid, "left", "pose-stop"].map(str::to_owned);
            assert_eq!(parse_arg(&args).is_some(), expected, "{name} {pid}");
        }
    }
}
