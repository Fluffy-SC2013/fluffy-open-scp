"""Bounded PresentMon v1 capture for an already running game. No elevation."""
import argparse
import csv
import math
from collections import defaultdict
from pathlib import Path
import statistics
import subprocess


def summarize(path, pid):
    groups = defaultdict(list)
    with path.open(encoding="utf-8-sig", newline="") as source:
        for row in csv.DictReader(source):
            if int(row["ProcessID"]) != pid:
                continue
            ms = float(row["MsBetweenPresents"])
            if math.isfinite(ms) and ms > 0:
                groups[row["SwapChainAddress"]].append(ms)
    if not groups:
        raise ValueError("No valid game Present intervals")
    for chain, values in sorted(groups.items(), key=lambda x: -len(x[1])):
        ordered = sorted(values)
        p95 = ordered[math.ceil(len(values)*.95)-1]
        print(f"pid={pid} swapchain={chain} n={len(values)} "
              f"present_fps={1000/statistics.mean(values):.2f} "
              f"median_ms={statistics.median(values):.2f} p95_ms={p95:.2f} "
              f"over_50ms={sum(x>50 for x in values)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("csv", type=Path)
    parser.add_argument("--capture", type=Path, help="Path to PresentMon.exe")
    args = parser.parse_args()
    if args.pid <= 0:
        parser.error("Expected a positive PID")
    if args.capture:
        if args.csv.exists():
            parser.error("Use a new capture path")
        subprocess.run([str(args.capture.resolve(strict=True)), "--process_id", str(args.pid),
                        "--v1_metrics", "--session_name", f"OpenSCP-{args.pid}",
                        "--delay", "5", "--timed", "20", "--terminate_after_timed",
                        "--no_console_stats", "--output_file", str(args.csv.resolve())],
                       check=True, timeout=40)
    summarize(args.csv, args.pid)


if __name__ == "__main__":
    main()
