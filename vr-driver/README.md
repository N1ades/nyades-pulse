# Nyades Pulse SteamVR elbow driver
**Engineering QA only - do not install this unsigned archive.** No production upper-arm pose source is qualified. The DLL can register one real Valve-interface virtual tracker when explicitly enabled, but the default and QA ZIP binaries have no approved producer policy linked. They cannot give VRChat a valid calibration pose. There is no installer, device enablement, SteamVR launch, role-setting command, or network listener in either ZIP.

## Supported boundary
The pinned Valve SDK v2.18.4 server ABI is IServerTrackedDeviceProvider_004  ITrackedDeviceServerDriver_005  IVRServerDriverHost_006. The only DLL export is HmdDriverFactory. The provider asks the host for one TrackedDeviceClass_GenericTracker, with immutable NYADES-PULSE-ELBOW-L or NYADES-PULSE-ELBOW-R. It sets properties only in its assigned container, writes no IVRSettings, and will not emit a pose until the explicit side is bound to the corresponding TrackerRole_LeftElbow or TrackerRole_RightElbow. It does not imitate Vive hardware or assign Handed.

The Valve manifest packages a real win64 DLL and /pose/raw capability. Current QA manifest keeps alwaysActivate=false, own enable=false, own allow_registration=false, and no selected side. Valve's per-driver alwaysActivate option is the supported way to load alongside a different active HMD driver when deliberately enabled; that release choice must be validated, not replaced by a global activateMultipleDrivers edit. A mock host has not proven that actual SteamVR grants a role, loads alongside an HMD, or advertises the virtual tracker to VRChat. Existing Vive role mappings are neither written nor used as authorization. The future installer must consent to its own add-on, leave every other role alone and support an uninstall of only its files/registration. No signing key is supplied or used.

Stock VRChat calibration remains its own action. VRChat's documented elbow input is a tracker **above** the elbow, not the wrist or the bare elbow joint. A useful candidate needs independently qualified upper-arm position **and** orientation, a verified mounting profile, the current hand and source generations, measured time bounds, and an independent readback of its mapping into the active SteamVR origin. No demo, raw controller, optical prior, watch orientation alone, or ambiguity is converted into that claim. The output is withheld on loss, standby, expired timing, role, identity or origin changes. Repeated data on render ticks does not refresh the source. Fixed in-memory replay and mock evidence are not a physical validation.

## Diagnostic channel
The optional, compile-disabled-by-default native PipeFeed verifies a local Windows message pipe restricted to the logon SID, rejects remote clients, checks the connected process, and requires a newly challenged ECDSA P-256 signature for every diagnostic packet. Same-user PID in the offline proof is not the release identity check: signed_peer.cpp verifies the exact approved install image hash, process path, and Authenticode leaf SHA-256 from trusted provisioning. Invalid, stale, replayed, opposite-hand, wrong-signer, and disconnected input cannot retain a previous status. The protocol is fixed-size and has no pose opcode or fields for coordinates, BLE packets, biometrics, or driver settings. The Pulse sender additionally defaults OFF at compile and opt-in levels. User-approved enrollment of an external non-exportable key and a provisioned, signed identity policy are required and were not performed. These controls are not claims about resistance to arbitrary code executing inside either approved process as the same user.

A qualified motion transport is not yet attached. The diagnostic adapter never sets auth evidence for Gate::begin or claims VerifiedHardware, even when its diagnostic message signature is genuine. A build may supply the reviewed diagnostic policy through NYADES_ELBOW_DIAGNOSTIC_POLICY_HEADER and link the Pipe, verifier and signed peer objects; no such release policy is in the top-level proof build. Signing the diagnostic channel is not physical tracking evidence.

## Local QA trace
The QA build starts a fixed redacted journal without a calibration or trace button after an approved local SteamVR runtime loads the add-on. During the standalone fake-host test no real runtime is initialized and the real user profile is not used. The normal/default-OFF build does not link the sidecar writer. The completion script compares the actual unpacked DLLs, not an adjacent build copy.

