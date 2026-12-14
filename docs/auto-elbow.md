# Auto Elbow: local model preview (rc.27, Windows x64)

rc.28 controls, benchmark and non-claims: [Auto Elbow comparison](auto-elbow-rc28.md). The following is the historical rc.27 baseline.

Entry point: **Motion & elbow → Auto Elbow → Left / Right → Start preview**.
Choose the wrist wearing the D3. A D3 already connected to Pulse is required.
The calibration wizard is not called, and no existing profile is read or changed.
The three Vive trackers and all SteamVR device roles are left alone.

### Data flow

1. After an explicit click, dispatch rechecks foreground ownership. Only then
   does the pose worker start. Until a unique, already running SteamVR server
   belonging to this user and Windows session is found, the worker polls the
   process list only. An absent, mismatched, inaccessible or competing runtime
   is not eligible. No automatic SteamVR launch.
2. The x64 reader checks the local Valve installation, uses the documented
   Background application type, and asks specifically for the C function table
   IVRSystem_026. The reader samples the HMD and only a unique controller in
   the chosen role in the same 64-device Standing-space call with prediction 0.
   A GenericTracker is never used as a controller. Tracking must be Running_OK
   with valid connected poses, proper rotations and finite nonzero positions.
   Device and origin changes invalidate the epoch. An unsupported runtime and
   non-standard location fail closed. The supported root for this candidate is
   C:\Program Files (x86)\Steam\steamapps\common\SteamVR.
3. Only a fresh optical pair makes the UI issue PreviewArm(session).
   Dispatch rechecks the hand, optical epoch, page, foreground and D3 lease.
   The ordinary authenticated D3 worker requests both sensors with the current
   catalogue's IDs; authorization does not carry over between sessions.
   No stream from merely opening the page, waiting for VR or playing a test.
   Other Pulse functions retain their existing lifecycles.
4. The preview draws two projections. Yellow = a single **anatomical prior**,
   based on the HMD's horizontal right axis and an approximate shoulder and
   arm (31 cm upper arm, 33 cm lower segment ending at controller grip).
   A hand can swivel independently. The grip is a proxy for the wrist;
   neither the wrist orientation nor the user's exact lengths are measured.
   The model uses no heading integration, fitted gain or fabricated SI units.
5. The forearm axis in watch coordinates is unknown. Each sufficiently calm
   view constrains its projection on the normalized acceleration direction
   to the range geometrically possible for the entire shoulder/grip elbow
   circle. Admission requires at least four recent, paired windows. Successive
   independent views require a displacement and a co-occurring change in
   watch rate relative to packet noise, not two unrelated changes over time.
   The method assumes a stable watch and similar grip, and is not guaranteed
   to distinguish linear acceleration from gravity. It does not force any
   gesture or ask the user to confirm a pose.
6. After at least three noncoplanar observations, all six faces of a unit cube
   are searched, not one guessed axis or sign. Quantization, posture and model
   margins enlarge the feasible region. Cyan = conditional height interval
   **on both branches**, not a confidence score, accuracy guarantee, or new
   joint measurement. In the absence of evidence, only the yellow estimate
   is displayed. The informed interval expires; it is not a saved calibration.

### Freshness, cancellation and diagnostics

- SteamVR sample time is the local poll start, **not** a device capture clock.
  The UI age gate is 80 ms. No D3-to-SteamVR absolute time conversion is
  asserted. Host offset over 110 ms disallows association. The estimator
  bounds paired input age at 200 ms; the shared D3 lease expires after
  250 ms without fresh data. The previous frame is removed on input loss.
- Memory is bounded: one VR snapshot, at most 64 queued D3 pairs, four recent
  windows, up to 24 aggregate observations for 25 s. A complete nine-pair
  packet after a ten-pair packet is valid when clocks and cadence agree.
  Isolated bad windows reset local evidence without synthesizing a tenth
  reading. Transport corruption, loss of a source, role/epoch turnover and
  excessive age stop the preview. No estimate bridges a disconnect.
- Stop, Esc, loss of foreground, minimization, navigation and window close
  revoke authority. Stopping waits for both matching replies and the quiet
  read boundary. Late data keeps Stop unverified. A new connection does not
  reuse old state and does not start anything automatically.
- The ordinary local pulse.log records typed AutoElbow events, not positions,
  roles, hardware IDs, raw samples or profile data. SteamVR/Pending and
  SteamVR/Unavailable precede SteamVR/Ok (controller and HMD available);
  WatchStream/Pending precedes IkPreview/Ok or ElbowRange/Ok. Stop/Started
  is separate from Stop/Acknowledged or Stop/Unverified.

### Repeatable offline verification

No application startup flag is needed or accepted for simulation. The neutral
test executable is a **separate Windows Rust test entry**. The production
Win32 loader is not compiled into it. These cases have no Runtime or radio
thread: a test-only tripwire fails before the real watch worker can spawn.
The binary under target/arm-fixtures is a local QA artifact, not for shipping.

From this checkout in PowerShell, after checking the test hash against
the build handoff:

    .\qa\auto-elbow\smoke.ps1 -ExpectedSha256 <test-exe-hash>

That script refuses a different binary or a running VR process, isolates
profile directories, and runs exactly three assertions:
- absent server → externally available → startup race → fresh role → loss;
- production UI actions + catalogue + dynamic-slot pair parser + reversed ACKs
  + 34×10 and 1×9 reads + Stop with late Start reply + quiet versus late
  data; rereads the isolated log and enforces a closed field allowlist;
- a hidden 1220×700 Windows GPU surface with the production controls. The five
  synthetic frames are under target/arm-fixtures/proof/auto-elbow-*.png.
  The two sensor lanes and SteamVR mailbox are injected; the UI, estimator,
  renderer and live state transitions are not screenshots or test overrides.

To rebuild the test runner with Cargo use the study optimization profile,
not the study feature: cargo test --locked --offline --profile study
--features arm-calibration --bin nyades-pulse --no-run. A separately built
test executable must be copied under target/arm-fixtures/auto-preview-simulation.exe
and independently hash-checked before the smoke command. Quick independent
C-to-Rust ABI proof: .\qa\auto-elbow\run.ps1 (MSVC and Rust, no OpenVR imports).
The main QA run also includes stationary/no-drift, mirror ambiguity, wrist
swivel, pressure on timestamps, stale data and reconnect, both hands,
occlusion, invalid devices and delayed recenter/role events.

### What this does not prove

No live OpenVR initialization, tracking, worn joint accuracy, watch command,
driver registration, OSC output, or virtual device creation is part of the proof.
An installed DLL and a matching test ABI do not prove the actual running
runtime will expose that interface, or that its controller role hints will be
usable. A controller in a hand is not a rigid forearm reference. This preview
does **not** create an elbow device in SteamVR or VRChat and no downstream
tracker/driver transport is connected.

### Valve ABI references

- [Background client enum](https://github.com/ValveSoftware/openvr/blob/v2.18.4/headers/openvr.h#L1645)
- [C table and role slots](https://github.com/ValveSoftware/openvr/blob/v2.18.4/headers/openvr_capi.h#L2909-L2932)
- [TrackedDevicePose_t](https://github.com/ValveSoftware/openvr/blob/v2.18.4/headers/openvr_capi.h#L2215-L2223)
- [VR_GetRuntimePath length contract](https://github.com/ValveSoftware/openvr/blob/v2.18.4/src/openvr_api_public.cpp#L268-L297)
