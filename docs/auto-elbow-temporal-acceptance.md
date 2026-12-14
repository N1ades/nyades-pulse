# rc.28 Auto Elbow: acceptance frozen before replay

Base 0a086bc9e3faad1c21e66ceb385b5fb4a86763a1. Release rc.27 immutable.
Only opt-in foreground Auto Elbow test path. No product installs, VR startup,
driver registration, settings persistence, or radio in the tests.

1. Keep exact optical-only baseline. Optional independently observed waist
   position may bias shoulder estimates by <= 2.5 cm, 20% initial weight;
   stale/wrong-epoch/missing/invalid waist does not perturb the baseline.
   Never change limb lengths or treat the head-waist line as a rigid torso.
   No guessed tracker-role input in the active app: missing waist is visible.
2. Keep the existing authenticated paired ACC/GYRO pull and the existing
   checks for gravity, qualifying ordinary motions and full-circle unknown
   wrist-axis search. No yaw, raw gain, magnetometer or position integration.
   Stage the new temporal model **after** those checks. On any malformed
   stream/gap/source change, clear its watch evidence/current tracks.
3. Maintain at most 8 separated ranked motion hypotheses over bounded
   support across shoulder variants. Ranking/continuity never qualifies a
   branch; geometry independent of branch history determines the whole
   support envelope. If the evidence is conflicting/uninformative or
   stale, show exact no-watch fallback, not an old constrained point.
   Keep both mirrors unless actual support shows a small 3D set. A narrow
   position does not establish upper-arm roll or a certifiably tracked pose.
4. Approval gate: any pose producer returns no publishable tracker pose in
   this rc. No transport/device activation; off by construction. A future
   release can only consider a stage after independent acceptable coverage
   and risk, world-frame/units calibration, real timestamp proof, and a
   consumer that expires/withdraws output. A dashboard variant is read-only
   diagnosis; selecting it cannot loosen the gate.
5. Before real-data measurements: require synthetic coverage of exact
   baseline, useful soft waist/maximum bound, wrong epoch/no waist,
   two observationally indistinguishable elbows, old/duplicate/gapped watch
   stream, stale/reset, overconfident prior, independent cue conflicts, and
   optional variant separation with finite serialized output. Native hidden
   fake Windows UI follows the actual Watch → Accelerometer → Auto Elbow
   click/authorize/start/stop gates; no real providers.
6. Held-out comparison preregistered: Lee & Lee Zenodo v19632046,
   Weight_Shift_1 and Squat_Jump_1, first two subjects >=S02 with both
   channels zero dropout in both trials according to authenticated metadata:
   S02 and S03. Keep independent hand/head/waist optical inputs, actual
   Acc/Gyr only from RFA/LFA, true elbow/shoulder only in scorer. Use all
   eligible optical/GT frames, preserve native published 100Hz/resample,
   no per-trial alignment, no user T-pose or fitted arm lengths.
   Compare exact optical rc.27, equivalent new optical/soft waist with D3
   off, and hybrid at matched frames; report eligibility/coverage, median/
   p95 E position and upper-arm-axis direction when defined, false "identified"
   >5cm and ages/unknown. Count no positives/denominator rather than treating
   absence as perfect. Consider any added signal unproven unless median and
   p95 improve on each held-out subject at comparable rate (within 5
   percentage points), no unsupported native/timed frame, and no "identified"
   >5cm. If evidence is weak leave publish off and report negative exactly.
7. Only isolated candidate source/EXE and fixture results. Read back tree,
   executable hash/size, report non-claims. No installation or release.
