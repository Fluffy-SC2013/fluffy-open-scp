"""Align an EA worker receipt, passive presentation timestamps and Windows observations."""
import argparse
import csv
import ctypes
import hashlib
import json
import math
import statistics
import time
from collections import defaultdict, namedtuple
from itertools import pairwise
from pathlib import Path

# Verified, signed Intel Graphics Software client deployed on this machine.
# Use the existing service. Nothing is loaded into the target process.
IGS_API = "b63dbb9c6a6ba48bfe06fd0f65d6732b4ac3fe84f016384731f8c94b4a7c418c"


def frames(folder, pid, dll, seconds):
    import retail_frames

    if hashlib.sha256(dll.read_bytes()).hexdigest() != IGS_API:
        raise ValueError("Unexpected PresentMon client hash")
    api = ctypes.CDLL(str(dll.resolve(strict=True)))
    end = time.monotonic() + seconds

    class Stop:
        def is_set(self):
            return (folder / "stop").exists() or time.monotonic() >= end

    class Writer:
        def __init__(self, file):
            self.file = file
            self.csv = csv.writer(file)
            self.started = False
            self.last_flush = 0

        def writerow(self, row):
            self.csv.writerow(row)
            now = time.monotonic()
            if now - self.last_flush >= .25:
                self.file.flush()
                self.last_flush = now
            self.started = True

    with (folder / "present.csv").open("x", encoding="ascii", newline="") as file:
        writer = Writer(file)
        for attempt in range(4):
            try:
                retail_frames.capture(api, pid, r"\\.\pipe\pm2_igs", seconds, writer,
                                      Stop(), fields=retail_frames.PRESENT_FIELDS)
                return
            except RuntimeError as error:
                print(error, flush=True)
                if writer.started or attempt == 3 or Stop().is_set():
                    raise
                time.sleep(1)


def rows(path):
    if not path.exists():
        return
    with path.open(encoding="utf-8-sig") as source:
        for line in source:
            if not line.strip():
                continue
            try:
                yield json.loads(line)
            except json.JSONDecodeError:
                if line.endswith("\n"):
                    raise
                # A producer may still be writing the final row.


Present = namedtuple("Present", "stamp foreground gpu_busy cpu_wait cpu_busy gpu_time")


def duration(row, field):
    try:
        value = float(row.get(field))
        return value if math.isfinite(value) and value >= 0 else None
    except (ValueError, TypeError):
        return None


def presentations(path, pid, hz):
    chains = defaultdict(list)
    if path.exists():
        with path.open(encoding="ascii", newline="") as source:
            for row in csv.DictReader(source):
                try:
                    if int(row["pid"]) != pid or int(row["qpc_hz"]) != hz:
                        continue
                    stamp = int(row["present_qpc"])
                    if stamp > 0:
                        chains[row["chain"]].append(Present(
                            stamp, row.get("foreground_at_poll") == "1",
                            duration(row, "gpu_busy_ms"), duration(row, "cpu_wait_ms"),
                            duration(row, "cpu_busy_ms"), duration(row, "gpu_time_ms")))
                except (TypeError, ValueError):
                    continue
    return {key: sorted(frames, key=lambda f: f.stamp) for key, frames in chains.items()}


def distribution(values):
    values = sorted(values)
    if not values:
        return None

    def percentile(p):
        return round(values[math.ceil(len(values) * p / 100)-1], 3)

    return dict(n=len(values), p50=percentile(50), p95=percentile(95), p99=percentile(99))


def frame_costs(frames):
    # CPU and GPU can overlap. Some adapters only report zero GPU timings.
    result = {}
    for key in ("cpu_busy", "cpu_wait", "gpu_busy", "gpu_time"):
        values = [v for f in frames if (v := getattr(f, key)) is not None]
        if key.startswith("gpu_") and not any(values):
            values = []
        result[key + "_ms"] = distribution(values)
    return result


