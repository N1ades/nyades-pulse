"""Read local Pulse diagnostic evidence. Prints reason counts, not raw motion."""
import argparse
import collections
import json
import re
import stat
from pathlib import Path

MAX_LINE = 64 * 1024
MAX_SKEW_MS = 2000
DRIVER_CAP = 32768
DRIVER_BOOT_ROWS = 16
DRIVER_ROWS = 128 + DRIVER_BOOT_ROWS
SAFE_SESSION = re.compile(r"[0-9]{1,16}-[0-9]{1,10}")
SAFE_RUN = re.compile(r"[a-fA-F0-9]{32}")
MOTION = {"d3_batch", "d3_malformed_batch", "d3_paired", "optical", "preview_estimate",
          "capture_start", "preview_start_denied", "preview_stop", "rust_panic", "page_changed"}
PREVIEW_CAUSES = {
    "preview_start_denied": {"NoSide", "Busy", "NoWaist", "NoWatch", "SensorsUnavailable"},
    "preview_stop": {"foreground_lost", "watch_closing", "watch_link_changed",
                     "variant_changed", "watch_unavailable", "watch_stream_changed",
                     "watch_stopped", "start_not_confirmed", "watch_stale", "estimator_input_changed",
                     "preview_changed", "watch_busy", "user_stop", "preview_closed",
                     "steamvr_off", "runtime_missing", "runtime_starting", "head_missing",
                     "hand_missing", "optical_stale", "origin_or_runtime_changed", "optical_failed",
                     "unspecified"},
}
DRIVER_EVENTS = {
    "factory", "driver_init", "register", "activate", "deactivate", "cleanup", "state_changed",
    "origin_change", "role_change", "standby", "wake", "pose_accepted", "pose_rejected",
    "pose_withdrawn", "pipe",
}
DRIVER_REASONS = {
    "none", "disabled", "waiting_role", "waiting_source", "unqualified", "awaiting_start",
    "waiting_pose", "valid", "lost", "host_rejected", "no_clock", "lease", "time",
    "orientation", "envelope", "jump", "sequence", "reference", "client_verified",
    "peer_rejected", "invalid_signature_or_frame", "auth_challenge", "signed_diagnostic",
    "parsed_stop", "disconnected", "policy_missing", "event_overflow", "callback",
    "origin_reset", "fixed_role_changed", "paused", "ambiguous", "diagnostic_only", "stale",
    "wrong_interface", "init_failed",
}
DRIVER_SIDES = {"none", "left", "right"}


def integer(value):
    if type(value) is int and 0 <= value <= (1 << 64)-1:
        return value
    if isinstance(value, str) and len(value) <= 20 and value.isascii() and value.isdecimal():
        return integer(int(value))
    return None


