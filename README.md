<div align="center">

# Nyades Pulse

**Native Windows desktop & system-tray studio for Huawei Watch D3 and VRChat.**

[![Latest Release](https://img.shields.io/github/v/release/N1ades/nyades-pulse?style=flat-square&label=Release&color=ff617e)](https://github.com/N1ades/nyades-pulse/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-0078d4?style=flat-square)](#download--install)
[![License](https://img.shields.io/github/license/N1ades/nyades-pulse?style=flat-square&color=34d399)](LICENSE)

[**Download Latest Release**](https://github.com/N1ades/nyades-pulse/releases/latest) · [**All Releases**](https://github.com/N1ades/nyades-pulse/releases) · [**Portable Updates**](#portable-auto-updates) · [**Build from Source**](#build--test)

</div>

---

Nyades Pulse connects directly to a **Huawei Watch D3** from Windows over its encrypted Bluetooth Classic RFCOMM link (LinkLayer + HiChain) — no phone bridge or extra runtime required. It streams live heart rate & HRV to **VRChat OSC**, forwards avatar contact touches to your wrist, drives a virtual **SteamVR forearm/elbow tracker**, designs photo & video watch faces in **Screen Studio**, and manages watch audio, media, alarms, and apps from a single native binary.

![Nyades Pulse — Live Heart Rate & Liquid Glass Workspace](docs/images/overview.png)

## Highlights

- **Direct Huawei Watch D3 Link** — Encrypted Bluetooth Classic RFCOMM transport with reliable WinRT custom pairing, **Repair Bluetooth** recovery for stale Windows link keys (without breaking dual-mode CTKD bonds), and local Huawei ID preservation so re-pairing doesn't reset the watch.
- **Live Heart Rate, HRV & Local History** — Background Watch D3 live BPM and millisecond RR-interval RMSSD HRV (plus BLE `0x180D` fallback), automatic off-wrist pause & resume, scheduled interval measurements, and searchable local SQLite history.
- **OSC Output** — Zero-conflict OSCQuery discovery, independent `VRCOSC`, `Nyades`, `Classic`, `Digits`, and `Chatbox` packs (with `{steps}` and `{hrv}` placeholders), smoothing/normalization, and custom parameter routes.
- **VRChat Touch Alerts** — 8-zone body contact map (`Head`, `Chest`, `Back`, `Hips`, `LeftHand`, `RightHand`, `LeftFoot`, `RightFoot`) listening on loopback OSC with per-zone thresholds, hold time, cooldowns, local simulation, and wrist haptic alerts.
- **SteamVR Forearm / Elbow Tracker** — Built-in SteamVR driver with 6-DOF Watch D3 gyro fusion, T-pose & waist calibration, configurable wrist-to-elbow position, IK estimate, and smoothing sliders, plus one-click driver install.
- **Screen Studio & Watch Faces** — Build custom `408×480` photo or looping video watch faces (native Huawei BGR24 RLE and H.264), customize clock fonts, backings, complications, stickers, and crop/zoom in real time, and manage gallery slots or `.hwt` packages.
- **Watch Control, Audio & Apps** — Send wrist notifications and live weather, control Windows playback (SMTC) from the watch, manage up to 5 watch alarms, toggle the watch's Windows speaker/microphone endpoints from the header bar, and transfer music tracks or `.hap` apps.
- **Native Liquid Glass UI, Multi-Language & System Tray** — Hardware-accelerated translucent Windows surface with a 2-column theme studio (7 presets with 4-color swatches, inline 4-role RGB/Hex customizer, Hue Shift, opacity & blur sliders, reduced-transparency/high-contrast support), 5 UI languages (**English**, **Русский**, **日本語**, **中文**, **한국어**), and quiet background tray operation.

<table>
  <tr>
    <td><img src="docs/images/touch.png" alt="VRChat Touch Alerts body map" /></td>
    <td><img src="docs/images/studio.png" alt="Screen Studio watch face editor" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>VRChat Touch Alerts</b> — 8-zone contact map &amp; haptic feedback (Dark)</sub></td>
    <td align="center"><sub><b>Screen Studio</b> — Photo &amp; video watch face composer (Light)</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/images/elbow-tracker.png" alt="SteamVR Elbow and Forearm Tracker" /></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub><b>SteamVR Elbow &amp; Forearm Tracker</b> — 6-DOF Watch D3 gyro fusion &amp; one-click driver install</sub></td>
  </tr>
</table>

## Download & Install

Download from [**GitHub Releases**](https://github.com/N1ades/nyades-pulse/releases/latest):

| File | Recommended for |
| :--- | :--- |
| **`Nyades-Pulse-Windows-x64.exe`** | Fastest setup — single portable executable with built-in auto-updates |
| **`Nyades-Pulse-Windows-x64.zip`** | Full portable bundle including `Nyades Pulse.exe`, `README.txt`, `LICENSE`, third-party notices, and `SHA256SUMS.txt` |
| **`SHA256SUMS.txt`** | Verifying release checksums before running |

1. Place `Nyades-Pulse-Windows-x64.exe` (or extract the ZIP as `Nyades Pulse.exe`) into a private local folder inside your Windows user profile, such as `%LOCALAPPDATA%\Programs\NyadesPulse\`.
2. Launch the app. Close the window at any time to keep Pulse running in the Windows system tray.
3. Optional: enable **Start with Windows** from **Options** or the tray icon menu. Use `--manual-connect` to launch without initiating an automatic watch connection.

> **Requirements:** Windows 10/11 x64 with Bluetooth Classic support. Optional: [FFmpeg](https://ffmpeg.org/) (`libx264`) on `PATH` for video/GIF watch-face export in Screen Studio; SteamVR for the virtual forearm/elbow tracker.

## Portable Auto-Updates

Nyades Pulse checks the latest published stable GitHub Release (`N1ades/nyades-pulse`) shortly after startup and periodically while running. Open **Options → Updates** (or click the version badge in the bottom-left sidebar) to check manually or install a newer release.

- **Explicit install only:** Pulse never replaces itself silently. Downloads begin only after you click **Install & restart** in the Updates panel.
- **Strict verification:** Only published, non-draft, non-prerelease `vX.Y.Z` tags from this repository are accepted. The downloaded `Nyades-Pulse-Windows-x64.exe` must match the exact byte length, the GitHub-provided **SHA-256 digest**, and a valid Windows x64 PE header (`0x8664`). Redirects are restricted to GitHub's HTTPS release-asset hosts.
- **Safe local path policy:** Automatic updates run only in a non-elevated Windows session when the executable is named `Nyades Pulse.exe`, `nyades-pulse.exe`, or `Nyades-Pulse-Windows-x64.exe` inside a privately owned, non-shared local folder under your Windows user profile (no network drives or reparse points).
- **Atomic swap & automatic rollback:** The update is staged in a sibling `.pulse-update-vX.Y.Z-*` directory alongside a durable `update-journal.json` and `previous.exe` backup, swapped atomically via `ReplaceFileW`, verified with `--pulse-update-identity`, and confirmed live via a startup health handshake. If anything fails after closing, the helper restores `previous.exe` automatically.

## VRChat Touch Alerts Setup

The **Touch alerts** workspace is off by default. Enable the zones you want, enter each avatar's exact OSC output parameter path, and switch **Watch alerts** on:

- The local OSC listener binds only to IPv4 loopback (`127.0.0.1`, default port `9001`, separate from Pulse's OSC output to VRChat on `9000`).
- Each zone expects a VRChat Contact Receiver on your avatar exposed as an OSC output (Constant `Bool` or Proximity `0–1 Float`). Default paths use `/avatar/parameters/Nyades/Contact/{Head,Chest,Back,Hips,LeftHand,RightHand,LeftFoot,RightFoot}`.
- Pulse waits for a release/low sample before arming, then sends a single haptic notification on rising touch with configurable hold time and cooldown.

## Windows Watch Audio Toggle

Use the headphone and microphone icons in the top-right header (or **Audio & apps**, shortcuts `1`, `2`, `R`) to toggle the connected Watch D3's Windows Bluetooth playback and microphone endpoints directly. Click twice (confirming the UAC prompt when Windows applies the device state) to block or restore an audio route without unpairing the watch or touching other headsets.

## Privacy & Local Data

Nyades Pulse is completely local-first and sends no telemetry or analytics:

- Settings, local heart-rate history (`history.sqlite3`), watch session credentials, and rotating local diagnostics (`pulse.log`, 4 × 1 MiB JSONL, stripped of raw samples, device addresses, messages, and credentials) live under `%LOCALAPPDATA%\NyadesPulse\`.
- Network requests occur only for explicit user actions or features: checking/downloading GitHub Releases (`api.github.com` / `github.com`) and optional Watch Weather lookups.

## Build & Test

Requires stable Rust (`x86_64-pc-windows-msvc`) and Visual Studio 2022 C++ Build Tools (used by `build.rs` to compile the embedded SteamVR forearm driver DLL).

```powershell
# Production unit & UI tests
cargo test --locked --bins

# Simulated UI & glass compositor tests (no hardware required)
cargo test --locked --no-default-features --features rust-glass-study --bins

# Release build + verified portable .exe / .zip / SHA256SUMS.txt
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=workspace"
cargo build --locked --release --bin nyades-pulse
./scripts/package-windows.ps1
```

## License

MIT License — Copyright (c) 2026 Nyades / Nyades Lab. See [LICENSE](LICENSE).

Dependencies and bundled assets retain their respective licenses; every Windows release ZIP includes `LICENSE` and a generated `licenses/` third-party notice inventory.
