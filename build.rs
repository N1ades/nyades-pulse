use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

fn word(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes());
}
fn dword(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes());
}
fn align(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}
fn resource(out: &mut Vec<u8>, ty: u16, id: u16, data: &[u8]) {
    align(out);
    dword(out, data.len() as u32);
    dword(out, 32);
    for n in [0xffff, ty, 0xffff, id] {
        word(out, n);
    }
    dword(out, 0);
    word(out, 0);
    word(out, 0);
    dword(out, 0);
    dword(out, 0);
    out.extend(data);
    align(out);
}

fn dist_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    (px - (ax + dx * t)).hypot(py - (ay + dy * t))
}

// Generate supersampled 16/24/32/48px DIB icons matching the Nyades studio-instrument
// family: dark slate-teal badge with crisp corner brackets and an ECG pulse spike.
fn pulse_icon(size: usize) -> Vec<u8> {
    let mut dib = Vec::new();
    for n in [40, size as u32, 2 * size as u32] {
        dword(&mut dib, n);
    }
    word(&mut dib, 1);
    word(&mut dib, 32);
    for n in [0, (size * size * 4) as u32, 0, 0, 0, 0] {
        dword(&mut dib, n);
    }
    // ECG polyline in normalized [-1, 1] space (y down).
    let ecg: [(f64, f64); 8] = [
        (-0.62, 0.06),
        (-0.34, 0.06),
        (-0.22, -0.14),
        (-0.10, 0.24),
        (0.04, -0.46),
        (0.18, 0.34),
        (0.30, 0.06),
        (0.62, 0.06),
    ];
    let stroke = if size <= 16 { 0.115 } else { 0.088 };
    for row in (0..size).rev() {
        for col in 0..size {
            let mut sum = [0u32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (col as f64 + (f64::from(sx) + 0.5) / 4.) / size as f64 * 2. - 1.;
                    let y = (row as f64 + (f64::from(sy) + 0.5) / 4.) / size as f64 * 2. - 1.;
                    let corner = (x.abs() - 0.66).max(0.).hypot((y.abs() - 0.66).max(0.));
                    if corner > 0.30 {
                        continue;
                    }
                    let mut rgb = [14, 18, 24];
                    let ax = x.abs();
                    let ay = y.abs();
                    let bracket = (ax - 0.72).abs() <= 0.05 && (0.40..=0.72).contains(&ay)
                        || (ay - 0.72).abs() <= 0.05 && (0.40..=0.72).contains(&ax);
                    if bracket {
                        rgb = [104, 140, 162];
                    }
                    let mut min_d = f64::MAX;
                    for pair in ecg.windows(2) {
                        if let [a, b] = pair {
                            let d = dist_segment(x, y, a.0, a.1, b.0, b.1);
                            if d < min_d {
                                min_d = d;
                            }
                        }
                    }
                    if min_d <= stroke {
                        // Highlight peak spike in crisp rose-coral, baseline in bright cyan-white.
                        rgb = if (-0.16..=0.24).contains(&x) && y < 0.28 {
                            [255, 118, 152]
                        } else {
                            [230, 246, 255]
                        };
                    }
                    sum[0] += rgb[2];
                    sum[1] += rgb[1];
                    sum[2] += rgb[0];
                    sum[3] += 1;
                }
            }
            let n = sum[3].max(1);
            dib.extend([
                (sum[0] / n) as u8,
                (sum[1] / n) as u8,
                (sum[2] / n) as u8,
                (sum[3] * 255 / 16) as u8,
            ]);
        }
    }
    dib.resize(dib.len() + size.div_ceil(32) * 4 * size, 0);
    dib
}

fn is_up_to_date(out: &Path, inputs: &[&Path]) -> bool {
    let Ok(out_meta) = fs::metadata(out) else {
        return false;
    };
    if out_meta.len() == 0 {
        return false;
    }
    let Ok(out_mtime) = out_meta.modified() else {
        return false;
    };
    inputs.iter().all(|path| {
        fs::metadata(path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|in_mtime| out_mtime >= in_mtime)
    })
}

