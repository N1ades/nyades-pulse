# Optical sensitivity check · frozen before first evaluation

Use Zenodo 19632046 (Lee & Lee, DOI 10.5281/zenodo.19632046; CC BY 4.0).
Subjects S04 and S05 only, both arms, Weight_Shift_1 and Squat_Jump_1. No replacements, fitting,
calibration or activity selection after seeing results. Four new subject/take pairs, not rc.28's S02/S03.

Inputs: same head and hand-cluster geometry and optical validity as temporal_qa.prepare.
Use optical belt position only if valid. Wrist sensitivity arm: replace the controller proxy by midpoint
of WRA/WRB only, each finite/nonzero, paired markers > 9 mm apart. Their true separation and location do
not adjust link lengths. These optical landmarks are NOT Valve data and represent an oracle substitution.
No watch, supervised predictor, elbow or shoulder truth is passed to the Rust replay. Parse elbow
epicondyle midpoint and score only after both side processes have returned.

1. Raw cluster, static 31/33 cm controller drawing.
2. Same controller surrogate, independently soft waist-adjusted shoulder (up to 25 mm).
3. Optical wrist substitution, static 31/26 cm teaching arm. Not a measurement of observer anatomy.
4. To isolate endpoint from drawing length, an offline counterfactual using wrist and unchanged controller
   lengths. Never available in the product.

Report coverage, accepted-only median and p95 error in cm, plus pairwise intersections with (1),
count of frames newly reachable and newly unavailable vs (1), and rates >5 cm. Never infer accuracy
from coverage or suppression alone. All methods use the same eligible optical and elbow mask, including
the two wrist markers. Missing estimates count toward coverage and are not imputed. Keep raw records
only in RAM. If a valid read fails, report exact limitation instead of substituting a cohort.
