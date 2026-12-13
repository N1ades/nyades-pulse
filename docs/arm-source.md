# D3 paired motion source

The optional `arm-source` feature supplies a foreground reader, not a tracker.
It is off by default. It does not open a device on startup, register a
driver, write samples to disk, send OSC, or open a network endpoint.

## Ownership

1. Request `Runtime::start_arm(session)` only after a manual action with
   the current connected watch. Keep the returned `ArmRequest` on that
   screen. The accelerometer viewer and the paired reader share one gate.
2. Check `view(now)` and drain whole batches with `drain(now)`. Use only
   the current session and stream. Treat anything other than a fresh
   streaming state as no output. Reset integration on a sequence gap.
3. Call `stop()` on cancellation, screen change, lost foreground, or exit.
   Drop also requests cancellation. Pending output is revoked immediately.
   A terminal unverified state requires a new connection and explicit action.
   Never assume that disconnecting confirms a stop on the device.

The existing authenticated worker checks the endpoint, model, and
capability. It reads a complete current catalogue. Exactly one type 3
and one type 4 entry must have distinct usable slots and timestamps.
The four reserved CSeq values identify ACC Start, GYRO Start, GYRO Stop,
and ACC Stop. They are never reused on the same connection. No output
is available before two protected positive Start replies.

Both attempted subscriptions get a separate release on the same link.
If only the first Start left the process, only that sensor is released.
A receive failure triggers best-effort cleanup and never implies success.
A broken frame boundary or lost security context forbids further writes.
Both positive Stop replies and a quiet tail are required for normal closure
of a dual stream. There is no automatic restart or retry loop.

## Data

`Pair` contains signed raw XYZ counts for each sensor. It carries the two
packet ticks, two UTC stamps, local arrival time of the later packet, a
session, a stream identifier, and a one-based sequence for each pair.
Within a batch, `batch_index` starts at zero; all rows share the packet
timestamps. The first clock has only been checked for monotonicity.

Pair only equal-size batches within 1 ms UTC. The matcher tolerates one
initial unmatched batch, not a mid-stream gap. It rejects ambiguous
frames or intervals. A combined 0x7e envelope has synthetic coverage
only. Queue capacity is 64 pairs. Expire complete batches after 250 ms.
A consumer can impose a stricter age. The measured packet delivery rate
is not an individual sample timestamp or a pose update rate.

## Isolated verification

Use an isolated test profile, with no radio or account. The selected
fixtures use synthetic sensor descriptors, packets and an in-memory wire.

```text
cargo test --locked --offline --profile study --features arm-source --bin nyades-pulse -- watch::acc::arm::tests:: watch::acc_link::tests::dual:: --test-threads=1
```

These tests do not establish physical units, orientation, elbow accuracy,
driver interoperability, or performance during a long hardware session.


## Foreground calibration build

Build with feature `arm-calibration` to add the manual wizard. It enables
`arm-source`. The offline peer encoder is a test-only module. No driver,
OSC route or network sender for motion is compiled into the application.
The on-screen instructions and the Windows package guide describe the
three guided movements. The third axis validates the fit; it never
participates in estimating the gain. Show all three residuals after a
fault-free trial with both Stop confirmations and a quiet tail. Retain
the fit for the current connection in memory. Never publish a pose.

If the single-sensor viewer is receiving data, the manual button may
cancel only its own active lease. Capture the connection and stream on
press. Require the same pair on release. Wait for the matching Stop
and quiet tail before opening the wizard. Do not start the dual stream
until the user selects Start calibration. Discard pending navigation if
the app loses focus or the connection, page or stream changes.

The capture uses one uninterrupted stream, with a
128 KiB transient sample budget per turn. The panel renews its foreground
lease as it paints. Failure to renew within 750 ms cancels the capture.
Normal cancellation lets an already started control frame finish within
its original write deadline. No following ENABLE is then permitted.
Optional WinRT media queries and notification icon transfers are deferred
during the trial. Notification text and normal HR routing continue.

The local sequence cannot reveal a missing simultaneous pair of packets.
The producer and the consumer therefore monitor the two batch clocks.
A gap at least 1.5 times the shortest observed interval is ambiguous
between one and two periods. Reject it, including a long first interval
that only becomes apparent later. A uniformly decimated stream cannot be
excluded solely by relative timing. The capture also checks clock drift,
clipping, stable sample counts, distinct axes, rest and fresh full batches.
The clock model, physical gain and usability remain unverified on hardware.

## Timebase