def frame_stats(frames, hz):
    # Keep real long frames. Never join the two ends of an alt-tab gap.
    pairs = [(a, b) for a, b in pairwise(frames)
             if a.foreground and b.foreground and b.stamp > a.stamp]
    if not pairs:
        return None
    intervals = [1000*(b.stamp-a.stamp)/hz for a, b in pairs]
    completed = [b for _, b in pairs]
    late = [b for a, b in pairs if 30*(b.stamp-a.stamp) > hz]
    slow = math.ceil(len(pairs)/100)
    return dict(interval_ms=distribution(intervals),
                present_rate_hz=round(1000/statistics.mean(intervals), 2),
                low_1pct_hz=round(1000/statistics.mean(sorted(intervals)[-slow:]), 2)
                if len(pairs) >= 100 else None,
                over_30fps_budget=len(late),
                over_30fps_costs=frame_costs(late) if late else None,
                **frame_costs(completed))


def simulation_stats(batch, hz):
    # sdk_route_settlement.h speed[0..3]. Exclusive phases 6..19 only.
    for row in reversed(batch):
        route = row.get("tasks", {}).get("route", {})
        buckets = route.get("speed47")
        if not route.get("ledger_valid") or not buckets or len(buckets) != 4:
            continue
        if any(len(b) != 32 or sum(b[6:20]) != b[1] for b in buckets):
            continue
        result = {}
        for speed, b in zip(("1", "2", "3", "other"), buckets):
            if not b[0]:
                continue
            scale = 1000/(hz*b[0])
            result[speed] = dict(updates=b[0], mean_ms=round(b[1]*scale, 3),
                                 over_60fps_budget=b[2], peak_ms=round(1000*b[3]/hz, 3),
                                 walking_ms=round(b[7]*scale, 3), driving_ms=round(b[8]*scale, 3),
                                 other_ms=round((b[1]-b[7]-b[8])*scale, 3))
        return dict(receipt_qpc=row["end_qpc"], by_speed=result)
    return None


def sessions(audit, pid, start, end, hz):
    # A worker can be restarted for each city. Never correlate on PID alone.
    # Audit49 also rotates its file at 8 MiB without restarting the city.
    batches = {}
    for path in sorted(audit.glob("*-*-*.ndjson")):
        if not path.stem.split("-", 1)[0].isdigit():
            continue
        stream = rows(path)
        first = next(stream, None)
        if not first or first.get("replay") or first.get("hz") != hz:
            continue
        if first.get("play", "").split("-", 1)[0] != str(pid):
            continue
        if not start <= first["start_qpc"] <= first["end_qpc"] <= end:
            continue
        key = (first["play"], first["session"], first["start_qpc"])
        _, batch = batches.setdefault(key, (path.name, []))
        batch.append(first)
        batch.extend(r for r in stream if r.get("play") == first["play"]
                     and r.get("session") == first["session"]
                     and not r.get("replay") and r.get("hz") == hz
                     and r["end_qpc"] <= end)
    yield from batches.values()


