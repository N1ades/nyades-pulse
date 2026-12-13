//! Explicit local import and export only. No raw samples, identifiers, times or inferred side.
//! The CRC detects damaged text; it does not authenticate a third-party profile.
//! Loading coefficients must never start a sensor or restore a pose.
use super::calibration::{CaseAxes, Fit, V, cross, dot, norm, sub};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TowardHand {
    Twelve,
    Three,
    Six,
    Nine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wear {
    pub side: Side,
    pub toward_hand: TowardHand,
}

const TITLE: &str = "Nyades Pulse D3 paired motion calibration v1";
const BAD: &str = "The calibration could not be verified.";
const IO: &str = "The local calibration could not be saved or verified.";
const MAX_TEXT: usize = 4096;

fn checked_basis([a, b, c]: [V; 3]) -> bool {
    [a, b, c].into_iter().all(|v| (norm(v) - 1.).abs() < 1e-8)
        && dot(a, b).abs() < 1e-8
        && norm(sub(cross(a, b), c)) < 1e-8
}
fn checked(f: Fit) -> bool {
    // A signed, unclipped XYZ norm cannot exceed sqrt(3) * 32767.
    // Protect the parser against non-finite arithmetic and impossible fits.
    let max_xyz = 3_f64.sqrt() * 32767.;
    // Include old 30..135-degree exports. The largest possible
    // integrated delta is bounded by the step watchdog on the two
    // clocks, not by an obsolete deadline for the operator's turn.
    // The integrated vector must have a norm above the unit() tolerance.
    let max_turn = (super::trial::IDLE_MS as f64 + 1.) * 0.001;
    let min_gain = 30_f64.to_radians() / (2. * max_xyz * max_turn);
    let max_gain = 135_f64.to_radians() / 1e-8;
    (1e-8..=max_xyz).contains(&f.one_g)
        && (min_gain..=max_gain).contains(&f.gain)
        && f.zero.into_iter().all(|x| x.abs() <= 32767.)
        && f.errors
            .into_iter()
            .all(|e| (0.0..=3_f64.to_radians()).contains(&e))
        && checked_basis(f.gyro)
        && checked_basis(f.acc)
        && f.case
            .is_none_or(|frame| matches!(frame.support_sign, -1 | 1) && checked_basis(frame.axes))
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut value = u32::MAX;
    for &b in bytes {
        value ^= u32::from(b);
        for _ in 0..8 {
            value = (value >> 1) ^ (0xedb88320 & 0_u32.wrapping_sub(value & 1));
        }
    }
    !value
}
fn array(v: V) -> String {
    v.map(|n| n.to_string()).join(",")
}
fn rows(v: [V; 3]) -> String {
    v.map(array).join(";")
}
fn encode(f: Fit, wear: Option<Wear>) -> Option<String> {
    if !checked(f) {
        return None;
    }
    let (side, edge) = match wear {
        None => ("unknown", "unknown"),
        Some(w) => (
            match w.side {
                Side::Left => "left",
                Side::Right => "right",
            },
            match w.toward_hand {
                TowardHand::Twelve => "12",
                TowardHand::Three => "3",
                TowardHand::Six => "6",
                TowardHand::Nine => "9",
            },
        ),
    };
    let (sign, axes) = f.case.map_or((0, "unknown".to_owned()), |v| {
        (v.support_sign, rows(v.axes))
    });
    let body = format!(
        "{TITLE}\nacc_counts_per_g={}\ngyro_rad_s_per_count={}\ngyro_bias_counts={}\ngyro_basis={}\nacc_basis={}\nturn_errors_rad={}\ncase_3_12_face={axes}\nsupport_sign={sign}\nwrist={side}\nedge_toward_hand={edge}\n",
        f.one_g,
        f.gain,
        array(f.zero),
        rows(f.gyro),
        rows(f.acc),
        array(f.errors)
    );
    let text = format!("{body}crc32={:08x}\n", crc32(body.as_bytes()));
    (text.len() <= MAX_TEXT).then_some(text)
}
fn parse_vector(v: &str) -> Option<V> {
    let mut i = v.split(',');
    let a = [
        i.next()?.parse().ok()?,
        i.next()?.parse().ok()?,
        i.next()?.parse().ok()?,
    ];
    i.next().is_none().then_some(a)
}
fn parse_rows(v: &str) -> Option<[V; 3]> {
    let mut i = v.split(';');
    let a = [
        parse_vector(i.next()?)?,
        parse_vector(i.next()?)?,
        parse_vector(i.next()?)?,
    ];
    i.next().is_none().then_some(a)
}
/// Verify the exact version, field sequence, numeric representation and checksum.
/// This parses a supplied buffer only. There is no profile lookup on startup.
pub(super) fn decode(text: &str) -> Option<(Fit, Option<Wear>)> {
    if text.len() > MAX_TEXT || !text.is_ascii() {
        return None;
    }
    let mut i = text.lines();
    if i.next()? != TITLE {
        return None;
    }
    let mut next = |prefix: &str| i.next()?.strip_prefix(prefix);
    let one_g = next("acc_counts_per_g=")?.parse().ok()?;
    let gain = next("gyro_rad_s_per_count=")?.parse().ok()?;
    let zero = parse_vector(next("gyro_bias_counts=")?)?;
    let gyro = parse_rows(next("gyro_basis=")?)?;
    let acc = parse_rows(next("acc_basis=")?)?;
    let errors = parse_vector(next("turn_errors_rad=")?)?;
    let frame = next("case_3_12_face=")?;
    let sign = next("support_sign=")?.parse::<i8>().ok()?;
    let case = match (frame, sign) {
        ("unknown", 0) => None,
        (_, 1 | -1) => Some(CaseAxes {
            axes: parse_rows(frame)?,
            support_sign: sign,
        }),
        _ => return None,
    };
    let wear = match (next("wrist=")?, next("edge_toward_hand=")?) {
        ("unknown", "unknown") => None,
        (side, edge) => Some(Wear {
            side: match side {
                "left" => Side::Left,
                "right" => Side::Right,
                _ => return None,
            },
            toward_hand: match edge {
                "12" => TowardHand::Twelve,
                "3" => TowardHand::Three,
                "6" => TowardHand::Six,
                "9" => TowardHand::Nine,
                _ => return None,
            },
        }),
    };
    let fit = Fit {
        one_g,
        gain,
        zero,
        gyro,
        acc,
        errors,
        case,
    };
    // Strict re-encoding verifies the checksum and rejects duplicates/trailing input.
    (encode(fit, wear)? == text).then_some((fit, wear))
}
const NOT_PROFILE: &str = "Select a complete local Pulse calibration profile.";
fn is_profile_name(s: &str) -> bool {
    if s == "arm-calibration-v1.txt" {
        return true;
    }
    let Some(part) = s
        .strip_prefix("arm-calibration-v1-")
        .and_then(|v| v.strip_suffix(".txt"))
    else {
        return false;
    };
    part.parse::<u32>()
        .is_ok_and(|n| n >= 2 && part == n.to_string())
}
fn ordinary(meta: &fs::Metadata) -> bool {
    if meta.is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points and offline placeholders are not local calibration files.
        if meta.file_attributes() & (0x400 | 0x1000) != 0 {
            return false;
        }
    }
    true
}
#[cfg(test)]
fn expected_directory(folder: &Path) -> bool {
    let Some(name) = folder
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("pulse-fit-test-"))
    else {
        return false;
    };
    let mut parts = name.split('-');
    folder.parent() == Some(std::env::temp_dir().as_path())
        && (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|n| n.is_ascii_digit()))
        })
        && parts.next().is_none()
}
#[cfg(not(test))]
fn expected_directory(folder: &Path) -> bool {
    !cfg!(feature = "study")
        && !crate::config::AUDIT.load(std::sync::atomic::Ordering::Relaxed)
        && std::env::var_os("LOCALAPPDATA")
            .is_some_and(|local| Path::new(&local).join("NyadesPulse") == folder)
}

