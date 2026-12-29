"""Offline P0 comparison. Use one fixed city, graphics profile and simulation speed."""
import argparse
import io
import json
import math
from pathlib import Path

from city_frame_report import analyze


def compare(csv_text, starts, seconds=60, pid=None, chain=None):
    """A 2x2 comparison within one process and swap chain, plus an optional menu."""
    labels = ("empty_paused", "empty_running", "traffic_paused", "traffic_running", "menu")
    if not math.isfinite(seconds) or seconds <= 0 or len(starts) not in (4, 5):
        raise ValueError("Expected four city windows and optionally a menu window")
    times = sorted(starts)
    if any(not math.isfinite(t) or t < 0 for t in times) or any(
        b < a + seconds for a, b in zip(times, times[1:])
    ):
        raise ValueError("Invalid or overlapping scene windows")
    identity = None
    scenes = {}
    for name, t in zip(labels, starts):
        streams = [s for s in analyze(io.StringIO(csv_text), t, t + seconds)
                   if (pid is None or s["pid"] == pid) and (chain is None or s["swapchain"] == chain)]
        if len(streams) != 1:
            raise ValueError(f"{name} needs a unique --pid and --chain")
        stream = streams[0]
        key = (stream["application"], stream["pid"], stream["swapchain"])
        if identity is not None and key != identity:
            raise ValueError("Scene windows crossed a stream boundary")
        identity = key
        if stream["present"]["duration_s"] < seconds * .95:
            raise ValueError(f"{name} covers less than 95% of its window")
        scenes[name] = stream

    def delta(metric, left, right):
        a, b = (scenes[name][metric] for name in (left, right))
        if not a or not b or min(a["duration_s"], b["duration_s"]) < seconds * .95:
            return None
        return round(a["mean_ms"] - b["mean_ms"], 3)

    contrasts = {
        "running_minus_paused_empty": ("empty_running", "empty_paused"),
        "running_minus_paused_traffic": ("traffic_running", "traffic_paused"),
        "traffic_minus_empty_paused": ("traffic_paused", "empty_paused"),
        "traffic_minus_empty_running": ("traffic_running", "empty_running"),
    }
    return {"scenes": scenes, "delta_ms": {
        metric: {name: delta(metric, *pair) for name, pair in contrasts.items()}
        for metric in ("present", "display")
    }}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("starts", nargs="+", type=float,
                        help="Start seconds for empty paused/running, traffic paused/running, optional menu")
    parser.add_argument("--seconds", type=float, default=60)
    parser.add_argument("--pid")
    parser.add_argument("--chain")
    args = parser.parse_args()
    print(json.dumps(compare(args.csv.read_text(encoding="utf-8-sig"), args.starts,
                             args.seconds, args.pid, args.chain), indent=2))