def summarize(batch, hz, chains, counters, until):
    last = batch[-1]
    load = last.get("load42") or []
    done = load[6] if len(load) > 8 else 0
    start = load[0] if len(load) > 8 else 0
    mark = done or start or last["start_qpc"]

    def offset(at):
        return round((at - mark) / hz, 4)

    previous = changed = previous_sample = change_lower_bound = None
    for item in batch:
        counts = {name: (t["posted"], t["completed"], t["pending"])
                  for name, t in item.get("tasks", {}).items()}
        if counts:
            if counts != previous:
                change_lower_bound = previous_sample
                changed = item["end_qpc"]
                previous = counts
            previous_sample = item["end_qpc"]
    observed = [r for r in counters if (start or mark) <= r["qpc"] < until]
    hung = next((r for r in observed if r["qpc"] >= mark and r.get("hung")), None)
    per_chain = {}
    steady = done + 5*hz if done else until
    for key, frames in chains.items():
        active = [f.stamp for f in frames if (start or mark) <= f.stamp < until]
        if not active:
            continue
        after = [v for v in active if v >= mark]
        before_hung = [v for v in active if hung and v <= hung["qpc"]]
        per_chain[key] = {
            "presents": len(active), "after_reference": len(after),
            "foreground_after_5s": frame_stats([f for f in frames if steady <= f.stamp < until], hz),
            "first_after_s": offset(after[0]) if after else None,
            "last_s": offset(active[-1]),
            "last_before_hung_s": offset(before_hung[-1]) if before_hung else None,
            "gap_to_hung_s": round((hung["qpc"]-before_hung[-1])/hz, 4) if before_hung else None,
            "after_hung": len(active)-len(before_hung) if hung else None,
        }
    result = {
        "play": last["play"], "end_reason": last["reason"],
        "reference": "ui_return" if done else "loading_or_worker_start",
        "reference_qpc": mark, "load_seconds": round((done-start)/hz, 4) if start and done else None,
        "load_mask": load[8] if len(load) > 8 else None,
        # Receipts are periodic. Changes occur between observations, not at the poll.
        "task_change_after_s": offset(change_lower_bound) if change_lower_bound else None,
        "task_change_by_s": offset(changed) if changed else None,
        "last_receipt_s": offset(last["end_qpc"]),
        "tasks_unchanged_s": round((last["end_qpc"]-changed)/hz, 4) if changed else None,
        "frame_status": "observed" if per_chain else "unavailable",
        "queues_posted_completed_pending": previous,
        "swapchains": per_chain, "first_window_hung_s": offset(hung["qpc"]) if hung else None,
        "samples": len(observed),
        "simulation_entire_session": simulation_stats(batch, hz),
        "os_after_5s": {
            key: distribution(row[key] for row in observed if key in row and row["qpc"] >= steady
                              and not row.get("minimized") and not row.get("hung"))
            for key in ("gpu_3d_pct", "gpu_copy_pct", "gpu_dedicated_bytes", "gpu_shared_bytes",
                        "window_pct_core", "cpu_pct_core", "private_bytes", "virtual_bytes")
        } if done else None,
    }
    if observed:
        boundary = hung["qpc"] if hung else observed[-1]["qpc"]
        result["near_reference"] = [
            {**r, "relative_s": offset(r["qpc"])} for r in observed
            if -2 <= (r["qpc"]-mark)/hz <= 5]
        result["near_boundary"] = [
            {**r, "relative_s": offset(r["qpc"])} for r in observed
            if -8 <= (r["qpc"]-boundary)/hz <= 2]
    return result


def report(folder, audit):
    meta = json.loads((folder / "session.json").read_text(encoding="utf-8-sig"))
    pid, hz = meta["pid"], meta["hz"]
    counters = [r for r in rows(folder / "samples.ndjson") if r["pid"] == pid]
    end = meta.get("end_qpc") or (counters[-1]["qpc"] + 1 if counters else meta["start_qpc"])
    counters = [r for r in counters if meta["start_qpc"] <= r["qpc"] < end]
    chains = presentations(folder / "present.csv", pid, hz)
    chains = {k: [f for f in frames if meta["start_qpc"] <= f.stamp < end]
              for k, frames in chains.items()}
    cities = sorted(sessions(audit, pid, meta["start_qpc"], end, hz),
                    key=lambda item: item[1][0]["start_qpc"])
    out = {"session": meta, "present_count": sum(map(len, chains.values())),
           "frame_status": "observed" if any(chains.values()) else "unavailable",
           "sample_count": len(counters), "cities": {},
           "window_samples": sum("hung" in r for r in counters),
           "gpu_memory_samples": sum("gpu_dedicated_bytes" in r for r in counters),
           "first_hung_qpc": next((r["qpc"] for r in counters if r.get("hung")), None),
           "events": list(rows(folder / "events.ndjson"))}
    for i, (name, batch) in enumerate(cities):
        until = end
        if i+1 < len(cities):
            following = cities[i+1][1][-1]
            until = (following.get("load42") or [0])[0] or following["start_qpc"]
        out["cities"][name] = summarize(batch, hz, chains, counters, until)
    # A failure before worker startup can still leave usable OS observations.
    first_hung = out["first_hung_qpc"]
    if first_hung:
        out["near_first_hung"] = [r for r in counters if -8 <= (r["qpc"]-first_hung)/hz <= 2]
        out["last_present_before_first_hung_qpc"] = max(
            (f.stamp for frames in chains.values() for f in frames if f.stamp <= first_hung),
            default=None)
    pending = folder / "report.partial"
    pending.write_text(json.dumps(out, indent=2, ensure_ascii=False), encoding="utf-8")
    pending.replace(folder / "report.json")
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--audit", type=Path)
    mode.add_argument("--capture", type=Path)
    parser.add_argument("--pid", type=int)
    parser.add_argument("--seconds", type=int, default=1800)
    args = parser.parse_args()
    if args.audit:
        report(args.folder, args.audit)
    else:
        frames(args.folder, args.pid, args.capture, args.seconds)
