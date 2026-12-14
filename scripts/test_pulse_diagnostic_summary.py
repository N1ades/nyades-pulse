import tempfile
import unittest
from pathlib import Path
from pulse_diagnostic_summary import summarize

class Evidence(unittest.TestCase):
    def test_partial_tail_reboot_and_no_consumer_claim(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            (folder / "DriverQA").mkdir()
            (folder / "pulse.log").write_text(
                '{"session":"100000-4","subsystem":"App","operation":"Startup","outcome":"Started","qpc_ns":"12000000000","logged_utc_ms":100000}\n'
                '{"session":"100000-4","kind":"dropped","count":3}\n'
                '{"broken"', encoding="utf-8")
            (folder / "vr-replay.jsonl").write_text(
                '{"session":"100000-4","kind":"d3_batch","qpc_ns":"12000000000","logged_utc_ms":100000,"samples":[[88,99,100]]}\n',
                encoding="utf-8")
            for name, run, utc in [("current","a"*32,101000),("previous","b"*32,500000)]:
                (folder / "DriverQA" / f"elbow-driver-{name}.jsonl").write_text(
                    '{"schema":"nyades-elbow-trace/v1","provider_run":"'+run+'","created_utc_ms":'+str(utc)+',"created_qpc_ns":"13000000000"}\n', encoding="utf-8")
            data = summarize(folder)
            self.assertEqual(data["unreadable_rows"], 1)
            session = data["sessions"]["100000-4"]
            self.assertEqual(session["known_dropped"], 3)
            self.assertFalse(session["shutdown_seen"])
            self.assertEqual(session["matching_driver_clock_candidates"], ["a"*32])
            self.assertEqual(session["motion_records"], {"d3_batch": 1})
            self.assertEqual(data["vrchat_calibration"], "not_observed")
            self.assertNotIn("samples", str(data))

