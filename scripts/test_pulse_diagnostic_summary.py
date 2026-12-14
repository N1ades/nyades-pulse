import json
import tempfile
import unittest
from pathlib import Path
from pulse_diagnostic_summary import summarize

BOOT_UTC = 1_800_000_000_000
A, B = "a" * 32, "b" * 32
S1, S2 = "1800000010-1", "1800000020-2"


def app(session, t_ms, **record):
    return {"session": session, "qpc_ns": str(t_ms * 1_000_000),
            "logged_utc_ms": BOOT_UTC + t_ms, **record}


def driver(run, start_ms, end_ms, *, offset=BOOT_UTC, reason="waiting_role",
           side="left", kept=2, omitted=0):
    return [
        {"schema": "nyades-elbow-trace/v1", "protocol": 1, "clock": "qpc_ns",
         "provider_run": run, "created_utc_ms": offset + start_ms,
         "created_qpc_ns": str(start_ms * 1_000_000), "enabled": True,
         "kept": kept, "startup": 1, "dropped": "0", "omitted": omitted},
        {"event": "driver_init", "reason": "none", "side": "none", "repeat": 1,
         "startup": True, "qpc_ns": str(start_ms * 1_000_000)},
        {"event": "state_changed", "reason": reason, "side": side, "repeat": 2,
         "startup": False, "qpc_ns": str(end_ms * 1_000_000)},
    ]