The device ticks must increase, but the firmware does not establish a
conversion factor. Do not treat them as milliseconds. Calculate sample
intervals from the mean of the two UTC deltas divided by the equal batch
size. Actual sensor sample times within each batch are unknown. The
local clock can be equal for separate batches from a single receive.
Keep the pair tolerance (1 ms), age and elapsed-time checks (200 ms),
sequence, quality and missing-batch protection. Report timing problems
by source: B for batches, T for tick order, U for UTC and H for host.
Only relative ranges and lengths are available to the calibration UI.

## Local export

Save profile is optional and available only for a valid result on the
same connection. A new UTF-8 v1 document contains estimated count scales,
bias, proper rotation bases and all three residuals. Screen-frame axes
are marked unknown when not separately verified. Wrist and mounting
edge are optional user inputs. Do not substitute any of these values for
heading or session yaw. Check file size, schema, CRC32 and geometry on
readback. CRC32 detects damage; it is not an authenticity guarantee.
Do not start a device or restore a pose when reading an exported fit.

## Stop verification in rc.19

- Display the trigger separately from the result. For each sensor, show
  the Stop response and elapsed time, the batch counts before and after
  that response, the count after both responses and any repeated Stop or
  late Start replies. The counts measure receipt and processing, not
  continued physical sampling. Do not retain identifiers, absolute
  timestamps, packet bodies or sensor values in this report.
- Keep a failed Stop blocked on its original connection. A transient
  offline, zero-generation, conflicting or unconfirmed snapshot cannot
  clear the warning. Refreshing a gallery does not change the transport.
  A new authenticated D3 connection clears the stale
  status only. It cannot grant an automatic Start, retry or export.
- A separate boundary error could report success before dispatching a
  late frame or observing a read error. Complete the 450 ms observation
  only after a successful read and dispatch of the whole returned batch.
  If the parser discarded a frame, do not verify. At the first read at
  least one receive quantum (250 ms) past the observation deadline,
  also reject a frame that is still incomplete. An intact unrelated
  reply goes to its regular consumer and is not sensor traffic.
  No extra Stop, no additional subscription, no longer ACK timeout.
- The previous on-screen failure was not reproduced in a short hardware
  check. Neither the stale heading nor the false-success edge explains
  that failure. Long, encrypted wizard runs and interrupted turns were
  tested with generated samples and a virtual clock, not a physical fit.


## Natural motion calibration in rc.21

The former rc.20 wizard treated 90 degrees as a known calibration
reference. An observed angle of 93.02 degrees could be displayed as
93.0 while failing the test. The new guide does not score a human
against a nominal angle. It checks whether the observations support
calibration of the sensors. Direction labels are still a user input,
not an independent identification of the physical edge.

- Require a rest on both UTC clocks (>=500 ms and >=50 pairs), then
  one smooth movement and a second rest. Do not lose a slow onset or
  include deceleration as bias. Keep the home direction across small
  adjustments and automatic retries. An automatic return does not
  extend the 60 s per-step watchdog. Returning cannot clear a gap,
  source mismatch, lost foreground, abnormal read or an unknown Stop.
- Each endpoint pair proposes an angle by atan2(norm(cross),dot).
  This is observable from gravity only under a horizontal-axis
  assumption. Reject insufficient arcs, near-degeneracy, small-circle
  evidence, rotation reversals, translational shocks and inconsistent
  rates. The coverage domain is 55..110 degrees, with only a count
  quantization allowance (<=0.1 degree). This is not a requested target.
  A concentration test on the individual increments avoids treating
  a brief impulse plus quiet samples as a long rotation. In rc.21 the
  remaining six-second integration ceiling could still prematurely
  reject a valid sweep. It was removed in rc.22.
- Check direction, support and gyroscope increments in short windows.
  Use only the first two independent motions to estimate the common
  rate scale, rotation, gravity norm and bias. Validate vector errors
  both at the ends and in separate angular sections. The third is a
  veto, never an optimizer input. Its signed direction is checked against
  the two references; its arc length need not equal either of theirs.
- Only a fully validated sensor fit can survive a verified Stop for both
  sensors and a clean, quiet final read. If alignment with the case is
  less certain than the sensor fit, keep that distinction: no inferred
  case frame or wrist assignment, no mounting UI; optional sensor-only
  export. Only an explicit local save writes a new numbered profile.
- These tests use synthetic signals and an in-memory encrypted wire.
  Controlled inertial models can challenge the estimator. They cannot
  prove hardware calibration: some combinations of gravity and
  acceleration are indistinguishable, and inertial data alone cannot
  establish a fixed global heading, strap alignment or an elbow pose.

## Rest-based continuation in rc.22

