use std::{env, fs, path::PathBuf};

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

fn main() {
    println!("cargo:rustc-check-cfg=cfg(dashboard_native)");
    println!("cargo:rustc-check-cfg=cfg(forearm_enrolled)");
    println!("cargo:rustc-check-cfg=cfg(forearm_sender_lab)");
    println!("cargo:rerun-if-env-changed=NYADES_FOREARM_ENROLLMENT_RS");
    if env::var_os("CARGO_FEATURE_STEAMVR_FOREARM").is_some()
        && let Some(path)=env::var_os("NYADES_FOREARM_ENROLLMENT_RS")
    {
        let path=std::path::PathBuf::from(path);
        assert!(path.is_absolute() && path.is_file(),"explicit private Forearm enrollment file missing");
        println!("cargo:rerun-if-changed={}",path.display());
        println!("cargo:rustc-env=NYADES_FOREARM_ENROLLMENT_RS={}",path.display());
        println!("cargo:rustc-cfg=forearm_enrolled");
    }
    println!("cargo:rerun-if-env-changed=NYADES_DASHBOARD_NATIVE_DIR");
    #[allow(clippy::expect_used, reason = "a missing or invalid linked artifact must fail the build")]
    if env::var_os("CARGO_FEATURE_VR_DASHBOARD").is_some()
        && env::var_os("CARGO_FEATURE_STUDY").is_none()
        && let (Some(dir),Some(out))=(env::var_os("NYADES_DASHBOARD_NATIVE_DIR"),env::var_os("OUT_DIR"))
    {
        let dir=PathBuf::from(dir);
        let out=PathBuf::from(out);
        let native=dir.join("pulse_dashboard.lib");
        assert!(dir.is_absolute() && native.is_file(),"missing verified dashboard native archive");
        for (src,dst) in [("left.bin","dashboard-left.bin"),("right.bin","dashboard-right.bin")]{
            let from=dir.join(src);
            assert_eq!(fs::metadata(&from).map(|m|m.len()).unwrap_or(0),31200);
            fs::copy(&from,out.join(dst)).expect("stage fixed-size dashboard replay clip");
            println!("cargo:rerun-if-changed={}",from.display());
        }
        println!("cargo:rerun-if-changed={}",native.display());
        println!("cargo:rustc-cfg=dashboard_native");
        println!("cargo:rustc-link-search=native={}",dir.display());
        println!("cargo:rustc-link-lib=static=pulse_dashboard");
        for lib in ["d3d11","dxgi","gdiplus","gdi32","user32","kernel32","advapi32","bcrypt","ole32","shell32"]{println!("cargo:rustc-link-lib={lib}");}
    }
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
        let path = PathBuf::from(out_dir).join("nyades-pulse.res");
        if fs::write(&path, res).is_ok() {
            println!("cargo:rustc-link-arg-bin=nyades-pulse={}", path.display());
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/MANIFEST:NO");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=delayimp.lib");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/DELAYLOAD:GDI32.dll");
            println!("cargo:rustc-link-arg-bin=nyades-pulse=/DELAYLOAD:ADVAPI32.dll");
        }
    }
}
