# Optical sensitivity and attribution | rc.30

Decision: no enablement of an automatic skeletal wrist in the live diagnostic. A fixed synthetic landmark removes an isolated offset error. Even an oracle wrist does not establish a general improvement on the reference data. This is a result about the present geometry and these data, not a result about Valve, Huawei or the wearer's equipment.

## Attribution and method

Lee & Lee, [Zenodo 19632046](https://doi.org/10.5281/zenodo.19632046), CC BY 4.0. Derived aggregate errors and masks only. Public optical marker data from two new subjects, both arms, four recordings. Not recordings from a headset, SteamVR, D3 or any user of this program. Adjacent frames are correlated; 56,310 is not a count of independent people or trials.

[Plan fixed before evaluation](optical-protocol.md), SHA256 46539B6191C5447C7A5248FF219A39C351DE00A5246901358BA921988115E89D. [Scores](optical-results.json) SHA256 D61D0E827D9F8CDE17550E74CCC13CE3CE8CC6A852DFC881C68944BBE0B03875. [Attrition audit](optical-coverage.json) SHA256 EF3A83DF9DB2BE05A4BBC937D942DF19B28751F4233B37B0706CBE310B99E1FF matched both masks for every arm frame against the original unchanged binary and verified all four recording hashes. No parameters changed after seeing the results.

Predict the elbow independently using the optical hand cluster and a 31/33 cm drawing, or the midpoint of two wrist markers and a 31/26 cm teaching arm. Neither drawing is fitted to the subjects. Both share the same shoulder rule. Elbow markers are read only for scoring after prediction. Units below: 3D error in centimetres, restricted to frames on which both estimates exist.

| Take | Eligible | Both | Raw median | Wrist median | Raw p95 | Wrist p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| S04 Weight Shift 1 | 14,084 | 2,567 | 22.77 | 21.47 | 37.53 | 34.36 |
| S04 Squat Jump 1 | 14,036 | 7,895 | 4.02 | 5.57 | 32.86 | 29.23 |
| S05 Weight Shift 1 | 14,114 | 209 | 34.05 | 24.78 | 42.78 | 30.44 |
| S05 Squat Jump 1 | 14,076 | 4,447 | 10.30 | 10.95 | 28.43 | 22.97 |
| Pooled by arm frame | 56,310 | 15,118 | 7.67 | 8.22 | 33.81 | 29.92 |

The common subset is only 26.85%. Error over 5 cm among common frames increased from 9,340/15,118 (61.78%) to 11,069/15,118 (73.22%). Both jumps worsened in median error, both weight shifts improved, all four p95s improved. S05 Weight Shift had only 209 paired observations. This is not a robust all-motion improvement. Marginal coverage was 16,037/56,310 raw (28.48%) and 16,850/56,310 wrist (29.92%). There were 919 raw-only, 1,732 wrist-only, 38,541 neither. Of the latter, 38,075 exceeded both drawings' reach, 387 had two ambiguous bend directions, and 79 exceeded raw reach with ambiguous wrist direction. The remaining frames did not have synthetic zero errors: they had no estimate. Unreachable relative to this particular shoulder model does not mean impossible for the human.

The soft waist variant produced a point on 13,549 frames (24.06%), gaining 66 and losing 2,554 vs raw. In the 13,483 paired frames median fell 6.79→6.59, p95 34.54→32.46 and error >5 cm 58.53%→57.07%. Retain as a separate model, not an automatic correction. The wrist-with-controller-lengths counterfactual gave 69.89% coverage but every accepted estimate missed by >5 cm: 39,357/39,357. Increasing coverage alone would have selected a bad model.

## Reproduction in a fresh QA copy

~~~powershell
New-Item -ItemType Directory -Force target\wrist-qa | Out-Null
rustc --edition 2024 -O qa\wrist-endpoint\optical.rs -o target\wrist-qa\optical.exe
$runner=(Resolve-Path target\wrist-qa\optical.exe).Path
python -B qa\wrist-endpoint\optical.py $runner (Get-FileHash $runner).Hash
~~~

This scoring command downloads the four named public members in RAM and **regenerates** optical-results.json. Do not overwrite the frozen file in an audit. Compiler/build paths can change the binary hash. The subsequent audit deliberately requires the original pinned results and runner, not a replacement binary. In the original QA workspace only, run `python -B qa/wrist-endpoint/explain_coverage.py target/wrist-qa/optical.exe`. No raw marker data or local watch records are retained.

## Skeletal seam is inactive unless explicitly injected

Reference: [Valve OpenVR 2.18.4 header](https://github.com/ValveSoftware/openvr/blob/v2.18.4/headers/openvr.h), [placing the skeleton](https://github.com/ValveSoftware/openvr/wiki/SteamVR-Skeletal-Input/8731e0b8e802372994ac5378f336964ec9c9e3a1#placing-the-skeleton-in-the-world), [hand structure](https://github.com/ValveSoftware/openvr/wiki/Hand-Skeleton). The mock runs the real action call sequence with the skeletal action's own world pose and wrist bone 1 in model space. No second root transform, controller-based offset or guessed skeleton. The optional checked actions.json has no bindings; it is not installed or registered. Partial and Full are accepted only in the injected preview. Estimated, unknown, mismatched origins, swapped controllers, stale acquisition and malformed matrices withdraw that branch. OpenVR action acquisition time is not the physical exposure time. The 480-byte V1 transport never carries a skeletal landmark. No output pose is published.