#[cfg(windows)]
fn direct_disk(path: &Path, fixed: impl FnOnce(u8) -> bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if !path.is_absolute()
        || path
            .as_os_str()
            .encode_wide()
            .skip(2)
            .any(|c| c == 58 || c == 0)
    {
        return false;
    }
    if path.components().any(|c| match c {
        Component::ParentDir | Component::CurDir => true,
        Component::Normal(s) => s.to_string_lossy().ends_with(['.', ' ']),
        _ => false,
    }) {
        return false;
    }
    fixed(letter)
}
/// Check ancestors in order before touching the leaf. Keep the directory
/// handles open without sharing deletion until this save or read is complete.
fn checked_folder(dir: &Path, create: bool) -> Result<Vec<fs::File>, &'static str> {
    if !dir.is_absolute() || !expected_directory(dir) {
        return Err(IO);
    }
    #[cfg(windows)]
    if !direct_disk(dir, crate::win::is_local_profile_drive) {
        return Err(IO);
    }
    let mut guards = Vec::new();
    for p in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = match fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) if create && p == dir && e.kind() == ErrorKind::NotFound => {
                // Never recursively create missing ancestors or redirect an export.
                fs::create_dir(dir).map_err(|_| IO)?;
                fs::symlink_metadata(dir).map_err(|_| IO)?
            }
            Err(_) => return Err(IO),
        };
        if !meta.is_dir() || !ordinary(&meta) {
            return Err(IO);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            if p.parent().is_some() {
                // FILE_READ_ATTRIBUTES, share read/write, no recall, open the point itself.
                let guard = OpenOptions::new()
                    .access_mode(0x80)
                    .share_mode(3)
                    .custom_flags(0x0200_0000 | 0x0020_0000 | 0x0010_0000)
                    .open(p)
                    .map_err(|_| IO)?;
                let m = guard.metadata().map_err(|_| IO)?;
                if !m.is_dir() || !ordinary(&m) {
                    return Err(IO);
                }
                guards.push(guard)
            }
        }
    }
    Ok(guards)
}