- A short settled arc is a pause, not the end of an attempt. A later
  movement on the same axis remains relative to the original ready pose.
  A useful stationary endpoint is evaluated immediately. Returning to
  the start re-arms only after a new rest. The 60 s per-step watchdog
  still closes both channels with no automatic extension during a pause.
- The initial gyro zero stays anchored to the first qualified rest.
  Detect a shallow onset before the user has left the starting posture.
  Do not admit a braking tail when it could bias the integrated angle.
  Test the bias displacement, not time since movement began.
- Within verified intermediate rests, take the norm of the signed sum
  over short bins for the path-length test. Preserve signed rate, energy,
  gravity samples and the actual timebase. Reject coherent gyro drift.
  Waiting is not evidence that a curve was planar or flowed smoothly.
- Both arrival and sensor-clock checks happen before the current step is
  packed. Retain the six signed counts, two exact clock deltas and batch
  width in 16 bytes; static budget 128 KiB (8192 pairs) for the step.
  Evaluate in place without a second full motion vector. If the stream
  exceeds the budget, stop and report that fact, never trim the gesture.
- Only the calibration controls and their local backdrop use a foreground
  plate to keep text readable on bright and dark windows. Glass opacity
  on other pages and the user's saved appearance stay unchanged.

### rc.23 - one step, one current action

Keep the wizard on its existing authenticated session. Present a single
instruction separate from the observed signal. The watch illustration
marks the requested edge; before calibration it is not evidence that the
user lifted that edge. The unsigned approximate change in apparent gravity
compares the latest *whole* batch against the fixed starting rest. Do not
interpolate, display a goal, or expose a retained rejected angle as live.

- P1-P5: establish a stable start. Distinguish an incorrect starting
  direction from an unstable watch. M0: rotation but little tilt. M1-M3:
  ready, moving, pause suggestion only. D0: no fresh sample at render;
  remove needle. H01/H02 in capture still stop a stale stream.
- H0-H5: full quiet window needed, support direction changing, uneven
  acceleration, rotation, gyro spikes, or changed resting rate. H6:
  partial rest; keep the first qualified endpoint and all original data.
  H7: the zero-rate shift risks biasing this motion. It is not a request
  for a more precise endpoint.
- Two non-overlapping, equivalent windows that repeat a rate failure
  can reject this step, never accept it. R3/R4/R7: return to the start.
  Real support, rate or direction changes force full re-evaluation.
  An automatic return does not extend the watchdog or reopen a stream.
- Step 2 follows one accepted motion, step 3 checks the first two. No
  export before both Stop replies and the quiet tail. No network output.

Regression cases: 0.7/12/45 s at rest; a stable small offset and a larger
one; episodic spikes and continuous motion; no data; freshness/cancel;
DPI and hidden synthetic GPU through the viewer and Start buttons.

## rc.24: settling, continuity and local diagnostics

The raw-count motion trigger is not itself a calibrated endpoint test.
A candidate with ambiguous count changes needs two disjoint stable
windows. Freeze the proposed end and check the combined rest without
dropping individual samples. Keep the 0.05 rad/s peak, 0.04 rad/s zero
and 1% bias budget; preserve all path checks and the held-out third move.
Compare all batch-mean directions in the window, not just its edges.
The synthetic noise sweeps are not measurements of the wearer's noise floor.

A single complete, aligned nine-pair batch after at least six ten-pair
batches can invalidate just the current move. Quarantine it, keep the
step deadline and accepted turns, and require a new starting rest.
Do not infer a missing tenth sample or integrate across the cut. Reject
incomplete batches, implausible gaps or repeated changes in the same step.

Local-only JSONL diagnostics are enabled on ordinary production starts.
See the Windows readme for location and limits. WristCalibration records
an attempt ordinal local to this process, times relative to Start, step, reason, quality,
and a scalar check with threshold and window when available. H1 is changing
support direction, R4p excess peak rate, R7d the integrated bias budget,
and R7z an excess zero shift. B02 reports an observed count vs. expected
count, separate device UTC deltas (ms), tick deltas (unknown units) and
PC arrival delta (ms). A retry restarts only the current move,
whereas failed ends capture. B03 denotes incomplete input. Per-sensor
StopAcc/StopGyro and the overall release are separate from step acceptance.
Only a fully checked fit after both Stops can reach Complete. No automatic
profile export, source samples, identity, pose angle, or health readings.
The bounded 256-event queue reserves 32 slots against ordinary traffic.
A slow disk or full queue may drop events without affecting the protocol.
B05 and H06 indicate a stream waiting for its partner; B06 is mismatched
pair counts. B09 means no new pair in time. B10 is an invalid frame.
B11 is a reader queue gap, B12 a broken sequence or ownership check,
B13 missing Start confirmation. T01/T02 identify repeated/backwards
ticks and U03/U04 repeated/backwards UTC on the respective sensor.
These errors are not recoverable nine-pair events.