def clock(row, utc_name, qpc_name):
    utc, qpc = integer(row.get(utc_name)), integer(row.get(qpc_name))
    return (utc - qpc // 1_000_000) if utc and qpc else None


def rows(path, cap, complete=False):
    try:
        info = path.lstat()
        if (not stat.S_ISREG(info.st_mode) or info.st_size > cap
                or getattr(info, "st_file_attributes", 0) & 0x401400):
            yield None
            return
        with path.open("rb") as fh:
            read = 0
            while line := fh.readline(MAX_LINE + 1):
                encoding = "utf-8-sig" if read == 0 else "utf-8"
                read += len(line)
                if len(line) > MAX_LINE or read > cap:
                    yield None
                    return
                if complete and not line.endswith(b"\n"):
                    yield None
                    return
                try:
                    value = json.loads(line.decode(encoding))
                    yield value if isinstance(value, dict) else None
                except (UnicodeError, ValueError, RecursionError):
                    yield None
    except FileNotFoundError:
        pass
    except OSError:
        yield None


def directory_available(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return None
    except OSError:
        return False
    return stat.S_ISDIR(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x401400


def driver_snapshot(entries):
    """Validate a whole driver snapshot before using its run/time metadata."""
    header, *events = entries
    if (header is None or any(row is None for row in events)
            or header.get("schema") != "nyades-elbow-trace/v1"
            or integer(header.get("protocol")) != 1 or header.get("clock") != "qpc_ns"
            or header.get("enabled") is not True):
        return None
    run = header.get("provider_run")
    kept = integer(header.get("kept"))
    startup = integer(header.get("startup"))
    omitted = integer(header.get("omitted"))
    dropped = integer(header.get("dropped"))
    if (not isinstance(run, str) or not SAFE_RUN.fullmatch(run) or kept != len(events)
            or startup is None or startup > min(kept, DRIVER_BOOT_ROWS)
            or omitted is None or kept + omitted > DRIVER_ROWS or dropped is None):
        return None
    first = integer(header.get("created_qpc_ns")) or None
    last = first
    reasons = collections.Counter()
    unrecognized = 0
    for i, row in enumerate(events):
        tick = integer(row.get("qpc_ns"))
        repeat = integer(row.get("repeat"))
        if row.get("startup") is not (i < startup) or tick is None or not repeat or repeat > 0xffffffff:
            return None
        if tick:
            if first is not None and tick < first:
                return None
            last = max(last or 0, tick)
        event, reason, side = (row.get(k) for k in ("event", "reason", "side"))
        if (isinstance(event, str) and event in DRIVER_EVENTS
                and isinstance(reason, str) and reason in DRIVER_REASONS
                and isinstance(side, str) and side in DRIVER_SIDES):
            reasons[f"{event}.{reason}.{side}"] += repeat
        else:
            unrecognized += 1
    return run.lower(), {
        "clock_offset_ms": clock(header, "created_utc_ms", "created_qpc_ns"),
        "event_rows": kept,
        "omitted_rows": omitted,
        "dropped_rows": dropped,
        "reasons": reasons,
        "unknown_reason_rows": unrecognized,
    }, (first, last)


def summarize(folder):
    sessions, driver, observed = {}, {}, {}
    bad = 0

    def ensure(key):
        return sessions.setdefault(key, {
            "events": collections.Counter(), "motion_records": collections.Counter(),
            "preview_start_denied_causes": collections.Counter(), "preview_stop_causes": collections.Counter(),
            "offset_min": None, "offset_max": None, "qpc_min": None, "qpc_max": None,
            "latest_utc_ms": None, "known_dropped": 0, "shutdown_seen": False, "panic_seen": False,
        })

    for base, cap in [("pulse.log", 1024*1024), ("vr-replay.jsonl", 32*1024*1024)]:
        for i in [3, 2, 1, 0]:
            path = folder / (f"{base}.{i}" if i else base)
            for row in rows(path, cap):
                if row is None:
                    bad += 1
                    continue
                key = row.get("session")
                if not isinstance(key, str) or not SAFE_SESSION.fullmatch(key):
                    continue
                data = ensure(key)
                offset = clock(row, "logged_utc_ms", "qpc_ns")
                if offset is not None:
                    tick = integer(row["qpc_ns"])
                    for name, val, op in (("offset_min", offset, min), ("offset_max", offset, max),
                                          ("qpc_min", tick, min), ("qpc_max", tick, max)):
                        cur = data[name]
                        data[name] = val if cur is None else op(cur, val)
                stamp = integer(row.get("logged_utc_ms"))
                if stamp is not None:
                    data["latest_utc_ms"] = max(data["latest_utc_ms"] or 0, stamp)
                kind = row.get("kind")
                if isinstance(kind, str) and kind in MOTION:
                    data["motion_records"][kind] += 1
                    cause = row.get("cause")
                    if kind in PREVIEW_CAUSES and isinstance(cause, str) and cause in PREVIEW_CAUSES[kind]:
                        left = row.get("left")
                        side = "left" if left is True else "right" if left is False else "none"
                        data[f"{kind}_causes"][f"{cause}.{side}"] += 1
                if kind == "dropped":
                    data["known_dropped"] += integer(row.get("count")) or 0
                sub, op, result = (row.get(k) for k in ("subsystem", "operation", "outcome"))
                if all(isinstance(s, str) and re.fullmatch(r"[a-zA-Z0-9_]{1,48}", s) for s in (sub, op, result)):
                    data["events"][f"{sub}.{op}.{result}"] += 1
                data["panic_seen"] |= bool(kind == "rust_panic" or (sub, op, result) == ("App", "Panic", "Failed"))
                data["shutdown_seen"] |= (sub, op, result) == ("App", "Shutdown", "Complete")

    driver_folder = folder / "DriverQA"
    available = directory_available(driver_folder)
    if available is False:
        bad += 1
    if available:
        for label in ("previous", "current"):
            entries = list(rows(driver_folder / f"elbow-driver-{label}.jsonl", DRIVER_CAP, complete=True))
            if not entries:
                continue
            snapshot = driver_snapshot(entries)
            if snapshot is None:
                bad += 1
                continue
            run, diag, bounds = snapshot
            driver[run], observed[run] = diag, bounds

    for data in sessions.values():
        lo, hi = data.pop("offset_min"), data.pop("offset_max")
        first, last = data.pop("qpc_min"), data.pop("qpc_max")
        data["moving_wall_clock"] = lo is not None and hi - lo > MAX_SKEW_MS
        clock_compatible = sorted(run for run, d in driver.items()
            if d["clock_offset_ms"] is not None and lo is not None and not data["moving_wall_clock"]
            and max(abs(d["clock_offset_ms"] - lo), abs(d["clock_offset_ms"] - hi)) <= MAX_SKEW_MS)
        data["clock_compatible_driver_runs"] = clock_compatible
        data["matching_driver_clock_candidates"] = [
            run for run in clock_compatible if first is not None and observed[run][0] is not None
            and first <= observed[run][1] and observed[run][0] <= last]
    return {"sessions": sessions, "driver_runs": driver, "unreadable_rows": bad,
            "driver_correlation": "observed_windows_only_not_a_connection",
            "vrchat_calibration": "not_observed"}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path, help="Local NyadesPulse profile directory")
    args = cli.parse_args()
    print(json.dumps(summarize(args.folder), indent=2, sort_keys=True))