/// Explicit owner selection only. This function never discovers files, starts a
/// session, updates a pose, modifies a setting, or retains an open handle.
/// The caller must still check the wrist, strap and fresh alignment.
pub(crate) fn load_from(path: &Path) -> Result<(Fit, Option<Wear>), &'static str> {
    let dir = path.parent().ok_or(NOT_PROFILE)?;
    if !path.is_absolute()
        || !expected_directory(dir)
        || !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_profile_name)
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(NOT_PROFILE);
    }
    let _guards = checked_folder(dir, false).map_err(|_| NOT_PROFILE)?;
    let plain =
        |m: &fs::Metadata| m.is_file() && ordinary(m) && m.len() > 0 && m.len() <= MAX_TEXT as u64;
    if !plain(&fs::symlink_metadata(path).map_err(|_| NOT_PROFILE)?) {
        return Err(NOT_PROFILE);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow concurrent readers only; do not follow a swapped reparse point.
        options
            .share_mode(1)
            .custom_flags(0x0020_0000 | 0x0010_0000);
    }
    let file = options.open(path).map_err(|_| NOT_PROFILE)?;
    if !plain(&file.metadata().map_err(|_| NOT_PROFILE)?) {
        return Err(NOT_PROFILE);
    }
    let mut text = String::new();
    file.take((MAX_TEXT + 1) as u64)
        .read_to_string(&mut text)
        .map_err(|_| BAD)?;
    decode(&text).ok_or(BAD)
}