## rc.25: isolate terminal settling from inertial support

The ordinary capture path and the thresholds remain the default. Only a
confirmed R7d at two disjoint, matching end rests may propose a cut. A
short pose, a paused arc, a non-ten-pair run, or missing continuity gives
no recovery. Use the single gyro-neutral suffix touching the endpoint;
never search for an interval that produces a convenient score.

Require at least 500 ms by both watch clocks and at least 50 pairs in
the suffix, every individual force vector within 6% of the final support,
and agreement of every overlapping full half-second vector mean in both
direction and magnitude. The 1% ceiling applies to the smaller of active
integrated speed and signed displacement. Charge half the endpoint-rate
difference for the active duration, all off-axis difference for the
original duration, twice the largest reverse integral about the end rest
(for a mid-suffix spin and return), and the largest support residual.
This bounds the modelled contributions, not arbitrary unobserved motion.
Both rate limits, signed trajectory checks, two reference axes and the
independent control still apply. The fit, profile and stream are unchanged.

WristCalibration F3 logs the original scalar comparison with its actual
integration time and pair count. The comparison includes prior failed
holds; the existing H7d/R7d window records the endpoint evidence only.
F4 records a recovered step with the reduced comparison, **not** profile
completion. F5 no qualifying suffix; F6 uncertainty too high; F7 support
mismatch; F8 possible rotation or excessive rate; F9 remaining geometry
or stream failure. A failed segmentation still rejects the original R7d.
No vectors or personal readings are recorded. The three accepted steps
still require two verified Stops and the quiet tail before manual export.

Synthetic regression model: 80 degrees in 1.523 s followed by 16.443 s
of oscillating measured acceleration and a constant axis-aligned rate
offset; F3 8.661309%, F4 0.880795%. Equivalent elapsed time with rotation
about gravity is rejected. This is a counterexample to treating all
elapsed time as motion, not a reconstruction of a wearer's gesture.

## rc.26: distinguish isolated endpoint transients from rotation

The ordinary peak limit stays at 0.05 rad/s. A pending noisy window
cannot vote a second time after intervening drift or a changed pose.
When the endpoint extends an earlier plateau, the disjointness check
uses the actual sample ranges, not the label of the rolling suffix.

Only a peak failure can invoke a second, conservative proof. Require
two adjacent full rests, at least 50 pairs and at least 500 ms on **both**
device clocks each. Freeze their shared boundary, so jitter between a
499 and a 500 ms suffix cannot skip a packet. Keep all signed samples,
including the peaks. The rate calculations use measured packet intervals
shared across a packet, not assumed 100 Hz or host arrival times.
A discontinuity, unmatched sensor packet or unverified aggregate can
never bridge two rests.

Use the worse bound against both the starting and ending gyro means:

* Greatest time-weighted RMS on any 50 ms interval, <= 0.05 rad/s.
* A conservative bound on *any* interior signed angular excursion:
  norm of the component-wise ranges of all prefix integrals, including
  the origin. Limit 0.05 rad/s times 50 ms (about 0.14324 degrees).
  An outward and returning rotation cannot cancel out of this check.
* At most one sample above the original rate per independent rest.
  Across their boundary, two such samples must be >= 500 ms apart.

The validation rate retains all three constraints when the shared
gain is known. A shift in the zero, significant signed drift, a pause
within the active segment or inconsistent orientation still disqualifies
this alternative. It cannot be stacked with the drift recovery path.
All movement samples, the independent third check, the two Stop replies,
quiet-tail verification and explicit profile export remain required.

WristCalibration V1 is the triggering peak. V2 is a recovered local step
only, never a saved profile. V3 rejects excess RMS; V4 excursion; V5
repeated samples or insufficient separation; V6 invalid rest, reference
or drift; V7 geometry or unconfirmed step. On an available current or
paired window, V8/V9/V10 give the RMS in rad/s, excursion bound in
degrees, and maximum count per constituent rest. The operation records
rotation_window, rest_window, or paired_windows. These are throttled
separately so an early sample cannot suppress the paired test. An
individual metric is not the final step verdict. They contain no
axis vectors, timestamps from the sensors, or stored motion samples.
The recorded peaks alone do not identify their physical cause. Replay
uses synthetic signals with equal maxima and different time histories.
