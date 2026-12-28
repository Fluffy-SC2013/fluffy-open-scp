"""Offline x86 EA load-memory check. Reads only completed launcher logs."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import re
import sys

MIB = 1 << 20
FIELDS = ("virtual", "private", "working_set")
MEMORY = re.compile(r"memory virtual=(\d+) private=(\d+) working_set=(\d+)")
# Alert before reaching the existing 256 MiB snapshot admission floor.
WARN, CRITICAL = 512, 256


def processes(lines):
    """Isolate each launch, including short-lived helpers and PID reuse."""
    current = None
    version = None
    for line in lines:
        stamp, _, event = line.strip().partition(" ")
        if not event:
            continue
        if event.startswith("armed "):
            version = event
        if event.startswith("start pid="):
            if current:
                yield current
            current = dict(build=version, pid=int(event.split("=")[1]), start=datetime.fromisoformat(stamp).timestamp(),
                           samples=[], receipts={}, dialogs=[], closed=False, exit=None)
        if current is None:
            continue
        pid = current["pid"]
        if m := MEMORY.fullmatch(event):
            current["samples"].append((datetime.fromisoformat(stamp).timestamp(),
                                       *(int(v) / MIB for v in m.groups())))
        elif event.startswith("receipt "):
            _, filename, data = event.split(" ", 2)
            row = json.loads(data)
            if (row["replay"] or not row["play"].startswith(f"{pid}-")
                    or not filename.startswith(row["session"] + "-") or not row["load42"]):
                continue
            key = row["session"]
            if key not in current["receipts"] or current["receipts"][key]["seq"] < row["seq"]:
                current["receipts"][key] = row
        elif event.startswith(("dialog 1006", "dialog 1008")):
            current["dialogs"].append(event)
        elif event.startswith(f"exit pid={pid} code="):
            current["exit"] = event.split("code=")[1].split()[0]
        elif event == f"complete pid={pid}":
            current["closed"] = True
            yield current
            current = None
    if current:
        yield current


def wall(row, tick):
    # The game may begin reading the EGB before the worker's clock origin.
    origin = int(row["session"].split("-")[0]) / 1e9
    return origin + (tick - row["start_qpc"]) / row["hz"]


def point(sample):
    return {k: round(v, 2) for k, v in zip(FIELDS, sample[1:])} if sample else None


def nearest(samples, when):
    best = min(samples, key=lambda s: abs(s[0] - when), default=None)
    return point(best) if best and abs(best[0] - when) <= 1.5 else None


def peaks(samples):
    return {field: round(max(s[i] for s in samples), 2)
            for i, field in enumerate(FIELDS, 1)} if samples else None


def growth(first, last):
    if first and last:
        return {key: round(last[key] - first[key], 2) for key in FIELDS}


def phase_samples(row, active, before):
    """Attribute samples by their own time. Never interpolate across short phases."""
    a = row["load42"]
    if a[9] > 24 or a[10] or not a[0] <= a[3] <= a[6] or not a[3]:
        return []
    edges = [(a[0], "before_world"), (a[3], "world")]
    previous = a[0]
    for i in range(a[9]):
        tick, mask = a[48 + i * 2:50 + i * 2]
        if not previous <= tick <= a[6] or not 0 <= mask <= 7:
            return []
        previous = tick
        if tick >= a[3]:
            edges.append((tick, f"mask_{mask}"))
    edges.append((a[6], "ui"))
    result = []
    prior = before
    for (start, name), (stop, _) in zip(edges, edges[1:]):
        if start == stop:
            continue
        lo, hi = wall(row, start), wall(row, stop)
        section = [s for s in active if lo <= s[0] < hi]
        last = section[-1] if section else None
        # Deltas span actual observation times. Missing samples break the
        # chain so unseen work cannot be billed to the next observed state.
        delta = None
        if prior and last and lo - prior[0] <= 1.5 and hi - last[0] <= 1.5:
            delta = growth(point(prior), point(last))
        result.append(dict(phase=name, seconds=round(hi-lo, 3), samples=len(section),
                           last=point(last), sampled_change=delta, peak=peaks(section)))
        prior = last
    return result


def profile(row, samples, order, next_load):
    a = row["load42"]
    start, ui, end = (wall(row, t) if t else None for t in (a[0], a[6], row["end_qpc"]))
    route = row["tasks"]["route"]
    data = dict(session=row["session"], order=order, read_bytes=a[26], inflated_bytes=a[29],
                refpack_bytes=a[32], sim_steps=route["sim_steps"], reason=row["reason"])
    if not start or not ui or not end or not start <= ui <= end or end > next_load:
        return dict(data, status="incomplete")
    active = [s for s in samples if start <= s[0] <= end]
    first = [s for s in active if s[0] <= ui + 10]
    before = next((s for s in reversed(samples) if s[0] < start), None)
    if not active or not before or start - before[0] > 2.5:
        return dict(data, status="incomplete")
    data.update(load_s=round(ui - start, 3), before=point(before), ui=nearest(active, ui),
                after_2s=nearest(active, ui + 2), after_60s=nearest(active, ui + 60),
                entry_peak=peaks(first), city_peak=peaks(active))
    data["phases"] = phase_samples(row, active, before)
    data["mesh_requests"], data["mesh_hits"] = a[36], a[21]
    # A returned UI does not prove the city simulated. Never label a forced
    # termination or the following city's memory as a clean menu sample.
    if row["reason"] == "stop" and next_load > end + 60:
        data["post_stop_60s"] = nearest([s for s in samples if end < s[0] < next_load], end + 60)
        data["retained_vs_before"] = growth(point(before), data["post_stop_60s"])
    room = round(4096 - data["city_peak"]["virtual"], 2)
    data["min_nominal_room"] = room
    times = [start] + [s[0] for s in active] + [end]
    if any(y < x for x, y in zip(times, times[1:])):
        return dict(data, status="incomplete")
    data["max_gap_s"] = round(max(y - x for x, y in zip(times, times[1:])), 3)
    if room < CRITICAL:
        data["status"] = "critical"
    elif (not data["ui"] or not data["after_2s"] or not data["after_60s"]
          or row["reason"] != "stop" or row["io_errors"] or row["skipped"]
          or data["max_gap_s"] > 3 or a[10] or not route["sim_steps"]):
        data["status"] = "incomplete"
    else:
        data["status"] = "pressure" if room < WARN else "ok"
    return data


def report(lines, pid=None):
    output = []
    for p in processes(lines):
        if pid is not None and p["pid"] != pid:
            continue
        rows = sorted((r for r in p["receipts"].values()
                       if r["hz"] > 0 and wall(r, r["start_qpc"]) >= p["start"] - 2),
                      key=lambda r: wall(r, r["start_qpc"]))
        loads = []
        for i, row in enumerate(rows):
            following = rows[i + 1] if i + 1 < len(rows) else None
            until = wall(following, following["load42"][0]) if following else float("inf")
            loads.append(profile(row, p["samples"], i + 1, until))
        output.append(dict(pid=p["pid"], build=p["build"], closed=p["closed"],
                           exit=p["exit"], dialogs=p["dialogs"],
                           process_peak=peaks(p["samples"]), loads=loads))
    return output


def gate(current, baseline=None, findings=None):
    """0 = covered, 1 = limit/regression, 2 = incomplete or unmatched."""
    if findings is None:
        findings = []

    def issue(code, reason, **fields):
        findings.append(dict(reason=reason, **fields))
        return code

    if not current:
        return issue(2, "no_process")
    for proc in current:
        if proc["dialogs"]:
            return issue(1, "allocation_dialog", pid=proc["pid"])
        if proc["process_peak"] and proc["process_peak"]["virtual"] > 4096 - CRITICAL:
            return issue(1, "critical_headroom", pid=proc["pid"])
    loads = [r for p in current for r in p["loads"]]
    for proc in current:
        if not proc["build"] or not proc["closed"] or proc["exit"] != "0x00000000":
            return issue(2, "incomplete_process", pid=proc["pid"])
    if not loads or any(r["status"] not in ("ok", "pressure") for r in loads):
        return issue(2, "incomplete_load")
    if baseline is None:
        return 0
    if gate(baseline) != 0:
        return issue(2, "incomplete_baseline")
    reference = [r for p in baseline for r in p["loads"]]
    if len(reference) != len(loads):
        return issue(2, "load_count")
    for old, new in zip(reference, loads):
        # These reject unlike workloads. They cannot establish file identity.
        if any(old[key] != new[key] for key in ("order", "read_bytes", "inflated_bytes")):
            return issue(2, "workload_mismatch", session=new["session"])
    result = 0
    for old, new in zip(reference, loads):
        for key in ("before", "entry_peak", "after_60s", "city_peak", "post_stop_60s"):
            if not old.get(key):
                continue
            if not new.get(key):
                return issue(2, "missing_sample", phase=key, session=new["session"])
            for field in ("virtual", "private"):
                delta = round(new[key][field] - old[key][field], 2)
                if delta > 64:
                    result = issue(1, "growth", session=new["session"], phase=key,
                                   counter=field, delta=delta)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("--pid", type=int, help="only this launch in the candidate log")
    parser.add_argument("--baseline-pid", type=int, help="only this launch in the baseline log")
    parser.add_argument("--baseline", type=Path, help="matching prior launcher log")
    args = parser.parse_args()
    if args.baseline_pid is not None and not args.baseline:
        parser.error("--baseline-pid requires --baseline")

    def read(path, pid):
        with path.open(encoding="utf-8-sig") as src:
            return report(src, pid)

    try:
        current = read(args.log, args.pid)
        findings = []
        code = gate(current, read(args.baseline, args.baseline_pid) if args.baseline else None, findings)
    except (OSError, ValueError, IndexError, KeyError, TypeError, OverflowError) as exc:
        print(f"Incomplete log: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(dict(units="MiB", result=code, findings=findings, processes=current), indent=2))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
