# Nyades Pulse · rust-glass 06 · Simulation

**Private interface study, not the production executable.** The ten full workspaces and controller are shared with Pulse. Device, storage, startup, speaker, folder, export, weather and OSC boundaries are mocked by the study feature. A simulated watch result does not mean a real watch, vibration, pairing or network send. Change state at the foot of the sidebar. Closing hides the window; Quit in Options or the tray ends it. Study edits stay in process memory.

## Background opacity

Open Appearance → Background opacity. Click or drag along the visible track or use Tab, ←/→, Home (0) and End (100). At 0, the entire background and every fill including cards, menus, fields, buttons and navigation are clear. Labels, the data trace, focus and control outlines remain; on busy backgrounds raise opacity for readability. At 100, every pixel is opaque. Reduce transparency forces an opaque window without discarding the chosen value; turning it off restores the value. In this simulation all changes apply to memory only. Existing 20% configurations keep their value in parser tests. A desktop window is never captured.

The paint path separates starting scene, nested matte surfaces, then semantic foreground. Near zero, inline thin control marks and contrast-adaptive glyph edging remain independent of matte. Background opacity applies once to all nested materials, never to the HWND. On both endpoints the host, lens and affine bands are hidden and their visual opacity is set to zero. At other values each host visual follows the same user setting. The explicit reduction and device-loss fallback remain opaque. The hidden audit verifies premultiplied BGRA, focus and zero/20/100/Solid transitions at 100%, 125%, 150% using synthetic fixtures. Results describe our own surface and compositor configuration; no per-monitor proof of desktop optical distortion is implied.

## Build and evidence

This project uses the published [rust-glass 0.4.0](https://crates.io/crates/rust-glass/0.4.0) unmodified, via [MasterKPG/rust-glass at 92ca11a5](https://github.com/MasterKPG/rust-glass/tree/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass). Copyright (c) 2026 Mohammad Amara. The two verbatim licenses are distributed under `third-party/rust-glass`; this use selects MIT. No code or asset taken from Apple. No public release or redistribution of Pulse or its bundled pre-existing assets is implied. Do not remove the license notices.

- Published .crate: 194739 bytes, SHA-256 `3d2c51fdb7faa82a44e4829121ad8a3c378ff8daa7ad926c8f4bb770b0b04a5e`. No dependency on a mutable Git branch or binary release.
- Locked dependencies: `Cargo.lock` SHA-256 `FC75E02C91613E2B8C4211D704898CCEFFE5E4FBDF1202676642F22CEF5AFFB3`; checked 131 registry archive digests in Windows-target metadata before the build. Upstream crate has no build.rs. Third-party build script / macro source review scoped to this target is not a security certification.
- Measured with Rust/Cargo 1.98.1 x86_64-pc-windows-msvc (library baseline Rust 1.90), Windows SDK, local preverified Cargo cache, no network in the build. Choose an isolated worktree and a separate output directory. Both the **feature** and profile are required. The profile alone does NOT disable real devices.

```powershell
$env:CARGO_NET_OFFLINE='true'
$env:CARGO_TARGET_DIR=Join-Path $PWD 'target/pulse-glass-study'
cargo build --offline --locked --profile study --features rust-glass-study --bin nyades-pulse
if ($LASTEXITCODE) {throw 'Build failed'}
cargo test --offline --locked --profile study --features rust-glass-study --bin nyades-pulse -- ui:: study::tests:: app::frame:: app::native::negative_monitor footer_fits rust_layer:: --skip music_apps_detects_routes_and_arms_before_applying
if ($LASTEXITCODE) {throw 'Study tests failed'}
$exe=Join-Path $env:CARGO_TARGET_DIR 'study/nyades-pulse.exe'
$b=[Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
if (!$b.Contains('target/full-audit') -or !$b.Contains('NyadesPulse.RustGlass.06')) {throw 'Not this isolated study'}
$p=Start-Process $exe -ArgumentList '--audit' -WindowStyle Hidden -WorkingDirectory $PWD -Wait -PassThru
if ($p.ExitCode) {throw 'The hidden audit did not finish'}
Get-Content target/full-audit/metrics.txt
```

The example `cargo run --example glass_probe --profile study --offline --locked --features rust-glass-study` uses only the generated `target/full-audit/source.bgra` from the study audit. No GUI is shown. This example tests a chart texture, not the whole interactive controller.

## What changes from 04

Win32 owns the single event loop, editing, hotkeys, tray, window placement and the shared `UiState` / `UiAction` model. A second input controller is deliberately absent. The upstream `Headless` renderer paints the app's opaque sRGB scene, sidebar and toolbar using REGULAR, the measurement lens with LENS and a short BLOB transition within the navigation. Touch and rule controls use the real Button / Toggle / Segmented widget paint on local values. Commands run once in the existing model, never inside a repeatable upstream update. Labels, focus and high-density document ink are independent of refraction; no second copy of the active label underneath. Reduce Motion keeps control geometry and stops moving material. Reduce Transparency suppresses the effect, geometry and host translucency, not merely a stronger tint. If presentation is lost, the next frame draws the controls without the GPU, not an incomplete copy of the previous ink.

The stock WGSL displacement profile is not the former 04 custom two-interface shader or Apple's implementation. Headless runs on an app-owned target (Vulkan on the test PC) and maps pixels before the D3D11 presentation pass. That native pass only combines image, document protection and stable foreground. The separate Windows composition layer may blur the host backdrop and request four affine regions. This is not arbitrary desktop texture access or verified external geometric refraction. No captures of desktop, personal windows or devices. No zero-copy, OS accessibility, IME, monitor latency, direct Apple compatibility or all-button coverage claimed.

The [project design review](.agents/skills/apple-design-rust/SKILL.md) adapts the MIT [Apple design skill](https://github.com/dickwu/apple-design-skill/tree/244c4464ceac61de5aedbf5e406fe4734bade999) to Rust and the [ten-route ledger](.agents/skills/apple-design-rust/references/pulse.md). Applied checks found a shifted segment boundary, an incomplete no-renderer path, low contrast on bright backdrops and a repeated chart raster. The revised tests exercise the actual model at client x=687 DIP, index 30/61, at 100%, 125%, 150%; the decorative extension never selects a reading. The retained [04 notes](FULL-UI.md) describe the prior renderer only.

The hidden `--audit` exercises the full native presentation route without opening a visible window. It writes matched overview and reader flat/optical pairs, ink/source, 100/125/150% light/dark Pulse, Touch and Rules pairs with a separate Solid render, reduced-motion frames, switch gestures and additional page/overlay frames. BGRA output is premultiplied and precedes Windows desktop composition. BMPs are composites on a known neutral color. Timings include CPU layout and paint, upstream GPU step, app readback, composition and submit, not the time until a frame is visible. Warm tests hold input samples fixed to isolate switching and pointer cost; GPU initialization and live reading changes cost extra. Use the actual metrics from the same binary.
