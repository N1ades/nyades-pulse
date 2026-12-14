# Synthetic C-to-Rust OpenVR ABI gate

This folder contains a hand-written x64 C fake and Rust test crate. No
vendor runtime, app, driver, registry, devices, configuration or data
files are used. The module under test is the actual checkout's
src/vr_source.rs; its production loader is excluded by rustc --test.
Tests call only its injectable table adapter. This is ABI/snapshot
verification, not validation of live device behavior.

## Run

From the checkout, with Rust x64 Windows and MSVC Build Tools installed:

    pwsh -NoProfile -File qa/auto-elbow/run.ps1

Only target/arm-fixtures/abi receives generated files. The script does
not use Cargo, download anything, start the app, or load an OpenVR DLL.
It runs a standalone C smoke, then the five externally backed Rust tests
(the imported module's internal tests are not selected). It checks PE
imports before executing the Rust harness.

## Independent observations

- Valve OpenVR 2.18.4 reference commit 89a78f2: the C FnTable:IVRSystem_026
  has 51 pointers. Pose/role/class/connected/event offsets:
  96/144/152/160/168/240 bytes. C checks them at compile time.
- The pose is 80 bytes, alignment 4, with independent matrix, vector,
  result and boolean offsets. 64 poses occupy 5120 bytes. The event is
  64 bytes with union offset 16 in this x64 Windows harness.
- Explicit 0/11/63 markers test matrix order, axis signs and final index.
  The C smoke checks surrounding pose, event and table canaries and
  refuses invalid length/origin/null before writing. Rust exercises null
  slots, wrong version, invalid/out-of-range/wrong-role hand, unavailable
  head, invalid/nonfinite pose, deferred lifecycle events, and backlog.
- VRApplication_Background = 3 and the production call-site argument
  are source checks only. The test binary never calls any real or fake
  OpenVR initialization, shutdown, or generic-interface loader function.
