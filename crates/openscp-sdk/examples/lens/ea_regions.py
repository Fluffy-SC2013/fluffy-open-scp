"""Reconstruct sampled x86 reservation changes from an EA71 launcher log."""
import argparse
from collections import Counter
from datetime import datetime
import json
from pathlib import Path

from ea_memory import MIB, processes, wall


def mib(value):
    return round(value / MIB, 3)


def group(kind, size):
    # Geometry only. A private executable reservation need not belong to EA.
    if kind in "PX":
        band = "16" if size == 16*MIB else "large" if size >= 8*MIB else "small"
        return ("exec_" if kind == "X" else "private_") + band
    return {"I": "image", "M": "mapped", "U": "unknown"}[kind]


def frames(lines):
    blocks = {}
    n = 0
    for line in lines:
        stamp, _, event = line.strip().partition(" ")
        if not event.startswith("regions n="):
            continue
        if not event.endswith(" end"):
            if not line.endswith("\n"):  # concurrent writer
                break
            raise ValueError("truncated region record")
        fields = dict(item.split("=", 1) for item in event.split()[1:-1])
        if int(fields["n"]) != n:
            raise ValueError("region sequence gap")
        growth = Counter()
        for change in fields["changes"].rstrip(",").split(","):
            if not change:
                continue
            if change.startswith("-"):
                _, size, committed = blocks.pop(int(change[1:]))
                growth["released_va"] += size
                growth["released_commit"] += committed
                continue
            key, kind, length, used = change.split("/")
            key, size, committed = int(key), int(length), int(used)
            if not 0 <= committed <= size or size <= 0:
                raise ValueError("invalid region size")
            if key in blocks:
                old_kind, old_size, previous = blocks[key]
                if (kind, size) != (old_kind, old_size):
                    raise ValueError("reservation identity changed")
            else:
                growth["new_va"] += size
                previous = 0
            delta = committed - previous
            growth["committed" if delta >= 0 else "decommitted"] += abs(delta)
            blocks[key] = kind, size, committed
        free, hole = int(fields["free"]), int(fields["hole"])
        if (len(blocks) != int(fields["count"]) or not 0 <= hole <= free
                or sum(b[1] for b in blocks.values()) + free != 1 << 32):
            raise ValueError("incomplete x86 map")
        # Reuse the live dictionary. Callers retain only boundary snapshots.
        yield datetime.fromisoformat(stamp).timestamp(), blocks, free, hole, growth if n else Counter()
        n += 1


def retention(before, after, born, phases):
    groups = {}
    origins = Counter()
    top = []
    for key in before.keys() | after.keys():
        kind, size, _ = after.get(key) or before[key]
        old = before[key][2] if key in before else 0
        used = after[key][2] if key in after else 0
        va = size * ((key in after) - (key in before))
        if not va and old == used:
            continue
        bucket = groups.setdefault(group(kind, size), Counter())
        bucket["net_va"] += va
        bucket["net_commit"] += used - old
        if key not in before:
            bucket["new_still_present"] += used
            phase = next((name for when, name in reversed(phases) if born[key] >= when), "before")
            origins[phase] += used
        elif key not in after:
            bucket["gone_va"] += size
        else:
            bucket["existing_commit_change"] += used - old
        if used > old:
            top.append((used-old, key, kind, size, old, used))
    return dict(by_shape={k: {f: mib(v) for f, v in c.items()} for k, c in groups.items()},
                new_commit_by_reservation_first_seen={k: mib(v) for k, v in origins.items()},
                largest_increases=[dict(id=k, kind=t, size=mib(s), before=mib(a), after=mib(b))
                                   for _, k, t, s, a, b in sorted(top, reverse=True)[:12]])


def analyze(lines, process):
    rows = sorted((r for r in process["receipts"].values() if r["hz"] > 0 and r["load42"][0]),
                  key=lambda r: wall(r, r["load42"][0]))
    loads = []
    for i, row in enumerate(rows):
        a = row["load42"]
        start = wall(row, a[0])
        end = wall(row, row["end_qpc"]) if row["end_qpc"] else None
        until = wall(rows[i+1], rows[i+1]["load42"][0]) if i+1 < len(rows) else float("inf")
        phases = [(start, "load")]
        if a[3] >= a[0]:
            phases.append((wall(row, a[3]), "world"))
        if 0 <= a[9] <= 24 and not a[10]:
            for j in range(a[9]):
                tick, mask = a[48+2*j:50+2*j]
                if max(a[0], a[3]) <= tick <= a[6]:
                    phases.append((wall(row, tick), "mask_"+str(mask)))
        if a[6] >= a[0]:
            phases.append((wall(row, a[6]), "city"))
        if row["reason"] == "stop" and end and start <= end < until:
            phases.append((end, "post_stop"))
        else:
            end = None
        loads.append((start, end, until, phases, dict(session=row["session"], phases={})))

    total = Counter()
    latest = previous = None
    born = {}
    smallest = 1 << 32
    snapshots = {}
    for t, blocks, free, hole, delta in frames(lines):
        total.update(delta)
        smallest = min(smallest, hole)
        latest = dict(time=t, free=mib(free), largest_hole=mib(hole), count=len(blocks))
        born = {key: born.get(key, t) for key in blocks}
        for i, (start, end, until, phases, info) in enumerate(loads):
            if t >= until or t < start-1.5:
                continue
            if t < start:
                snapshots[i] = blocks.copy()
                continue
            if end and end+60 <= t <= end+61.5 and i in snapshots and "retained_60s" not in info:
                info["retained_60s"] = retention(snapshots.pop(i), blocks, born, phases)
            phase = next(name for when, name in reversed(phases) if when <= t)
            section = info["phases"].setdefault(phase, Counter())
            section["samples"] += 1
            if previous is not None and 0 <= t-previous <= 1.5:
                section.update(delta)
            else:
                section["gaps"] += 1
        previous = t
    for *_, info in loads:
        for section in info["phases"].values():
            for k in section.keys() - {"samples", "gaps"}:
                section[k] = mib(section[k])
    workers = [dict(field.split("=") for field in line.split()[2:])
               for line in lines if " skyline pid=" in line and line.endswith("\n")]
    return dict(pid=process["pid"], closed=process["closed"], latest=latest,
                region_access=[line.strip().partition(" ")[2] for line in lines
                               if line.partition(" ")[2].startswith(("regions_ready ", "regions_unavailable ", "reader_"))],
                skipped=sum(" regions_skipped " in line for line in lines),
                capped=any(" regions_limit" in line for line in lines),
                min_largest_hole=mib(smallest) if latest else None,
                observed_changes={k: mib(v) for k, v in total.items()},
                skyline_pids=sorted({int(w["pid"]) for w in workers}),
                skyline_peak_private=max((mib(int(w["private"])) for w in workers), default=None),
                loads=[item[-1] for item in loads])


def report(lines):
    batch = []
    for line in lines:
        if " start pid=" in line:
            if batch:
                yield analyze(batch, next(processes(batch)))
            batch = [line]
        elif batch and line.endswith("\n"):
            batch.append(line)
    if batch:
        yield analyze(batch, next(processes(batch)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    with args.log.open(encoding="utf-8-sig") as src:
        print(json.dumps(dict(units="MiB", processes=list(report(src))), indent=2))
