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
three right-angle tilts. The third axis validates the fit; it never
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

## Event-guided calibration in rc.20

The previous wizard attempted to fit at 8.2 s, even when the user had
not moved or had already finished. Several different errors produced the
same text. The 82-batch timing summary alone cannot recover the movement,
an angle, an incorrect edge or an unstable endpoint.

- Keep only one bounded reference window while waiting. Require 50 or more
  samples and a span of at least 500 ms on **both** clocks for each rest.
  Rest still rejects more than 6% acceleration variation. The two outer
  batch means must agree to half the 3-degree reference tolerance.
- Follow actual movement, keeping its onset. During the turn each instant
  estimate is approximate, based on a batch mean. The stable endpoint
  estimate is acos(dot(unit(start), unit(end))). It is NOT the known
  calibration angle. The reference stays 90 degrees with a 3 degree
  tolerance, and the previous 0.3 to 6 s integration window still applies.
  An additional short-impulse check ignores leading/trailing travel below
  3/90 of the net rotation, at the resolution of whole packets; this does
  not modify the samples or window used for the integrated turn.
- Require the original 0.96 gyro net/path ratio with actual batch timing.
  Check intermediate batch means against one plane, allowing for the two
  6-degree edge uncertainties. A reversal larger than two endpoint
  tolerances or conflicting evidence invalidates that attempt. Linear
  acceleration can cause rejection; do not infer a body pose from it.
- Recheck the two training turns before requesting the control. The third
  is never used to fit scale, zero or basis. Only this control can receive
  an explicit same-direction continuation cue: require an independent
  signed gyro direction, a matching plane, rest and sufficient headroom.
  A confirmed overshoot never accepts a correction backwards. Failed
  attempts require a local Retry of the current step. This keeps only
  the previously accepted reference turns and never starts another stream.
- Unlike the old lab option to export a result with an unknown case, this
  wizard requires the three labelled directions to agree before exporting.
  They remain operator labels, not proof of the watch face or strap pose.
  An internally consistent set of mislabelled edges cannot be distinguished
  without an independent external reference.
- Request both Stops after 60 s without a completed step or explicit retry,
  on focus loss or cancellation, on a broken timeline, or on completion.
  No result or Save until two positive replies and a quiet, clean tail.
  No automatic save. No real device, physical motion, driver or network
  output was used in the rc.20 wizard tests.
