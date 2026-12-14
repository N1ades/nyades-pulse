"""Offline semantic proof, not data from any hardware."""
from copy import deepcopy
import hashlib
import unittest

from audit_capture import DOMAIN, SCHEMA, PHASE, audit


def capture():
    run=bytes([0xf1]*16)
    basis=bytes([0x42]*32)
    ref=bytes([0x99]*32)
    u=19
    binding=hashlib.sha256(DOMAIN+run+basis+u.to_bytes(8,"little")+b"\x02"+ref).hexdigest()
    side="NYADES-PULSE-REFERENCE-ACCEPT-R"
    pos={"position_m":[-0.15,1.3,-0.5],"rotation_xyzw":[0,0,0,1]}
    rows=[]
    for i in range(96):
        s,t=str(i+2),1_000_000_000+i*23_000_000
        # The virtual echo is intentionally not equal to this submitted pose.
        echo={"position_m":[.1,1.55,-.7],"rotation_xyzw":[0,0,0,1]} if i else None
        rows.append({"sent_sequence":s,
            "applied":{"sequence":s, "read_started_qpc_ns":str(t),"submitted_qpc_ns":str(t+11_000_000),
                "origin_generation":"999999000","arm_generation":"999999000","writer_pose_6dof":pos,
                "capture_binding_sha256":binding,"phase":PHASE,"virtual_serial":side,"universe":str(u)},
            "standalone_read_not_matched":{"read_started_qpc_ns":str(t),"read_finished_qpc_ns":str(t+10_000),
                "universe":str(u),"requested_prediction_s":0.0,"source_hardware_qpc_ns":None,
                "physical_reference":pos,"same_side_controller":pos,"head":pos,"virtual_echo":echo,"virtual_present":True}})
    return {"schema":SCHEMA,"status":"PhysicalProbeEndedUnpaired","source":"real_optical_reference_only",
      "phase":PHASE,"qualified":False,"ready_for_game":False,"calibrate_fbt":False,"d3_opened":False,
      "universe":str(u),"virtual_serial":side,"side":"right","physical_reference_sha256":ref.hex(),
      "capture_binding_sha256":binding,"capture_run":run.hex(),"standing_basis_sha256":basis.hex(),
      "driver_sha256":bytes([5]*32).hex(),"local_motion_included":True,"stop_sent":True,"withdrawal_observed":True,
      "own_echo_observed_unpaired":95,"sent":96,"local_motion":rows,"source_hardware_qpc_ns":None,
      "requested_prediction_s":0.0,"applied_means_driver_submitted_not_steamvr_or_game_acknowledged":True}


class Proof(unittest.TestCase):
    def test_receipts_and_echoes_without_faking_pairs(self):
        r=audit(capture())
        self.assertEqual((r["receipts"],r["independent_echoes"],r["pairs_asserted"]),(96,95,0))
        self.assertFalse(r["game_ready"])
        self.assertFalse(r["authenticates_edited_json"])

    def test_reject(self):
        for path,value in [
            (("local_motion",23,"sent_sequence"),"24"),
            (("local_motion",24,"applied"),{}),
            (("local_motion",12,"applied","virtual_serial"),"NYADES-PULSE-ELBOW-R"),
            (("local_motion",17,"applied","origin_generation"),"1111"),
            (("local_motion",10,"applied","capture_binding_sha256"),"55"*32),
            (("standing_basis_sha256",),"25"*32),
            (("capture_run",),"49"*16),
            (("physical_reference_sha256",),"25"*32),
            (("side",),"left"),
            (("phase",),"true-game"),
            (("source_hardware_qpc_ns",),"1000000111"),
            (("local_motion",3,"standalone_read_not_matched","requested_prediction_s"),0.02),
            (("local_motion",3,"standalone_read_not_matched","read_finished_qpc_ns"),"1000000111"),
            (("local_motion",3,"applied","submitted_qpc_ns"),"2000000111"),
            (("local_motion",3,"standalone_read_not_matched","universe"),"216"),
            (("withdrawal_observed",),False),
        ]:
            with self.subTest(path=path):
                data=deepcopy(capture())
                node=data
                for a in path[:-1]:
                    node=node[a]
                node[path[-1]]=value
                with self.assertRaises((ValueError,KeyError)):
                    audit(data)

    def test_loss_not_fixed_by_dropping_rows(self):
        data=capture()
        del data["local_motion"][36]
        data["sent"]=len(data["local_motion"])
        with self.assertRaises(ValueError):
            audit(data)


if __name__=="__main__":
    unittest.main(verbosity=2)