QA sidecar directory: LocalAppData/NyadesPulse/DriverQA. The current and previous snapshots are elbow-driver-current.jsonl and elbow-driver-previous.jsonl; elbow-driver-pending.jsonl is a temporary fully flushed replacement. A single background writer saves at most once per second while running, and can write a startup fault before any tracked device exists. Each file is capped at 32 KiB. No automatic uploads, network destinations, a third historical copy, log of entire frames, or encryption keys. No coordinates, raw data, nonces, signing material, machine names, user names, external tracker serials or arbitrary external strings: all event/reason values are enumerations. If the driver never loads, no driver-side evidence can exist; check the OS loader and review the SteamVR add-on status without starting another runtime.

The first JSONL line has schema nyades-elbow-trace/v1, driver, openvr_sdk, protocol, clock, 128-bit random provider_run, enablement, kept, omitted, startup, dropped, and the paired UTC ms and QPC ns origin. The exact keys are created_utc_ms (number) and created_qpc_ns (decimal string). The provider_run changes at a new provider initialization. Read-through USB/BLE/session replay is not implied. Startup events have a separate retained lane and are followed by most-recent-first bounded records. Repeated state events use repeat; pose acceptance is limited to 10 Hz. seq, qpc_ns, origin_epoch, channel_epoch, lease_generation, optical_epoch are decimal strings, so JavaScript readers do not lose precision. age_ms is a number or null. Correlate with run, channel generation, and source sequence together; do not compare unanchored QPC between Windows boots.

There is also a read-only request nyades-elbow-trace/v1 through an already-owned IVRDebug_001 client. The passive reader is client/read_trace.hpp in the source checkout. It sends the request only to the uniquely matched own GenericTracker, verifies its identity/liveness before and after the call, validates buffer boundaries, and makes no SteamVR initialization call. A retaining collector must parse exact fields, confirm kept matches actual line count, and never trust extra keys in returned data.

## Reproduce locally without SteamVR/VRChat
From the repository root, in Windows PowerShell with pinned MSVC+SDK:
  .\vr-driver\build-offline.ps1
  .\vr-driver\build-offline.ps1 -StableBaseline

For the additional isolated Rust-to-C++ cross-process proof pass -RustProof specifying the fully qualified proof executable from qa/elbow-diagnostic-proof and its exact -RustProofSha256. That proof uses new ephemeral CNG fixture keys, no signing store or release keys. Check the build output for SDK/PE/ZIP validation and artifact hashes. The native tests refuse to start if SteamVR or VRChat processes already exist. Extracted QA DLL runs with a fake Valve context only. Tests and private sidecar copies use an isolated target subdirectory. A real positive tracking session is an independent all-in-one hardware gate still open, not something this ZIP simulates away.

Authoritative references:
- Valve OpenVR 2.18.4, commit 89a78f2224fae83a99334ee87609be92daed17f1: https://github.com/ValveSoftware/openvr/blob/89a78f2224fae83a99334ee87609be92daed17f1/docs/Driver_API_Documentation.md
- VRChat Full-Body Tracking: https://docs.vrchat.com/docs/full-body-tracking
- SlimeVR mixed tracking (an example of the SteamVR path, not a dependency): https://docs.slimevr.dev/tools/steamvr-trackers-mixing.html
- Microsoft logon SID ACL for pipes: https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights

## Stable health-only capture
For the ordinary driver build used after a deliberate future add-on installation, use
  .\vr-driver\build-offline.ps1 -StableHealth

No trace switch is needed after the actual runtime loads this driver. This variant
writes only a compact local lifecycle/health journal under
LocalAppData/NyadesPulse/DriverHealth, with the same two rotated snapshots.
Each JSONL file written by this variant is capped at 16 KiB, with up to 64 normal
summary rows and 16 pinned startup rows. It includes a random provider run,
relative elapsed time, stable factory/init/register/device/standby/IPC states
and a repeat count. It omits sample times, absolute clocks, capture epochs and
sequence IDs, all pose-specific rows, successful packet detail, and motion data.
The QA build is unchanged and used only with private diagnostic consent.

The historical -StableBaseline option proves the disabled-writer negative
control; it is not the recommended stable distribution mode. All artifacts
from this offline script remain unsigned and not for installation.
