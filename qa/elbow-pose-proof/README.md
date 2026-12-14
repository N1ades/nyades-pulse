# Windows raw upper-arm transport v2 proof

This is a non-distributable, offline client for the authenticated C++ mock
SteamVR host. It cannot open the production pipe or the diagnostic v1 pipe,
enroll a key, read any live device, launch the app, or register a driver.
Synthetic success does **not** establish elbow accuracy, production eligibility,
SteamVR behavior on real hardware, or VRChat calibration.

## Build and run

In the repository root with the existing Windows Rust toolchain:

    New-Item target/upper-arm-v2 -ItemType Directory -Force | Out-Null
    rustc --edition 2024 --test qa/elbow-pose-proof/main.rs -o target/upper-arm-v2/pose-tests.exe
    & target/upper-arm-v2/pose-tests.exe
    rustc --edition 2024 -C opt-level=2 qa/elbow-pose-proof/main.rs -o target/upper-arm-v2/pulse-upper-arm-proof.exe

The C++ mock owns the pipe and generates a one-time CNG ECDSA P-256 key. It
spawns the test executable with inherited anonymous stdin containing exactly
104 bytes of an ephemeral CNG ECC private-key blob (ECS2), followed by EOF.
No key material belongs in an argument, a file, or the test report. The mock
should pass these arguments:

    \\.\pipe\Nyades.Pulse.Elbow.Pose.v2.Ephemeral.<token> <actual-server-pid> <left|right> <pose-stop|pose-drop|arm-stop|foreign-epoch> [hold-ms]

Token syntax is 1–64 ASCII alphanumeric, dash, or underscore characters.
The optional hold is 0–500 ms, requested only by tests. Expected mode effects:

- **pose-stop:** Arm, require positive ACK, four fresh poses, signed Stop.
- **pose-drop:** same, but close pipe without Stop; server must withdraw.
- **arm-stop:** no position ever sent; signed Stop after Arm ACK.
- **foreign-epoch:** deny locally, close without transmitting the bad pose.
  A zero exit means correct refusal for this case only.
- Exit 64: bad args. 65: no verified peer. 66: wrong/missing handshake.
  67: signing/source refusal. 68: write failure. 69: QPC unavailable.
  70: a test unexpectedly transmitted the disallowed sample.

For both hands, fixture lease IDs are (11, 12, 13, 14, 15, 16), universe 17.
Four samples have x=±(0.280, 0.284, 0.288, 0.292), y=1.38, z=-0.16 and
mirrored yaw ±(0.12, 0.16, 0.20, 0.24) radians. XYZW comes from the actual
Windows client. Head and wrist anchors stay fixed. Synthetic QPC stamps are
assigned only after ACK; lower/upper IMU bounds span 0.5 ms.

## Safety and scope

The next native receiver accepts v2 only behind separate approved enrollment.
Source admission, sender peer pinning and native publisher verification are
separate. This fixture uses a held mock process handle, expected PID, matching
interactive Windows session and a distinct pipe; it does not attest a
production image. The optional application feature 'elbow-pose-transport'
compiles the same sender but does not open a pipe, look up a key, make an
estimate, provide a launch switch or have any production approval. There is
no adapter from Diagnostic, the desktop/VR preview, or demo/replay to
RawUpperArm. In a future deployment the caller must pin the approved receiver
image and provide a separately qualified raw-space upper-arm stream with
current per-lease authority. The body positions and orientation must already
be expressed in independently proved **writer-world raw space**. A transform
observed for HMD or controller optical data alone does not establish the
virtual writer's raw frame. Reject unknown space or time identity; do not
assume equal driver raw coordinates from a matching universe ID.

Passing numerical checks, authentication, and
displaying a pose in the QA host do not provide that qualification.

The sender signs all 256 body bytes of the fixed 320-byte packet, including its
purpose, selected hand, nonce, sampling times and provenance epochs. There is
no keepalive that refreshes an old pose. New activity requires the correct Arm
ACK after every pipe handshake. An invalid sample, a changed lease, an
expired sample, a signer error, a write failure or peer loss closes the pipe.
The sender checks the local clock again after signing, immediately before
writing. The native verifier independently checks the evidence, time and role.
Neither component should report a live pose until independently qualified.


Run the independent Win32/CNG harness (separate from the C++ Provider host)
against the previously built fixture with its exact SHA-256:

    $exe = 'target/upper-arm-v2/pulse-upper-arm-proof.exe'
    python -I -B -S qa/elbow-pose-proof/win_pipe_witness.py $exe (Get-FileHash $exe).Hash

It covers both hands, authenticates the literal signed packets with CNG,
checks that changing one signed byte fails verification, checks real
message-mode pipe withdrawal, and independently forges invalid ACKs against
the mock-only client. It neither contacts an installed runtime nor checks
whether any physical pose is accurate.
