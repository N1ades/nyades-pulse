# Pulse SteamVR Dashboard integration

Baseline: b743a8360dbff719da6b0aa0ee3102b2c354af21.
Goal: one user-facing app, under Motion & elbow → Auto Elbow. The dashboard is
off by default and scoped to the current Pulse run. A click enables a hidden
child of the same installed binary, not a second application/installer. A
trusted already-running SteamVR session remains a prerequisite. Preview is
read-only and never publishes a tracker or changes roles.

An in-process overlay would contend for OpenVR initialization with Pulse's
optical reader; an opaque adjacent executable would complicate packaging and
verification. Use a static native renderer with a separate child entry before
any normal Pulse runtime startup. Its one inherited pipe is bound to the same
verified parent and is never a network or driver interface. Local mode switches
do not enable the wrist source. Fresh diagnostics may supply a 480-byte view
of the already authorized estimator; no old or inferred view becomes a device.

1. RED mocking child start/close/ended/duplicate/timeout/rapid restart; then
   implement exact one-child state machine. Prefer pipe EOF; one owned child
   fallback only if the internal component will not exit.
2. Wire an explicit Pulse control to the supervisor; no constructor/saved
   preference starts it. Quit reaps the child, while minimizing Pulse merely
   clears its foreground watch data. Tests click through the existing UI.
3. Link a verified static renderer and route through native subprocess tests
   that veto VR even if it is available. Verify route from the same PE, loader
   markers, negative runtime actions, stdout/exit status, old branch and
   artifact identity. No true VR, VRChat, device, profiles or driver touched.


## Operating and reproducing

The Windows UI uses its existing English labels: Motion & elbow -> Auto Elbow
-> SteamVR dashboard. It is off every ordinary startup and can wait for an
already-running compatible SteamVR session after explicit enable. A separate
monitored process of the same image is expected; no helper EXE needs to be
shipped or started by the user. Leaving the desktop preview withdraws its D3
data but does not close the dashboard. The renderer can show independent live
HMD/controller context without a watch; it cannot measure a unique elbow.

Explicit no-app entry: --elbow-dashboard-wait. It hosts only the managed
child and an open pipe, never normal Pulse startup or profiles. Stop the new
worker with --elbow-dashboard-stop. This versioned native event is separate
from Preview 0.1 and never stops SteamVR itself. Parent death or pipe EOF
causes worker shutdown; one worker per approved local session.

Build/verify the exact paired source with qa/pulse-dashboard/build.ps1. The
script validates the archive SHA and the two synthetic dataset hashes, builds
with --offline, and with -VerifyOffline invokes only --pulse-dashboard-proof.
That path binds the same-image C ABI, requires no installed watch, forces
native runtime attachment off, and checks EOF, invalid parent, duplicate,
and WARP renderer. It inspects VR process absence before/after and rejects
any test profile writes. No normal product, SteamVR or watch command is run.
The archive is the separately verified dashboard 0.2 renderer, not a driver.
Runtime compatibility after Valve updates needs an updated verified pin.

## Native artifact provenance

The independently checked C++ 0.2 worker was built with MSVC 14.44.35207,
Windows SDK 10.0.26100.0, /MD and the included Valve OpenVR 2.18.4 header
and license. It is statically linked, not registered as a driver. The
paired reference archive is 777,326 bytes, SHA-256:

    EF3AFF297244D7E8C7E3EC1C08D6AAE2EE890076C209A880455FBB7AF3D5E0B9

The pinned source and synthetic clips are included in qa/pulse-dashboard/native.
Use qa/pulse-dashboard/build-native.ps1 to recreate the static library without
launching anything. COFF debug metadata embeds its build directory and object
timestamp, so an archive in a different path need not have the same digest.
This candidate uses the exact independently checked archive above.

The 0.2 local stop event is Local\Nyades.Pulse.Elbow.Preview.02.Stop.
Runtime-disabled proof uses a different 02.Proof.Stop suffix. Neither touches
the old preview's key. Error status 27 means one managed worker already owns
this session, 29 means invalid same-image/pipe parent, and 78 means the native
archive was not linked. Status 20 on Stop means no new worker was waiting.
No use of --elbow-dashboard-wait or --elbow-dashboard-stop is required for
ordinary Pulse UI operation.
