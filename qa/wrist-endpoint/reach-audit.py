"""Read-only decomposition of rc.30's predeclared 31/33 wrist control.
No marker downloads or model fitting. The masks in optical-coverage.json were
previously checked against the exact predictions in optical-results.json.
"""
from pathlib import Path
from hashlib import sha256
import json

root = Path(__file__).resolve().parent


def frozen(name, digest):
    data = (root / name).read_bytes()
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"not the frozen file: {name}")
    return json.loads(data)


scores = frozen("optical-results.json", "d61d0e827d9f8cde17550e74ccc13ce3ce8cc6a852dfc881c68944bbe0b03875")
masks = frozen("optical-coverage.json", "ef3a83df9db2be05a4bbc937d942df19b28751f4233b37b0706cbe310b99e1ff")
assert scores["runner"] == masks["runner"] and masks["matched_masks"]


def report(label, metrics, cover):
    w = metrics["wrist_oracle_31_26"]
    c = metrics["wrist_control_31_33"]
    assert c["accepted"] == c["all_cm"]["gt5"]
    assert metrics["eligible"] == cover["eligible"]
    # The upper arm and wrist are identical. Reach intervals are nested
    # ([5,57] within [2,64] cm), the transverse guard and shoulder are
    # unchanged. All W-accepted poses are C-eligible. No other guards
    # or too-short cases fired on this optical mask.
    assert set(cover["wrist"]) <= {"accepted", "undefined_bend", "beyond_model_reach"}
    pairs = cover["pairs"]
    beyond = pairs["beyond_model_reach / beyond_model_reach"]
    assert pairs.get("undefined_bend / beyond_model_reach", 0) == 0
    assert w["accepted"] == cover["wrist"]["accepted"]
    assert w["common"] == pairs["accepted / accepted"]
    # Both 'gained' fields already exclude all raw-accepted frames.
    new = c["gained"] - w["gained"]
    raw_available = c["common"] - w["common"]
    assert raw_available == pairs.get("accepted / beyond_model_reach", 0)
    assert c["accepted"] - w["accepted"] == new + raw_available
    assert 0 <= new <= beyond
    print(f"{label}: {(new / beyond):.2%} ({new}/{beyond}); still withheld {beyond-new}; "
          f"new when raw available {raw_available}; all control errors > 5 cm")
    return beyond, new, raw_available


trials = [report(name, entry["metrics"], masks["trials"][name])
          for name, entry in scores["trials"].items()]
total = report("aggregate", scores["aggregate"], masks["aggregate"])
assert tuple(map(sum, zip(*trials))) == total == (38075, 22183, 324)
