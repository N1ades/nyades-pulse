# Optional approximation — offline study only

Base: d1152fc. The frozen QA app and driver packages are unchanged. This branch
deliberately does not select the approximation in the GUI or publisher; its
separate typed API is Approximation::observe. Its result has a midpoint and a
model-support diameter (not accuracy or an empirical confidence interval).

Synthetic right-side sweep: 15 lateral x 31 depth x 3 terminal watch gravity
directions, covering 1,395 complete 49-batch traces. Same optical pose between
watch variants; paired samples use 10 rows and 101.5 ms batch cadence. The
instrumented estimator really takes them through Tracker::ingest and advance.
These are not real motions sampled from a user population.

| Terminal reason (first applicable) | Count |
|---|---:|
| Unreachable in drawing model | 57 |
| Singular prior | 0 |
| No eligible fresh tilt cue | 21 |
| Cue/range conflict | 0 |
| Insufficient exclusion compared with grip model scale | 42 |
| Mirrored/broad feasible support | 1,272 |
| Existing bounded output | 3 |

The optional approximation produced 322 terminal candidates. Largest controlled
same-optical A/B separation: 6.828 mm. Selected terminal cases then moved the
hand ~0.23 m/s at 12 ms frame spacing over an additional 96 ms before the next
IMU packet. Here bounded alone emitted 24 / 2,576, approximation emitted
2,576 / 2,576 and largest consecutive midpoint step was 3.690 mm. This motion
test is conditioned on a known usable starting estimate; it cannot measure
session acquisition, acceleration tolerance, or live availability. All 1,395
cases withdrew beyond 201 ms of D3 loss.

Method: choose the point nearest a continuous prior on a valid representative
arc, with a small pull toward the fresh D3 interval center and a proper mirrored
projection; preserve the analytic modeled link lengths. Limit elbow displacement
from the optical heuristic to 12 cm, reject temporal jumps, invalid basis, stale
or conflicting inputs. Output remains approximate; support shape is broad and
has no interpretation as anatomical certainty. No learned adjustment, exact
wrist assertion, hinge-roll claim, runtime or authorization change.

Windows: `rustc --edition 2024 --test qa/wrist/coverage_harness.rs -o target/coverage-harness.exe`
then `target\coverage-harness.exe --nocapture`. The harness compiles the actual
estimator and approximation code with inert optical/IMU data shapes.