fn find_vcvars64() -> Option<PathBuf> {
    let pf86 = env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from);
    let vswhere = pf86
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    if vswhere.is_file()
        && let Ok(output) = Command::new(&vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
        && output.status.success()
    {
        let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !root.is_empty() {
            let vcvars = PathBuf::from(root)
                .join("VC")
                .join("Auxiliary")
                .join("Build")
                .join("vcvars64.bat");
            if vcvars.is_file() {
                return Some(vcvars);
            }
        }
    }

    let pf = env::var_os("ProgramFiles")
        .map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from);
    for base in [pf, pf86] {
        for year in ["2022", "2019"] {
            for edition in ["BuildTools", "Community", "Professional", "Enterprise"] {
                let candidate = base
                    .join("Microsoft Visual Studio")
                    .join(year)
                    .join(edition)
                    .join("VC")
                    .join("Auxiliary")
                    .join("Build")
                    .join("vcvars64.bat");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn build_vr_driver(out_dir: &Path) {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    let driver_dir = manifest_dir.join("vr-driver").join("nyades_pulse_forearm");
    let driver_cpp = driver_dir.join("driver.cpp");
    let openvr_header = manifest_dir
        .join("vr-driver")
        .join("vendor")
        .join("openvr-2.18.4")
        .join("openvr_driver.h");
    let build_rs = manifest_dir.join("build.rs");

    println!("cargo:rerun-if-changed=vr-driver/nyades_pulse_forearm/driver.cpp");
    println!("cargo:rerun-if-changed=vr-driver/nyades_pulse_forearm/driver.vrdrivermanifest");
    println!(
        "cargo:rerun-if-changed=vr-driver/nyades_pulse_forearm/resources/settings/default.vrsettings"
    );
    println!("cargo:rerun-if-changed=vr-driver/vendor/openvr-2.18.4/openvr_driver.h");

    if env::var_os("CARGO_FEATURE_STUDY").is_some()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
    {
        return;
    }

    let out_dll = out_dir.join("driver_nyades_pulse_forearm.dll");
    if is_up_to_date(&out_dll, &[&driver_cpp, &openvr_header, &build_rs]) {
        return;
    }

    let build_dir = out_dir.join("vr-driver-build");
    if let Err(err) = fs::create_dir_all(&build_dir) {
        eprintln!("Failed to create VR driver build dir: {err}");
        process::exit(1);
    }
    let obj_path = build_dir.join("driver.obj");
    let staged_dll = build_dir.join("driver_nyades_pulse_forearm.dll");
    let implib_path = build_dir.join("driver_nyades_pulse_forearm.lib");

    let ambient_x64 = env::var("VSCMD_ARG_TGT_ARCH")
        .is_ok_and(|arch| arch.eq_ignore_ascii_case("x64"));
    let output = if ambient_x64 {
        Command::new("cl.exe")
            .current_dir(&build_dir)
            .args([
                "/nologo",
                "/std:c++20",
                "/O2",
                "/EHsc",
                "/W4",
                "/MT",
                "/Brepro",
                "/LD",
            ])
            .arg(&driver_cpp)
            .arg(format!("/Fo:{}", obj_path.display()))
            .arg(format!("/Fe:{}", staged_dll.display()))
            .args(["/link", "/BREPRO", "/DEBUG:NONE"])
            .arg(format!("/IMPLIB:{}", implib_path.display()))
            .output()
    } else if let Some(vcvars) = find_vcvars64() {
        let bat_path = build_dir.join("build_driver.cmd");
        let script = format!(
            "@echo off\r\nsetlocal\r\ncall \"{}\" >nul\r\nif errorlevel 1 exit /b %errorlevel%\r\ncl.exe /nologo /std:c++20 /O2 /EHsc /W4 /MT /Brepro /LD \"{}\" /Fo:\"{}\" /Fe:\"{}\" /link /BREPRO /DEBUG:NONE /IMPLIB:\"{}\"\r\nexit /b %errorlevel%\r\n",
            vcvars.display(),
            driver_cpp.display(),
            obj_path.display(),
            staged_dll.display(),
            implib_path.display(),
        );
        if let Err(err) = fs::write(&bat_path, script) {
            eprintln!("Failed to write VR driver build script: {err}");
            process::exit(1);
        }
        Command::new("cmd.exe")
            .current_dir(&build_dir)
            .args(["/d", "/c"])
            .arg(&bat_path)
            .output()
    } else {
        eprintln!("Visual Studio C++ x64 build tools (vcvars64.bat) not found for driver_nyades_pulse_forearm.dll.");
        process::exit(1);
    };

    match output {
        Ok(out) if out.status.success() && staged_dll.is_file() => {
            if let Err(err) = fs::copy(&staged_dll, &out_dll) {
                eprintln!("Failed to stage driver_nyades_pulse_forearm.dll: {err}");
                process::exit(1);
            }
        }
        Ok(out) => {
            eprintln!(
                "Failed to build driver_nyades_pulse_forearm.dll (exit {:?}):\n{}\n{}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
            );
            process::exit(1);
        }
        Err(err) => {
            eprintln!("Failed to launch MSVC compiler for driver_nyades_pulse_forearm.dll: {err}");
            process::exit(1);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]);
    let sizes = [16, 24, 32, 48];
    let mut icons = Vec::new();
    word(&mut icons, 0);
    word(&mut icons, 1);
    word(&mut icons, sizes.len() as u16);
    for (i, size) in sizes.into_iter().enumerate() {
        let id = (i + 1) as u16;
        let dib = pulse_icon(size);
        resource(&mut res, 3, id, &dib);
        icons.extend([size as u8, size as u8, 0, 0]);
        word(&mut icons, 1);
        word(&mut icons, 32);
        dword(&mut icons, dib.len() as u32);
        word(&mut icons, id);
    }
    resource(&mut res, 14, 1, &icons);
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<assemblyIdentity name="Nyades.Pulse" version="0.3.0.19" type="win32" processorArchitecture="amd64"/>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness><heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType></windowsSettings></application>
</assembly>"#;
    resource(&mut res, 24, 1, manifest.as_bytes());
    if let Some(out_dir) = env::var_os("OUT_DIR") {
        let out_dir = PathBuf::from(out_dir);
        build_vr_driver(&out_dir);
        let path = out_dir.join("nyades-pulse.res");
        if fs::write(&path, res).is_ok() {
            println!("cargo:rustc-link-arg-bin=nyades-pulse={}", path.display());
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/MANIFEST:NO");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=delayimp.lib");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/DELAYLOAD:GDI32.dll");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/DELAYLOAD:ADVAPI32.dll");
        }
    }
}
