"""Summarize existing CityFps / PresentMon v1 CSV files. No live capture."""
import argparse
import csv
import json
import math
from pathlib import Path


def intervals(samples):
    values = sorted(samples)
    n = len(values)
    slow = values[-math.ceil(n / 100):]
    return {
        "samples": n,
        "duration_s": round(math.fsum(values) / 1000, 6),
        "mean_ms": round(math.fsum(values) / n, 4),
        "over_16_67ms": sum(ms > 1000 / 60 for ms in values),
        "mean_fps": round(1000 * n / math.fsum(values), 2),
        "slowest_1pct_fps": round(1000 * len(slow) / math.fsum(slow), 2) if n >= 100 else None,
        "p95_ms": values[math.ceil(.95 * n) - 1],
        "p99_ms": values[math.ceil(.99 * n) - 1],
        "over_33_33ms": sum(ms > 1000 / 30 for ms in values),
        "over_50ms": sum(ms > 50 for ms in values),
    }


def analyze(lines, start=0, end=math.inf):
    reader = csv.DictReader(lines)
    reader.fieldnames = [s.strip().lower() for s in reader.fieldnames or []]
    required = {"application", "processid", "swapchainaddress", "timeinseconds", "msbetweenpresents"}
    if not required.issubset(reader.fieldnames):
        raise ValueError("Expected a PresentMon v1 CSV with presentation timestamps")
    streams = {}
    for row in reader:
        app = (row["application"] or "").replace("\\", "/").split("/")[-1].lower()
        if app not in ("simcity.exe", "simcity64.exe"):
            continue
        key = (app, row["processid"], row["swapchainaddress"])
        if not all(key):
            raise ValueError(f"Missing stream identity at line {reader.line_num}")
        t = float(row["timeinseconds"])
        if not math.isfinite(t):
            raise ValueError(f"Invalid timestamp at line {reader.line_num}")
        if not start <= t < end:
            continue
        stream = streams.setdefault(key, {"present": [], "display": [], "last": None, "dropped": 0})
        # The first delta spans the boundary of the selected scene.
        if stream["last"] is None:
            stream["last"] = t
            continue
        if t <= stream["last"]:
            raise ValueError(f"Non-increasing time at line {reader.line_num}")
        stream["last"] = t
        ms = float(row["msbetweenpresents"])
        if not math.isfinite(ms) or ms <= 0:
            raise ValueError(f"Invalid present interval at line {reader.line_num}")
        stream["present"].append(ms)
        if row.get("dropped") == "1":
            stream["dropped"] += 1
            continue
        value = row.get("msbetweendisplaychange")
        if value not in (None, "", "NA", "N/A"):
            display_ms = float(value)
            if math.isfinite(display_ms) and display_ms > 0 and t - display_ms / 1000 >= start:
                stream["display"].append(display_ms)
    result = []
    for (app, pid, chain), stream in streams.items():
        if not stream["present"]:
            continue
        result.append({
            "application": app, "pid": pid, "swapchain": chain,
            "present": intervals(stream["present"]),
            "display": intervals(stream["display"]) if stream["display"] else None,
            "dropped": stream["dropped"] if "dropped" in reader.fieldnames else None,
        })
    if not result:
        raise ValueError("No usable SimCity frame intervals in this time window")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("--start", type=float, default=0)
    parser.add_argument("--end", type=float, default=math.inf)
    args = parser.parse_args()
    with args.csv.open("r", encoding="utf-8-sig", newline="") as source:
        print(json.dumps(analyze(source, args.start, args.end), indent=2))