/// Call after explicit Save, after both Stops and the quiet window. The
/// caller must discard results from a cancelled or changed owner session.
pub(crate) fn save(fit: Fit, wear: Option<Wear>) -> Result<String, &'static str> {
    if cfg!(any(test, feature = "study"))
        || crate::config::AUDIT.load(std::sync::atomic::Ordering::Relaxed)
    {
        return Err("Calibration export is unavailable in this run.");
    }
    let dir = crate::config::data_dir().map_err(|_| IO)?;
    save_into(&dir, fit, wear)
}
fn save_into(dir: &Path, fit: Fit, wear: Option<Wear>) -> Result<String, &'static str> {
    let text = encode(fit, wear).ok_or(BAD)?;
    let _guards = checked_folder(dir, true)?;
    let mut n = 1_u32;
    loop {
        let name = if n == 1 {
            "arm-calibration-v1.txt".to_owned()
        } else {
            format!("arm-calibration-v1-{n}.txt")
        };
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut created = match options.open(dir.join(&name)) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                n = n.checked_add(1).ok_or(IO)?;
                continue;
            }
            Err(_) => return Err(IO),
        };
        created.write_all(text.as_bytes()).map_err(|_| IO)?;
        created.sync_all().map_err(|_| IO)?;
        created.rewind().map_err(|_| IO)?;
        let mut check = String::new();
        created
            .take((MAX_TEXT + 1) as u64)
            .read_to_string(&mut check)
            .map_err(|_| IO)?;
        if check != text || decode(&check).is_none() {
            return Err(BAD);
        }
        return Ok(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arm::calibration::{Rest, Turn};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    const WRIST: Wear = Wear {
        side: Side::Left,
        toward_hand: TowardHand::Nine,
    };
    const Y: [i16; 3] = [0, 1200, 0];
    const T: [i16; 3] = [0, 0, -1200];
    const X: [i16; 3] = [1200, 0, 0];
    fn turn(a: [i16; 3], b: [i16; 3], rate: [i16; 3]) -> Turn {
        let rest = |a| Rest::from_counts(&[(a, [4, -3, 7]); 100]).unwrap();
        Turn::from_counts(rest(a), rest(b), 90., &[(rate, 0.01); 100]).unwrap()
    }
    fn fixture() -> Fit {
        Fit::train(
            turn(Y, T, [4, -3, 3007]),
            turn(Y, X, [4, 2997, 7]),
            turn(T, X, [3004, -3, 7]),
        )
        .unwrap()
    }
    fn scratch() -> std::path::PathBuf {
        static ID: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "pulse-fit-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            ID.fetch_add(1, Ordering::Relaxed)
        );
        let p = std::env::temp_dir().join(name);
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn round_trip_retains_coefficients_and_no_private_fields() {
        let f = fixture();
        assert_eq!(format!("{f:?}"), "Fit(<redacted>)");
        assert_eq!(
            f.case.unwrap().axes,
            [[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]]
        );
        assert_eq!(f.case.unwrap().support_sign, 1);
        assert_eq!(f.errors.len(), 3);
        assert!(f.errors.iter().all(|x| *x < 1e-8));
        for side in [Side::Left, Side::Right] {
            for toward_hand in [
                TowardHand::Twelve,
                TowardHand::Three,
                TowardHand::Six,
                TowardHand::Nine,
            ] {
                for wear in [None, Some(Wear { side, toward_hand })] {
                    let encoded = encode(f, wear).unwrap();
                    assert!(encoded.len() < 2048);
                    for forbidden in [
                        "raw",
                        "batch",
                        "utc",
                        "received",
                        "tick",
                        "session",
                        "stream",
                        "device_id",
                        "mac=",
                        "model=",
                        "sequence",
                        "sample",
                        "time=",
                    ] {
                        assert!(!encoded.contains(forbidden));
                    }
                    let (loaded, selected) = decode(&encoded).unwrap();
                    assert_eq!(loaded.one_g.to_bits(), f.one_g.to_bits());
                    assert_eq!(loaded.gain.to_bits(), f.gain.to_bits());
                    assert_eq!(selected, wear);
                    assert_eq!(loaded.rate([201, 15, 51]), f.rate([201, 15, 51]));
                    assert_eq!(loaded.accel([600, -2, 5]), f.accel([600, -2, 5]));
                    assert_eq!(loaded.errors, f.errors);
                    assert_eq!(encode(loaded, selected).unwrap(), encoded);
                }
            }
        }
    }
    #[test]
    fn damaged_or_excessive_text_and_invalid_geometry_are_rejected() {
        let mut f = fixture();
        let good = encode(f, Some(WRIST)).unwrap();
        for k in 0..good.len() {
            assert!(decode(&good[..k]).is_none());
        }
        assert!(decode(&(good.clone() + "\n")).is_none());
        assert!(decode(&good.replace("1200", "1201")).is_none());
        assert!(decode(&"x".repeat(9000)).is_none());
        for i in 0..9 {
            f = fixture();
            match i {
                0 => f.gain = 0.,
                1 => f.one_g = f64::INFINITY,
                2 => f.zero[0] = f64::NAN,
                3 => f.gyro[1] = f.gyro[0],
                4 => f.acc[2] = f.acc[2].map(|x| -x),
                5 => f.errors[1] = 0.1,
                6 => f.case.as_mut().unwrap().support_sign = 0,
                7 => f.case.as_mut().unwrap().axes[1] = [0.; 3],
                _ => f.gain = 1e300,
            }
            assert!(encode(f, None).is_none());
        }
    }
    #[test]
    fn support_sign_is_independent_of_strap_or_hand() {
        let flip = |a: [i16; 3]| a.map(|x| -x);
        let f = Fit::train(
            turn(flip(Y), flip(T), [4, -3, 3007]),
            turn(flip(Y), flip(X), [4, 2997, 7]),
            turn(flip(T), flip(X), [3004, -3, 7]),
        )
        .unwrap();
        assert_eq!(f.case.unwrap().support_sign, -1);
        assert_eq!(f.case.unwrap().axes, fixture().case.unwrap().axes);
        let (f, wear) = decode(&encode(f, None).unwrap()).unwrap();
        assert_eq!(wear, None);
        assert_eq!(f.case.unwrap().support_sign, -1);
        let mismatch = Fit::train(
            turn(Y, T, [4, -3, 3007]),
            turn(Y, X, [4, 2997, 7]),
            turn(flip(T), flip(X), [3004, -3, 7]),
        )
        .unwrap();
        assert!(mismatch.case.is_none());
        assert!(
            decode(&encode(mismatch, None).unwrap())
                .unwrap()
                .0
                .case
                .is_none()
        );
    }
    #[test]
    fn tests_and_audits_never_create_a_real_profile() {
        assert!(save(fixture(), Some(WRIST)).is_err());
    }
    #[test]
    fn exclusive_create_never_overwrites_or_reads_an_existing_document() {
        let dir = scratch();
        let first = dir.join("arm-calibration-v1.txt");
        fs::write(&first, b"unrelated").unwrap();
        let second = save_into(&dir, fixture(), None).unwrap();
        let third = save_into(&dir, fixture(), Some(WRIST)).unwrap();
        assert_eq!(second, "arm-calibration-v1-2.txt");
        assert_eq!(third, "arm-calibration-v1-3.txt");
        assert_eq!(fs::read(&first).unwrap(), b"unrelated");
        for (name, expected) in [(second, None), (third, Some(WRIST))] {
            let path = dir.join(name);
            let data = fs::read_to_string(&path).unwrap();
            assert_eq!(decode(&data).unwrap().1, expected);
            fs::remove_file(path).unwrap()
        }
        assert!(save_into(&first, fixture(), None).is_err());
        fs::remove_file(first).unwrap();
        fs::remove_dir(dir).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn network_and_redirected_paths_fail_before_any_file_open() {
        for raw in [
            r"\\example.invalid\test\NyadesPulse",
            r"\\?\C:\temp\NyadesPulse",
            r"\\?\UNC\example.invalid\test\NyadesPulse",
            r"C:relative",
            r"C:\a\..\NyadesPulse",
            r"C:\folder:stream\NyadesPulse",
            r"C:\folder.\NyadesPulse",
            r"C:\folder \NyadesPulse",
        ] {
            assert!(!direct_disk(Path::new(raw), |_| panic!(
                "Unsafe syntax reached a disk query"
            )));
        }
        let mapped = Path::new(r"Z:\Temp\NyadesPulse");
        assert!(!direct_disk(mapped, |letter| {
            assert_eq!(letter, b'Z');
            false
        }));
        assert!(direct_disk(
            Path::new(r"C:\Temp\Тест 11\NyadesPulse"),
            |letter| letter == b'C'
        ));
        assert!(!crate::win::is_local_profile_drive(b'1'));
    }
    #[test]
    fn create_only_the_final_folder_for_local_export() {
        let folder = scratch();
        fs::remove_dir(&folder).unwrap();
        assert!(load_from(&folder.join("arm-calibration-v1.txt")).is_err());
        assert!(!folder.try_exists().unwrap());
        let name = save_into(&folder, fixture(), None).unwrap();
        let file = folder.join(name);
        assert!(load_from(&file).is_ok());
        fs::remove_file(file).unwrap();
        fs::remove_dir(folder).unwrap();
    }

    fn compare(f: Fit, g: Fit) {
        assert_eq!(f.gain.to_bits(), g.gain.to_bits());
        assert_eq!(f.one_g.to_bits(), g.one_g.to_bits());
        assert_eq!(f.zero.map(f64::to_bits), g.zero.map(f64::to_bits));
        assert_eq!(
            f.gyro.map(|r| r.map(f64::to_bits)),
            g.gyro.map(|r| r.map(f64::to_bits))
        );
        assert_eq!(
            f.acc.map(|r| r.map(f64::to_bits)),
            g.acc.map(|r| r.map(f64::to_bits))
        );
        assert_eq!(f.errors.map(f64::to_bits), g.errors.map(f64::to_bits));
        assert_eq!(
            f.case.map(|c| c.support_sign),
            g.case.map(|c| c.support_sign)
        );
        assert_eq!(
            f.case.map(|c| c.axes.map(|r| r.map(f64::to_bits))),
            g.case.map(|c| c.axes.map(|r| r.map(f64::to_bits)))
        );
    }
    const CHILD: &str = "NYADES_TEST_PROFILE_CHILD";
    #[test]
    fn import_in_a_fresh_process() {
        let Some(leaf) = std::env::var_os(CHILD) else {
            return;
        };
        let path = std::env::temp_dir()
            .join(leaf)
            .join("arm-calibration-v1.txt");
        let (fit, wear) = load_from(&path).unwrap();
        assert_eq!(wear, Some(WRIST));
        compare(fit, fixture());
        println!("isolated-profile-import-ok pid={}", std::process::id());
    }
    #[test]
    fn export_then_import_in_clean_process_and_reject_partial_new_copy() {
        let root = scratch();
        let first = save_into(&root, fixture(), Some(WRIST)).unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let process = command
            .args([
                "--exact",
                "arm::profile::tests::import_in_a_fresh_process",
                "--nocapture",
            ])
            .env(CHILD, root.file_name().unwrap())
            .output()
            .unwrap();
        assert!(process.status.success());
        let reply = String::from_utf8(process.stdout).unwrap();
        let child = reply
            .split_once("isolated-profile-import-ok pid=")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert_ne!(child, std::process::id());
        println!(
            "bitwise round trip: writer={}, reader={child}",
            std::process::id()
        );
        let old = root.join(first);
        let original = fs::read(&old).unwrap();
        let short = root.join("arm-calibration-v1-2.txt");
        fs::write(&short, &original[..original.len() / 2]).unwrap();
        assert!(load_from(&short).is_err());
        assert_eq!(fs::read(&old).unwrap(), original);
        let fresh = save_into(&root, fixture(), None).unwrap();
        assert_eq!(fresh, "arm-calibration-v1-3.txt");
        let fresh = root.join(fresh);
        compare(load_from(&old).unwrap().0, fixture());
        assert_eq!(load_from(&fresh).unwrap().1, None);
        assert!(load_from(&short).is_err());
        for file in [fresh, short, old] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn loader_only_accepts_bounded_plain_documents() {
        let root = scratch();
        let name = save_into(&root, fixture(), None).unwrap();
        let p = root.join(&name);
        assert!(load_from(&p).is_ok());
        assert!(load_from(Path::new(&name)).is_err());
        assert!(load_from(&root.join("..").join(root.file_name().unwrap()).join(&name)).is_err());
        for f in [
            "arm-calibration-v1-0.txt",
            "arm-calibration-v1-1.txt",
            "arm-calibration-v1-02.txt",
            "a.txt",
            "arm-calibration-v1-99999999999.txt",
        ] {
            let bad = root.join(f);
            fs::copy(&p, &bad).unwrap();
            assert!(load_from(&bad).is_err());
            fs::remove_file(bad).unwrap()
        }
        let corrupt = fs::read_to_string(&p).unwrap().replace("1200", "1201");
        fs::write(&p, corrupt).unwrap();
        assert!(load_from(&p).is_err());
        fs::write(&p, [0xff; 128]).unwrap();
        assert!(load_from(&p).is_err());
        fs::write(&p, [b'x'; MAX_TEXT + 1]).unwrap();
        assert!(load_from(&p).is_err());
        fs::remove_file(&p).unwrap();
        fs::create_dir(&p).unwrap();
        assert!(load_from(&p).is_err());
        fs::remove_dir(&p).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
