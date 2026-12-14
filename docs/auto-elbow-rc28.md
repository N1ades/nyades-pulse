# rc.28 Auto Elbow: comparative local preview, output disabled

**Entry**: Motion & elbow → Auto Elbow → choose the wrist → choose the
view → Start preview. SteamVR still must be started by the user; the
program does not launch it. No wrist gesture/wizard or profile writes.
Start under Baseline/Torso is optical-only. Start under Hybrid can request
both sensors only when the verified active hand, optical epoch, focus and
D3 are ready. While active, choosing a view changes display only, not
sensor requests or tracker roles. Stop and focus loss withdraw immediately.

- **Baseline**: exact rc.27 HMD/controller-only anatomical point.
- **Torso**: soft independent waist position, bounded to 2.5 cm change in
  the shoulder prior. No waist pose supplied by the current ordinary VR
  reader; explicitly unavailable rather than a renamed Baseline. The
  typed input and view are exercised in neutral tests and the local fixture.
  No GenericTracker is silently assigned a waist role.
- **Hybrid**: current torso/optical fallback plus watch cues only after
  verified paired delivery, motion and finite-clock checks. Candidate
  sectors keep both physically plausible branches; the history ranking
  never certifies a wrist or picks a mirrored branch as a measurement.
  No absolute yaw, raw scale, or wrist-to-controller rotation assumption.
  The reported spread is an **upper bound** over the modeled candidate
  support, not a measured elbow displacement. No D3 data/no useful evidence
  is labeled and stays a fallback estimate.

Experimental diagnostic V1 is an isolated 480-byte little-endian fixture
schema. The CLI/test creates records, not a production IPC service.
It distinguishes observed HMD/controller/waist/watch age from inferred
points and uncertain branches. Stale input clears old points and branches.
No new SteamVR action file, native tracker, driver registration, OSC output
or production diagnostic page publication. The staged typed PoseProducer
returns Unavailable for every release frame. It never pads an estimated
swing axis with a fake full orientation or publishes a prior-only point.

## Acceptance result on independent records (frozen before evaluation)

Lee & Lee calibrated lab optics with separate head, hand/controller surrogate
and pelvis clusters; independent optical elbow/shoulder used only for scoring.
S02 and S03, Weight_Shift_1 and Squat_Jump_1, zero forearm IMU dropouts by
the published supplementary table. No T-pose alignment to the estimator,
new fit, sampling from S01, or selected results. File payloads size/CRC vetted;
S03's same exact trial names were located at the official ZIP root, not
substituted. Xsens forearm != D3 wrist, independently tracked optical hand
is not an actual controller or wrist joint. Authors' aligned 100Hz streams
with simulated packetization are not validation of physical transport timing.

| Model on 10,850 matched arm-frames | Median elbow error | P95 |
|---|---:|---:|
| rc.27 optical-only | 9.06 cm | 28.72 cm |
| rc.28 optical + optional soft waist, no D3 | 9.57 cm | 25.83 cm |
| rc.28 Hybrid | 9.57 cm | 25.83 cm |

Only 17.91% of 60,584 independently eligible arm-frames yielded a point in
each variant. All three abstained on the same remaining 49,734. The model
rejects when the measured hand-proxy is outside the reachable interval of
the **estimated** shoulder and fixed 31/33 cm segments; the bench does not
separate actual body-size variation, optical hand-vs-grip offset, or shoulder
proxy error within that limitation. It's not evidence of sensor dropout.
Hybrid was exactly the no-D3 estimate on every available frame, with zero
new identified positions and no proven D3 benefit. False-confident rate is
undefined, not 0%, with no identified positions. Worse median despite
a lower tail error in the optical model is not a passed acceptance gate.
These laboratory trials are not a full VR gameplay or worn-D3 accuracy test.

There is deliberately no registered virtual tracker; this build cannot
claim physical VR elbow tracking or readiness for reliable gameplay.

## Reproduce with no devices or installed app

Rust only, from this isolated checkout (no native dependencies in this
standalone QA runner):

    rustc --edition=2024 -O qa/auto-elbow-temporal/replay.rs -o target/temporal-fixtures/temporal-replay.exe

Input protocol per line (spaces): ms, optical, waist, imu flags, then
headXYZ, handXYZ, rightXYZ, forwardXYZ, upXYZ, waistXYZ, accXYZ, gyrXYZ.
Side is argv L/R. Comparison reads three result triples, status, diameter
bound and age; nonexistent data has explicit NaN fields. It compiles
neither OpenVR nor Bluetooth. Frozen held-out runner SHA-256
4CBAD7465B27305D18947C6E2CF2A022CC539E580C1FB83280B6608E529D8E7E.
The saved aggregate and provenance are under qa/auto-elbow-temporal/heldout.
See the exact independent scorer notes there before fetching real data.

The Windows UI intentionally has no simulation startup switch. Run the
hidden fake UI from the separate test binary with isolated profile folders,
no Runtime/watch worker or OpenVR loader. Relevant exact tests under
ui::production_tests::motion::auto_elbow and
app::native::measure::auto_fixture show the real button flow and screen.
The diagnostic wire and native GPU tests are intentionally separate.

Use the supplied QA wrapper from the checkout root with Python and NumPy:

    ./qa/auto-elbow-temporal/reproduce-heldout.ps1

It checks the pinned evaluator and its transport alias with synthetic input,
without reaching the web. For the same public motion replay, keep the exact
frozen runner and add `-Full`. This reads only selected official members and
writes its new aggregate under an isolated target subfolder, preserving the
original report. It does not involve the installed software or any devices.

    ./qa/auto-elbow-temporal/reproduce-heldout.ps1 -Full -Runner "FULL PATH TO FROZEN RUNNER"

For Dashboard test clips, compile
`qa/auto-elbow-temporal/diagnostic_fixture.rs` with `rustc --edition=2024 --test`
and run the exact ignored fixture
`clips::export_two_sides_with_exact_estimator_without_ipc` from the QA checkout.
Each output is 65 480-byte records every 101–102 ms with epochs 1 (left) and 2
(right). It includes deliberately ambiguous and stale frames. No production
app publishes these bytes.
