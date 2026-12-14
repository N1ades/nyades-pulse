"""Audit only association/completeness. Not a SteamVR echo matcher or transform fit."""
from __future__ import annotations

import hashlib
import json
import math
import sys
from pathlib import Path

DOMAIN=b"nyades-optical-geometry-capture/v3\0"
SCHEMA="nyades-private-optical-reference-capture/v3"
PHASE="steamvr_only_geometry_probe"
EXPECTED_ROWS=96


def need(test, why):
    if not test:
        raise ValueError(why)


def qty(s):
    need(type(s) is str and 0 < len(s) <= 20 and s.isascii() and s.isdecimal()
         and s[0] != "0", "not a positive decimal uint64 string")
    n=int(s)
    need(n < 2**64, "out of range")
    return n


def rawhex(s, size):
    need(type(s) is str and len(s) == 2*size and all(c in "0123456789abcdef" for c in s),
         "not canonical lowercase hex")
    d=bytes.fromhex(s)
    need(any(d), "zero identity")
    return d


def pose(p):
    need(type(p) is dict and set(p) == {"position_m", "rotation_xyzw"}, "bad pose shape")
    r,q=p["position_m"],p["rotation_xyzw"]
    need(type(r) is list and type(q) is list and (len(r),len(q)) == (3,4), "bad pose shape")
    need(all(type(v) in (float,int) and math.isfinite(v) for v in r+q), "nonfinite")
    need(math.hypot(*r)<35 and abs(sum(x*x for x in q)-1)<1e-5, "invalid pose domain")


def audit(c):
    need(c.get("schema")==SCHEMA and c.get("phase")==PHASE, "wrong protocol/phase")
    need(c.get("status")=="PhysicalProbeEndedUnpaired"
         and c.get("source")=="real_optical_reference_only"
         and c.get("qualified") is False and c.get("ready_for_game") is False
         and c.get("d3_opened") is False and c.get("calibrate_fbt") is False,
         "unexpected source")
    need(c.get("stop_sent") is True and c.get("withdrawal_observed") is True, "withdrawal not proven")
    need(c.get("applied_means_driver_submitted_not_steamvr_or_game_acknowledged") is True,
         "host submission semantics absent")
    need(c.get("source_hardware_qpc_ns","missing") is None
         and c.get("requested_prediction_s")==0, "source time/prediction cannot be substituted")
    u=qty(c["universe"])
    side=c["side"]
    need(side in ("left","right"), "unknown side")
    exact="NYADES-PULSE-REFERENCE-ACCEPT-"+("L" if side=="left" else "R")
    need(c["virtual_serial"]==exact, "wrong tracker serial")
    run=rawhex(c["capture_run"],16)
    basis=rawhex(c["standing_basis_sha256"],32)
    ref=rawhex(c["physical_reference_sha256"],32)
    rawhex(c["driver_sha256"],32)
    digest=hashlib.sha256(DOMAIN+run+basis+u.to_bytes(8,"little")+bytes([1 if side=="left" else 2])+ref).hexdigest()
    need(digest==c["capture_binding_sha256"], "capture binding differs")
    rows=c.get("local_motion")
    need(c.get("local_motion_included") is True and type(rows) is list
         and len(rows)==c.get("sent")==EXPECTED_ROWS, "missing or trimmed receipts")
    prior_end=last_native=last_source=qpc_origin=qpc_arm=0
    echo_count=0
    for i, row in enumerate(rows,2):
        need(qty(row["sent_sequence"])==i, "sender receipt sequence hole/reordering")
        a,f=row["applied"],row["standalone_read_not_matched"]
        need(qty(a["sequence"])==i and qty(a["universe"])==u
             and a["phase"]==PHASE and a["virtual_serial"]==exact and a["capture_binding_sha256"]==digest,
             "native receipt binding differs")
        origin,arm=qty(a["origin_generation"]),qty(a["arm_generation"])
        qpc_origin=qpc_origin or origin
        qpc_arm=qpc_arm or arm
        need(origin==qpc_origin and arm==qpc_arm, "mixed origins/leases")
        begin,end=qty(f["read_started_qpc_ns"]),qty(f["read_finished_qpc_ns"])
        src,submit=qty(a["read_started_qpc_ns"]),qty(a["submitted_qpc_ns"])
        need(begin==src and prior_end<begin<=end<=submit and last_native<submit
             and 0<=end-begin<=5_000_000 and submit-begin<50_000_000
             and arm<=begin, "bad independent request/return/native bounds")
        if last_source:
            need(begin-last_source<50_000_000,"gap in capture; do not interpolate")
        need(qty(f["universe"])==u and f["source_hardware_qpc_ns"] is None
             and f["requested_prediction_s"]==0 and f["virtual_present"] is True,
             "independent read metadata changed")
        for index in ("physical_reference","same_side_controller","head"):
            pose(f[index])
        pose(a["writer_pose_6dof"])
        if f["virtual_echo"] is not None:
            pose(f["virtual_echo"])
            echo_count+=1
        prior_end,last_native,last_source=end,submit,begin
    need(echo_count==c.get("own_echo_observed_unpaired"),"echo counter inconsistent")
    return {"receipts":len(rows),"independent_echoes":echo_count,"pairs_asserted":0,
            "game_ready":False,"authenticates_edited_json":False,"capture_binding_sha256":digest}


if __name__=="__main__":
    try:
        p=Path(sys.argv[1])
        need(p.stat().st_size<=512_000,"capture exceeds expected local size")
        print(json.dumps(audit(json.loads(p.read_bytes())),sort_keys=True))
    except (ValueError,TypeError,KeyError,AttributeError,OverflowError,IndexError,OSError) as exc:
        print("REFUSED: "+str(exc),file=sys.stderr)
        raise SystemExit(2)
