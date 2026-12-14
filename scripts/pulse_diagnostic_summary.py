"""Read only Pulse QA evidence. Prints counts and uncertainty, not raw motion."""
import argparse
import collections
import json
import re
import stat
from pathlib import Path

MAX_LINE = 64 * 1024
MAX_SKEW_MS = 2000
SAFE_SESSION = re.compile(r"[0-9]{1,16}-[0-9]{1,10}")
SAFE_RUN = re.compile(r"[a-fA-F0-9]{32}")
MOTION = {"d3_batch", "d3_malformed_batch", "d3_paired", "optical", "preview_estimate",
          "capture_start", "preview_start_denied", "preview_stop", "rust_panic", "page_changed"}

def integer(value):
    if type(value) is int and 0 <= value <= (1 << 64)-1:
        return value
    if isinstance(value, str) and len(value) <= 20 and value.isascii() and value.isdecimal():
        return integer(int(value))
    return None

def clock(row, utc_name, qpc_name):
    utc, qpc = integer(row.get(utc_name)), integer(row.get(qpc_name))
    return None if utc is None or qpc is None else utc - qpc // 1_000_000

def rows(path, cap):
    try:
        info = path.lstat()
        if (not stat.S_ISREG(info.st_mode) or info.st_size > cap
                or getattr(info, "st_file_attributes", 0) & 0x401400):
            yield None
            return
        with path.open("rb") as fh:
            first = True
            while line := fh.readline(MAX_LINE + 1):
                if len(line) > MAX_LINE:
                    yield None
                    return
                try:
                    value = json.loads(line.decode("utf-8-sig" if first else "utf-8"))
                    yield value if isinstance(value, dict) else None
                except (UnicodeError, ValueError, RecursionError):
                    yield None
                first = False
    except FileNotFoundError:
        pass
    except OSError:
        yield None

def summarize(folder):
    sessions, driver = {}, {}
    bad = [0]
    def ensure(key):
        return sessions.setdefault(key, {"events":collections.Counter(), "motion_records":collections.Counter(),
            "clock_offsets_ms":set(), "latest_utc_ms":None, "known_dropped":0,
            "shutdown_seen":False, "panic_seen":False})
    for base, cap in [("pulse.log", 1024*1024), ("vr-replay.jsonl", 32*1024*1024)]:
        for i in [3,2,1,0]:
            path = folder / (f"{base}.{i}" if i else base)
            for row in rows(path, cap):
                if row is None:
                    bad[0] += 1
                    continue
                key = row.get("session")
                if not isinstance(key, str) or not SAFE_SESSION.fullmatch(key):
                    continue
                data = ensure(key)
                offset = clock(row, "logged_utc_ms", "qpc_ns")
                if offset is not None and len(data["clock_offsets_ms"]) < 64:
                    data["clock_offsets_ms"].add(offset)
                stamp = integer(row.get("logged_utc_ms"))
                if stamp is not None:
                    data["latest_utc_ms"] = max(data["latest_utc_ms"] or 0, stamp)
                kind = row.get("kind")
                if isinstance(kind, str) and kind in MOTION:
                    data["motion_records"][kind] += 1
                if kind == "dropped":
                    data["known_dropped"] += integer(row.get("count")) or 0
                sub, op, result = (row.get(k) for k in ("subsystem", "operation", "outcome"))
                if all(isinstance(s, str) and re.fullmatch(r"[a-zA-Z0-9_]{1,48}", s) for s in (sub, op, result)):
                    data["events"][f"{sub}.{op}.{result}"] += 1
                data["panic_seen"] |= bool(kind == "rust_panic" or (sub,op,result) == ("App","Panic","Failed"))
                data["shutdown_seen"] |= (sub,op,result) == ("App","Shutdown","Complete")
    driver_folder = folder / "DriverQA"
    if driver_folder.is_symlink() or getattr(driver_folder.lstat() if driver_folder.exists() else None, "st_file_attributes", 0) & 0x400:
        bad[0] += 1
    else:
        for label in ("previous","current"):
            entries = rows(driver_folder / f"elbow-driver-{label}.jsonl", MAX_LINE)
            header = next(entries, None)
            if not isinstance(header, dict):
                continue
            run = header.get("provider_run")
            if not isinstance(run, str) or not SAFE_RUN.fullmatch(run):
                continue
            driver[run] = {"clock_offset_ms":clock(header,"created_utc_ms","created_qpc_ns"),
                           "event_rows":sum(r is not None for r in entries)}
    for data in sessions.values():
        offsets = sorted(data.pop("clock_offsets_ms"))
        data["moving_wall_clock"] = bool(offsets and offsets[-1] - offsets[0] > MAX_SKEW_MS)
        data["matching_driver_clock_candidates"] = sorted(run for run, d in driver.items()
            if d["clock_offset_ms"] is not None and offsets and not data["moving_wall_clock"]
            and abs(d["clock_offset_ms"] - offsets[0]) <= MAX_SKEW_MS)
    return {"sessions":sessions,"driver_runs":driver,"unreadable_rows":bad[0],
            "vrchat_calibration":"not_observed"}

if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path, help="Local NyadesPulse profile directory")
    args = cli.parse_args()
    print(json.dumps(summarize(args.folder), indent=2, sort_keys=True))

