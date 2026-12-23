<div align="center">

# Nyades Pulse

**Native Windows & Android Liquid Glass companion for Huawei Watches, BLE Heart Rate (`0x180D`), Encrypted PC Bridge, and VRChat.**

[![Latest Release](https://img.shields.io/github/v/release/N1ades/nyades-pulse?style=flat-square&label=Release&color=ff617e)](https://github.com/N1ades/nyades-pulse/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20Android%20ARM64-0078d4?style=flat-square)](#download--install)
[![License](https://img.shields.io/github/license/N1ades/nyades-pulse?style=flat-square&color=34d399)](LICENSE)

[**Download Latest Release**](https://github.com/N1ades/nyades-pulse/releases/latest) · [**All Releases**](https://github.com/N1ades/nyades-pulse/releases) · [**Portable Updates**](#portable-auto-updates) · [**Build from Source**](#build--test)

</div>

---

Nyades Pulse connects directly to **Huawei Watches** (`Watch D3`, `GT 4/5`, `Fit 3`, `Watch 4/5`, `Band 9`) over encrypted Bluetooth Classic RFCOMM (LinkLayer + HiChain) — **or** any standard **Bluetooth LE Heart Rate (`0x180D`)** strap/watch (Polar H10, Coospo, Garmin, Xiaomi) — with zero phone bridge or extra runtime. It streams live heart rate, HRV, and `HeartSpike` telemetry to **VRChat OSC**, drives reactive **Chatbox 2.0**, forwards 8-zone avatar touches to distinct wrist haptic patterns, turns your watch into a **SteamVR forearm/elbow tracker** + **wrist gesture remote**, designs watch faces in **Screen Studio 2.0**, and keeps a floating **Liquid Glass Mini-Widget** on your desktop.

![Nyades Pulse — Live Heart Rate & Liquid Glass Workspace](docs/images/overview.png)

## Highlights

- **Android Companion APK & Watch D3 Pro Suite (`NPB1`)** — Full standalone Android APK powered by a shared pure-Rust native core (`libnyades_pulse_android.so`, 16 KB page-aligned for Pixel 7 Pro & Android 15–17) featuring **Google Fit / Android Health Connect** sync, **TruSleep™** hypnograms, **ECG** waveform viewer + PNG export, **24h ABPM & Cuff Blood Pressure**, **Skin Temp / Daytime HRV / Emotion / Sleep Apnea / 48h Stress**, **Workout GPS + GPX export**, **Onboard Watch Music (`.mp3`) & Apps (`.hap`) managers**, **Custom `.hwt` watch face installer**, **DND / Raise-to-Wake / Remote Camera Shutter / Quick Replies**, VRChat OSC + Chatbox 2.0, 8-zone LAN Touch Alerts, Mobile Screen Studio, and an **AES-256-GCM encrypted PC Bridge** (Wi-Fi LAN UDP `39472` or USB `adb forward tcp:39471 tcp:39471`).
- **5-Stage Visual Connection, Multi-Huawei & BLE `0x180D`** — Live single-screen 5-stage connection pipeline (`Find Watch` → `Windows Bluetooth` → `RFCOMM link` → `Confirmation` → `Sync & ready`), multi-Huawei watch switching, **Phone Bridge** mode, **Repair Bluetooth** link-key recovery, built-in **Bluetooth Adapter Health Check** (with 1-click power-save optimizer), and full standalone **BLE Heart Rate (`0x180D` / `0x2A37`)** mode with millisecond RR-interval HRV and battery.
- **VRChat Pro OSC & Reactive Chatbox 2.0** — Zero-conflict OSCQuery discovery, independent `VRCOSC`, `Nyades`, `Classic`, `Digits`, and `Chatbox` packs, rolling-baseline **`HeartSpike`** (`/avatar/parameters/Nyades/HeartSpike`, `HeartSpikeActive`, `OffWrist`), rich Chatbox 2.0 placeholders (`{bpm}`, `{hrv}`, `{steps}`, `{spo2}`, `{zone}`, `{delta}`, `{track}` via Windows SMTC, `{status}`), and custom parameter routes.
- **VRChat Touch Alerts + 1-Click VRCFury Exporter** — 8-zone body contact map (`Head`, `Chest`, `Back`, `Hips`, `LeftHand`, `RightHand`, `LeftFoot`, `RightFoot`) with per-zone **haptic patterns** (`Tap`, `Double tap`, `Soft wave`, `Strong pulse`, `Heartbeat`), configurable thresholds, hold times, cooldowns, and a 1-click **`NyadesPulse_VRCFury.unitypackage`** generator that bakes your exact OSC paths straight into Unity.
- **SteamVR Elbow Tracker & Watch Wrist Gestures** — Built-in SteamVR driver with 6-DOF gyro fusion, T-pose & waist calibration, and standalone **Wrist Gestures** (`DoubleTwist` / `DoubleShake`) mapped to VRChat OSC pulse, VRChat mic mute, Windows media Play/Pause, Next Track, or T-pose recalibration (works even with SteamVR off).
- **Screen Studio 2.0 & Watch Faces** — Design `408×480` rectangular or `466×466` round photo/looping-video watch faces with **1-click automatic portable FFmpeg setup**, native Windows **Drag & Drop** (photos, GIFs, MP4s, `.pulseface`, `.hwt`, audio, `.hap`), 1-click **VRChat photo** loader (`Pictures\VRChat`), 4 curated **Style Presets** (`Minimal`, `Liquid Glass`, `Neon HUD`, `Photo Card`), and privacy-safe **`.pulseface`** JSON import/export.
- **Health Dashboard, Smart Notifications & Persistent Audio** — 5-tile Health overview (`Steps`, `Calories`, `SpO2`, `Rest HR`, `HRV`) with **Export CSV** from local SQLite history, smart notification filtering (**Messengers only** + **DND fullscreen**), up to 5 watch alarms, live weather, SMTC media controls, and persistent header/tray **Watch Speaker & Microphone** toggles remembered across reconnects and re-pairs.
- **Liquid Glass UI, Mini-Widget, 5 Languages & First-Run Wizard** — Hardware-accelerated translucent Windows surface, compact always-on-top draggable **Mini-Widget**, rich system tray controls, 3-step first-run onboarding wizard, 7 themes + inline 4-role customizer + Hue Shift, and **English**, **Русский**, **日本語**, **中文**, **한국어**.

<table>
  <tr>
    <td><img src="docs/images/connection.png" alt="5-Stage Watch Connection and BLE 0x180D" /></td>
    <td><img src="docs/images/studio.png" alt="Screen Studio 2.0 watch face editor" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Connection &amp; BLE 0x180D</b> — 5-stage live pipeline, BT adapter health &amp; BLE mode</sub></td>
    <td align="center"><sub><b>Screen Studio 2.0</b> — Drag &amp; drop, VRChat photo, presets, FFmpeg setup &amp; .pulseface</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/touch.png" alt="VRChat Touch Alerts body map and VRCFury export" /></td>
    <td><img src="docs/images/elbow-tracker.png" alt="SteamVR Elbow Tracker and Wrist Gestures" /></td>
  </tr>
  <tr>
    <td align="center"><sub><b>VRChat Touch Alerts</b> — 8-zone contact map, per-zone haptics &amp; 1-click VRCFury export</sub></td>
    <td align="center"><sub><b>Elbow Tracker &amp; Gestures</b> — 6-DOF gyro fusion &amp; wrist twist/shake shortcuts</sub></td>
  </tr>
</table>

## Download & Install

Download from [**GitHub Releases**](https://github.com/N1ades/nyades-pulse/releases/latest):

| File | Recommended for |
| :--- | :--- |
| **`Nyades-Pulse-Windows-x64.exe`** | Fastest Windows setup — single portable executable with built-in auto-updates |
| **`Nyades-Pulse-Windows-x64.zip`** | Full portable Windows bundle including `Nyades Pulse.exe`, `README.txt`, `LICENSE`, third-party notices, and `SHA256SUMS.txt` |
| **`Nyades-Pulse-Android.apk`** | Android Companion APK (`arm64-v8a` 16 KB aligned for Pixel 7 Pro / Android 15–16) with full standalone mode + Encrypted PC Bridge |
| **`SHA256SUMS.txt`** | Verifying release checksums before running |

1. Place `Nyades-Pulse-Windows-x64.exe` (or extract the ZIP as `Nyades Pulse.exe`) into a private local folder inside your Windows user profile, such as `%LOCALAPPDATA%\Programs\NyadesPulse\`.
2. Launch the app and walk through the quick 3-step onboarding wizard (language/theme, Huawei Watch or BLE `0x180D`, quick toggles). Close the window at any time to keep Pulse running in the Windows system tray.
3. Optional: enable **Start with Windows** or launch the always-on-top **Mini-Widget** from **Options** or the system tray menu. Use `--manual-connect` to launch without initiating an automatic watch connection.

> **Requirements:** Windows 10/11 x64 with Bluetooth Classic or Bluetooth LE support. Screen Studio can download portable FFmpeg automatically in 1 click (`%LOCALAPPDATA%\NyadesPulse\tools\ffmpeg.exe`) for animated video/GIF watch faces. SteamVR is optional for the virtual elbow tracker.

## Portable Auto-Updates

Nyades Pulse checks the latest published stable GitHub Release (`N1ades/nyades-pulse`) shortly after startup and periodically while running. Open **Options → Updates** (or click the version badge in the bottom-left sidebar) to check manually or install a newer release.

- **Explicit install only:** Pulse never replaces itself silently. Downloads begin only after you click **Install & restart** in the Updates panel.
- **Strict verification:** Only published, non-draft, non-prerelease `vX.Y.Z` tags from this repository are accepted. The downloaded `Nyades-Pulse-Windows-x64.exe` must match the exact byte length, the GitHub-provided **SHA-256 digest**, and a valid Windows x64 PE header (`0x8664`). Redirects are restricted to GitHub's HTTPS release-asset hosts.
- **Safe local path policy:** Automatic updates run only in a non-elevated Windows session when the executable is named `Nyades Pulse.exe`, `nyades-pulse.exe`, or `Nyades-Pulse-Windows-x64.exe` inside a privately owned, non-shared local folder under your Windows user profile (no network drives or reparse points).
- **Atomic swap & automatic rollback:** The update is staged in a sibling `.pulse-update-vX.Y.Z-*` directory alongside a durable `update-journal.json` and `previous.exe` backup, swapped atomically via `ReplaceFileW`, verified with `--pulse-update-identity`, and confirmed live via a startup health handshake. If anything fails after closing, the helper restores `previous.exe` automatically.

## VRChat Touch Alerts & VRCFury Setup

The **Touch alerts** workspace is off by default. Enable the zones you want, pick a haptic pattern per zone, and switch **Watch alerts** on:

- Click **VRCFury prefab** to generate a ready-to-import `NyadesPulse_VRCFury.unitypackage` containing an automated Unity setup script (`Tools → Nyades Pulse → Setup VRCFury Contacts`) pre-populated with your exact 8 OSC receiver addresses and wrist gesture parameter.
- The local OSC listener binds only to IPv4 loopback (`127.0.0.1`, default port `9001`, separate from Pulse's OSC output to VRChat on `9000`).
- Default paths use `/avatar/parameters/Nyades/Contact/{Head,Chest,Back,Hips,LeftHand,RightHand,LeftFoot,RightFoot}`.

## Persistent Watch Audio Toggle

Use the headphone and microphone icons in the top-right header (or the Windows system tray menu, or **Audio & apps**, shortcuts `1`, `2`, `R`) to toggle the connected Huawei Watch's Windows Bluetooth playback and microphone endpoints with a single click — no UAC prompt required. Your choices are saved in `settings.ini` and automatically restored after reconnects, re-pairs, or tray startups.

## Privacy & Local Data

Nyades Pulse is completely local-first and sends no telemetry or analytics:

- Settings, local heart-rate history (`history.sqlite3`), exported `.csv`/`.unitypackage`/`.pulseface` files (with local paths stripped from `.pulseface`), watch session credentials, and rotating local diagnostics (`pulse.log`, 4 × 1 MiB JSONL, stripped of raw samples, device addresses, messages, and credentials) live under `%LOCALAPPDATA%\NyadesPulse\`.
- Network requests occur only for explicit user actions or features: checking/downloading GitHub Releases (`api.github.com` / `github.com`), 1-click portable FFmpeg installation (strict HTTPS allowlist), and optional Watch Weather lookups.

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