class Evidence(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        (self.folder / "DriverQA").mkdir()

    def records(self, name, rows, end=b""):
        (self.folder / name).write_bytes(
            b"".join((json.dumps(row) + "\n").encode() for row in rows) + end)

    def test_partial_tail_reboot_and_no_consumer_claim(self):
        self.records("pulse.log", [
            app(S1, 12000, subsystem="App", operation="Startup", outcome="Started"),
            {"session": S1, "kind": "dropped", "count": 3},
        ], b'{"broken"')
        self.records("vr-replay.jsonl", [
            app(S1, 14000, kind="d3_batch", samples=[[88, 99, 100]]),
        ])
        self.records("DriverQA/elbow-driver-current.jsonl", driver(A, 13000, 15000))
        self.records("DriverQA/elbow-driver-previous.jsonl",
                     driver(B, 13000, 17000, offset=BOOT_UTC - 500000))
        data = summarize(self.folder)
        self.assertEqual(data["unreadable_rows"], 1)
        session = data["sessions"][S1]
        self.assertEqual(session["known_dropped"], 3)
        self.assertFalse(session["shutdown_seen"])
        self.assertEqual(session["matching_driver_clock_candidates"], [A])
        self.assertEqual(session["motion_records"], {"d3_batch": 1})
        self.assertEqual(data["vrchat_calibration"], "not_observed")
        self.assertNotIn("samples", str(data))

    def test_same_boot_but_disjoint_runs_do_not_associate(self):
        self.records("pulse.log", [app(S1, 12000), app(S1, 18000),
                                  app(S2, 41000), app(S2, 45000)])
        self.records("DriverQA/elbow-driver-previous.jsonl", driver(A, 11000, 19000))
        self.records("DriverQA/elbow-driver-current.jsonl", driver(B, 40000, 46000))
        data = summarize(self.folder)
        self.assertEqual(data["sessions"][S1]["matching_driver_clock_candidates"], [A])
        self.assertEqual(data["sessions"][S2]["matching_driver_clock_candidates"], [B])
        self.assertEqual(data["sessions"][S1]["clock_compatible_driver_runs"], [A, B])
        self.assertEqual(data["sessions"][S2]["clock_compatible_driver_runs"], [A, B])
        self.assertEqual(data["driver_correlation"], "observed_windows_only_not_a_connection")

    def test_same_clock_with_no_observed_overlap_is_not_a_match(self):
        self.records("pulse.log", [app(S1, 10100), app(S1, 10200)])
        self.records("DriverQA/elbow-driver-current.jsonl", driver(A, 10300, 10400))
        data = summarize(self.folder)["sessions"][S1]
        self.assertEqual(data["matching_driver_clock_candidates"], [])
        self.assertEqual(data["clock_compatible_driver_runs"], [A])

    def test_missing_clock_or_wall_discontinuity_never_proves_overlap(self):
        self.records("pulse.log", [app(S1, 12000), app(S1, 14000,
                          logged_utc_ms=BOOT_UTC + 14000 + 10000),
                          app(S2, 16000, qpc_ns="0"), app(S2, 17000, qpc_ns=None)])
        self.records("DriverQA/elbow-driver-current.jsonl", driver(A, 11000, 18000))
        s = summarize(self.folder)["sessions"]
        self.assertTrue(s[S1]["moving_wall_clock"])
        self.assertEqual(s[S1]["matching_driver_clock_candidates"], [])
        self.assertEqual(s[S2]["matching_driver_clock_candidates"], [])

    def test_reason_counts_use_allowlists_and_omit_raw(self):
        self.records("vr-replay.jsonl", [
            app(S1, 12000, kind="preview_start_denied", cause="NoWatch", left=False,
                private="NOT_FOR_EXPORT_PRIVATE_LABEL"),
            app(S1, 12100, kind="preview_stop", cause="foreground_lost", left=True),
            app(S1, 12200, kind="preview_stop", cause="NOT_FOR_EXPORT_UNKNOWN_CAUSE"),
            app(S1, 12250, kind="preview_stop", cause={"nested_raw": "NOT_FOR_EXPORT"}),
            app(S1, 12500, kind="d3_batch", xyz=[[12901, 2190, -3000]]),
        ])
        native = driver(A, 11000, 15000)
        native[2]["payload"] = "NOT_FOR_EXPORT"
        self.records("DriverQA/elbow-driver-current.jsonl", native)
        data = summarize(self.folder)
        evidence = data["sessions"][S1]
        self.assertEqual(evidence["preview_start_denied_causes"], {"NoWatch.right": 1})
        self.assertEqual(evidence["preview_stop_causes"], {"foreground_lost.left": 1})
        self.assertEqual(evidence["motion_records"]["preview_stop"], 3)
        self.assertEqual(data["driver_runs"][A]["reasons"],
                         {"driver_init.none.none": 1, "state_changed.waiting_role.left": 2})
        self.assertNotIn("NOT_FOR_EXPORT", str(data))
        self.assertNotIn("12901", str(data))

    def test_invalid_driver_count_or_nonnewlined_snapshot_is_not_evidence(self):
        self.records("pulse.log", [app(S1, 12000), app(S1, 14000)])
        self.records("DriverQA/elbow-driver-previous.jsonl", driver(A, 11000, 15000, kept=9))
        # This last JSON object is complete as JSON but is missing the required JSONL terminator.
        native = driver(B, 11000, 15000)
        self.records("DriverQA/elbow-driver-current.jsonl", native[:-1],
                     json.dumps(native[-1]).encode())
        data = summarize(self.folder)
        self.assertEqual(data["unreadable_rows"], 2)
        self.assertEqual(data["driver_runs"], {})
        self.assertEqual(data["sessions"][S1]["matching_driver_clock_candidates"], [])

    def test_driver_unknown_reason_is_count_only(self):
        self.records("DriverQA/elbow-driver-current.jsonl",
                     driver(A, 11000, 15000, reason="NOT_FOR_EXPORT"))
        data = summarize(self.folder)
        self.assertEqual(data["driver_runs"][A]["event_rows"], 2)
        self.assertEqual(data["driver_runs"][A]["reasons"], {"driver_init.none.none": 1})
        self.assertEqual(data["driver_runs"][A]["unknown_reason_rows"], 1)
        self.assertNotIn("NOT_FOR_EXPORT", str(data))

    def test_clipped_snapshot_accepted_if_kept_count_agrees(self):
        self.records("DriverQA/elbow-driver-current.jsonl",
                     driver(A, 11000, 15000, omitted=40))
        data = summarize(self.folder)
        self.assertEqual(data["driver_runs"][A]["event_rows"], 2)
        self.assertEqual(data["driver_runs"][A]["omitted_rows"], 40)
        self.assertEqual(data["unreadable_rows"], 0)


if __name__ == "__main__":
    unittest.main()
