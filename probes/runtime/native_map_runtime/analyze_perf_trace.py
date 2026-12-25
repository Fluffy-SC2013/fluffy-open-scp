#!/usr/bin/env python3
"""Quantitative bottleneck & A/B comparison report for OpenSCP PerfTrace NDJSON logs.

Usage:
  python probes/runtime/native_map_runtime/analyze_perf_trace.py <trace.ndjson | PerfTraceDir> [--audit40 <audit.ndjson>]
  python probes/runtime/native_map_runtime/analyze_perf_trace.py --compare <baseline.ndjson> <candidate.ndjson>
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any


def load_records(target: Path) -> tuple[Path, list[dict[str, Any]]]:
    if target.is_dir():
        files = sorted(target.glob("*.ndjson"), key=lambda p: p.stat().st_mtime, reverse=True)
        if not files:
            raise FileNotFoundError(f"No .ndjson trace files found in {target}")
        target = files[0]
    # A path selects a session, including all numbered siblings. Historical
    # PerfTrace windows are deltas whereas Audit40 snapshots are cumulative.
    match = re.fullmatch(r"(\d+-\d+)-(\d{5,})", target.stem)
    parts = [target]
    if match:
        prefix = match[1]
        parts = sorted(target.parent.glob(f"{prefix}-*.ndjson"),
                       key=lambda p: int(p.stem.split("-")[-1]))
        if any(int(p.stem.split("-")[-1]) != n for n, p in enumerate(parts, 1)):
            raise ValueError("Missing trace segment")
    records: list[dict[str, Any]] = []
    for part in parts:
        raw = part.read_bytes()
        if not raw.endswith(b"\n"):
            raise ValueError(f"Empty or truncated segment: {part.name}")
        for line in raw.splitlines():
            if not line.strip():
                continue
            row = json.loads(line)
            if row.get("seq") != len(records):
                raise ValueError("Missing, duplicated or unordered record")
            records.append(row)
    return target, records


def summarize(records: list[dict[str, Any]]) -> dict[str, Any]:
    windows = [r for r in records if r.get("event") == "window"]
    phases = [r for r in records if r.get("event") == "phase"]
    gameplay = [w for w in windows if w.get("env", {}).get("in_city") and w.get("env", {}).get("ui78") == 0]
    loading = [w for w in windows if w.get("env", {}).get("ui78", 0) != 0]

    def sum_nested(rows: list[dict[str, Any]], section: str) -> dict[str, int]:
        acc: dict[str, int] = defaultdict(int)
        for row in rows:
            for k, v in row.get(section, {}).items():
                if isinstance(v, (int, float)):
                    acc[k] += int(v)
        return dict(acc)

    def frame_stats(rows: list[dict[str, Any]]) -> dict[str, float]:
        total_frames = sum(r.get("frame", {}).get("count", 0) for r in rows)
        total_win_ms = sum(r.get("window_ms", 0) for r in rows)
        weighted_us = sum(r.get("frame", {}).get("count", 0) * r.get("frame", {}).get("avg_us", 0) for r in rows)
        present_us = sum(r.get("frame", {}).get("present_us", 0) for r in rows)
        p95s = [r.get("frame", {}).get("p95_us", 0) for r in rows if r.get("frame", {}).get("count", 0) > 0]
        max_us = max((r.get("frame", {}).get("max_us", 0) for r in rows), default=0)
        avg_us = (weighted_us / total_frames) if total_frames else 0.0
        p95_sorted = sorted(p95s)
        p95_med = p95_sorted[len(p95_sorted) // 2] if p95_sorted else 0.0
        fps = (1_000_000.0 / avg_us) if avg_us > 0 else (total_frames / (total_win_ms / 1000.0) if total_win_ms > 0 else 0.0)
        return {
            "windows": len(rows),
            "duration_s": total_win_ms / 1000.0,
            "frames": total_frames,
            "fps": fps,
            "avg_ms": avg_us / 1000.0,
            "p95_ms": p95_med / 1000.0,
            "max_ms": max_us / 1000.0,
            "present_ms_per_frame": (present_us / total_frames / 1000.0) if total_frames else 0.0,
        }

    env_last = windows[-1].get("env", {}) if windows else {}
    sim_mx_seen = sorted({w.get("env", {}).get("sim_mxcsr", "0x0000") for w in windows if w.get("env", {}).get("sim_mxcsr") != "0x0000"})
    main_mx_seen = sorted({w.get("env", {}).get("main_mxcsr", "0x0000") for w in windows if w.get("env", {}).get("main_mxcsr") != "0x0000"})
    x87_seen = sorted({w.get("env", {}).get("x87_cw", "0x0000") for w in windows if w.get("env", {}).get("x87_cw") != "0x0000"})
    min_va_mb = min((w.get("env", {}).get("va_avail_mb", 0) for w in windows if w.get("env", {}).get("va_avail_mb", 0) > 0), default=0)
    max_ws_mb = max((w.get("env", {}).get("ws_mb", 0) for w in windows), default=0)

    gp_frames = frame_stats(gameplay)
    gp_cpu = sum_nested(gameplay, "cpu_us")
    all_traffic = sum_nested(windows, "traffic")
    all_load = sum_nested(windows, "load")
    load_total_ms = sum(p.get("duration_ms", 0) for p in phases if p.get("from", 0) != 0)

    return {
        "windows": len(windows),
        "phases": phases,
        "loading_windows": len(loading),
        "load_total_ms": load_total_ms,
        "gameplay_frames": gp_frames,
        "gameplay_cpu_us": gp_cpu,
        "traffic": all_traffic,
        "load": all_load,
        "env": {
            "sim_mxcsr": sim_mx_seen,
            "main_mxcsr": main_mx_seen,
            "x87_cw": x87_seen,
            "min_va_avail_mb": min_va_mb,
            "max_ws_mb": max_ws_mb,
            "burst_ms": env_last.get("burst_ms", 0),
            "job_init_called": any(w.get("env", {}).get("job_init_called") for w in windows),
            "job_mask": env_last.get("job_mask", "0x0"),
            "traffic64": env_last.get("traffic64", False),
            "traffic_bypass": env_last.get("traffic_bypass", False),
        },
    }


def print_report(path: Path, s: dict[str, Any], audit40_path: Path | None = None) -> None:
    env = s["env"]
    gp = s["gameplay_frames"]
    tr = s["traffic"]
    ld = s["load"]

    print(f"=== OpenSCP PerfTrace Report: {path.name} ({s['windows']} windows) ===")
    print(
        f"Env: sim_mxcsr={env['sim_mxcsr'] or ['n/a']} main_mxcsr={env['main_mxcsr'] or ['n/a']} "
        f"x87_cw={env['x87_cw'] or ['n/a']} traffic64={env['traffic64']} bypass={env['traffic_bypass']}"
    )
    print(
        f"Memory & Pool: min_avail_VA={env['min_va_avail_mb']} MiB  peak_WS={env['max_ws_mb']} MiB  "
        f"burst_ms={env['burst_ms']}  job_init_hook_fired={env['job_init_called']} (mask={env['job_mask']})"
    )

    if s["phases"]:
        print(f"\n--- Loading Phase Timeline (total non-zero phases: {s['load_total_ms']} ms) ---")
        print(f"{'Phase':>9}  {'Duration':>9}  {'Frames':>6}  {'I/O MiB':>8}  {'RefPack MiB':>11}  {'RefPack ms':>10}  {'UI skip/run':>12}  {'Rounds':>6}")
        for p in s["phases"]:
            io_mb = p.get("io_bytes", 0) / (1024 * 1024)
            rp_mb = p.get("refpack_bytes", 0) / (1024 * 1024)
            rp_ms = p.get("refpack_us", 0) / 1000.0
            print(
                f"{p.get('from', 0):>3} -> {p.get('to', 0):<3}  "
                f"{p.get('duration_ms', 0):>7}ms  {p.get('frames', 0):>6}  "
                f"{io_mb:>8.2f}  {rp_mb:>11.2f}  {rp_ms:>10.1f}  "
                f"{p.get('ui_throttled', 0):>5}/{p.get('ui_calls', 0):<6}  {p.get('load_rounds', 0):>6}"
            )

    print("\n--- In-Game Frame Pacing & Subsystem CPU Breakdown (ui78 == 0) ---")
    if gp["frames"] > 0:
        print(
            f"Duration={gp['duration_s']:.1f}s  Frames={gp['frames']}  "
            f"FPS={gp['fps']:.2f}  avg={gp['avg_ms']:.2f}ms  P95={gp['p95_ms']:.2f}ms  "
            f"max={gp['max_ms']:.2f}ms  Present/GPU={gp['present_ms_per_frame']:.2f}ms/f"
        )
        total_ms_per_frame = gp["avg_ms"]
        cpu_items = [
            ("sim_frame (total)", s["gameplay_cpu_us"].get("sim_frame", 0)),
            ("  sim_update", s["gameplay_cpu_us"].get("sim_update", 0)),
            ("  pools (reg+all)", s["gameplay_cpu_us"].get("pools", 0)),
            ("    frontier", s["gameplay_cpu_us"].get("frontier", 0)),
            ("    junction", s["gameplay_cpu_us"].get("junction", 0)),
            ("    refresh", s["gameplay_cpu_us"].get("refresh", 0)),
            ("  destinations", s["gameplay_cpu_us"].get("destinations", 0)),
            ("  lanes", s["gameplay_cpu_us"].get("lanes", 0)),
            ("graphics (HDGfx)", s["gameplay_cpu_us"].get("graphics", 0)),
            ("ui (SCUIMgr)", s["gameplay_cpu_us"].get("ui", 0)),
            ("  web_comp", s["gameplay_cpu_us"].get("web_comp", 0)),
            ("load_pump", s["gameplay_cpu_us"].get("load_pump", 0)),
            ("refpack", s["gameplay_cpu_us"].get("refpack", 0)),
        ]
        print(f"{'Subsystem':<20}  {'ms/frame':>9}  {'% of frame':>10}  {'Total s':>8}")
        for label, us in cpu_items:
            ms_f = us / gp["frames"] / 1000.0
            pct = (ms_f / total_ms_per_frame * 100.0) if total_ms_per_frame > 0 else 0.0
            print(f"{label:<20}  {ms_f:>9.3f}  {pct:>9.1f}%  {us / 1e6:>8.3f}")
    else:
        print("(No in-game Present frames recorded in ui78 == 0 windows.)")

    print("\n--- Traffic & x64 Offload Accounting ---")
    local_pops = tr.get("local_pops", 0)
    adopted_pops = tr.get("adopted_pops", 0)
    tot_pops = local_pops + adopted_pops
    adopt_pct = f"{adopted_pops / tot_pops * 100.0:.2f}%" if tot_pops else "n/a (0 pops)"
    print(f"Frontier pops: adopted={adopted_pops:,}  local={local_pops:,}  observed x64 share={adopt_pct} (legacy trace, stock coverage unknown)")
    print(
        f"batch39: offers={tr.get('batch_offers', 0):,}  takes={tr.get('batch_takes', 0):,}  "
        f"rej[mxcsr={tr.get('batch_rej_mxcsr', 0):,}, depth={tr.get('batch_rej_depth', 0):,}, "
        f"barrier={tr.get('batch_rej_barrier', 0):,}, gather={tr.get('batch_rej_gather', 0):,}, "
        f"slot={tr.get('batch_rej_slot', 0):,}, stale={tr.get('batch_rej_stale', 0):,}]"
    )
    print(
        f"pending64: offers={tr.get('pending_offers', 0):,}  hits={tr.get('pending_hits', 0):,}  "
        f"rej_mxcsr={tr.get('pending_rej_mxcsr', 0):,}"
    )
    print(
        f"road pages: local_hits={tr.get('page_local_hits', 0):,}  remote_hits={tr.get('page_remote_hits', 0):,}  "
        f"remote_posts={tr.get('page_remote_posts', 0):,}  walk_fallbacks={tr.get('page_walk_fallbacks', 0):,}"
    )
    print(
        f"lanes: prepass={tr.get('lane_prepass', 0):,}  changes={tr.get('lane_changes', 0):,}  "
        f"next={tr.get('lane_next', 0):,}  overrides={tr.get('lane_overrides', 0):,}  "
        f"remote[hits={tr.get('lane_remote_hits', 0):,}, posts={tr.get('lane_remote_posts', 0):,}, "
        f"rej_mxcsr={tr.get('lane_rej_mxcsr', 0):,}]"
    )
    print(
        f"Health guards: pools[reg={tr.get('pools_reg', 0):,}, all={tr.get('pools_all', 0):,}, "
        f"early_cancel={tr.get('pools_cancel', 0):,}]  frontier_cancel={tr.get('frontier_cancel', 0):,}  "
        f"dest[calls={tr.get('dest_calls', 0):,}, ok={tr.get('dest_nonempty', 0):,}, "
        f"empty={tr.get('dest_empty', 0):,}, guard_rej={tr.get('dest_guard_rej', 0):,}]  "
        f"refresh[calls={tr.get('refresh_calls', 0):,}, fast={tr.get('refresh_fast', 0):,}, "
        f"stock={tr.get('refresh_stock', 0):,}, guard_skip={tr.get('refresh_guard_skip', 0):,}]"
    )
    print(
        f"I/O & Stream totals: io_reads={ld.get('io_reads', 0):,} ({ld.get('io_bytes', 0)/(1024*1024):.2f} MiB)  "
        f"zlib_reads={ld.get('zlib_reads', 0):,}  refpack={ld.get('refpack_calls', 0):,} "
        f"({ld.get('refpack_bytes', 0)/(1024*1024):.2f} MiB)  "
        f"r32_fast={ld.get('stream_r32_fast', 0):,}  rl_fast={ld.get('stream_rl_fast', 0):,}"
    )

    if audit40_path:
        _, arows = load_records(audit40_path)
        if arows:
            last = arows[-1]
            hz = last.get("hz", 10_000_000)
            print(f"\n--- Separate Audit40 Worker Summary ({audit40_path.name}, seq={last.get('seq')}) ---")
            for name, t in last.get("tasks", {}).items():
                taken = t.get("timed", 0)
                avg_q = (t.get("queue_ticks", 0) / taken / hz * 1e6) if taken else 0.0
                avg_w = (t.get("compute_ticks", 0) / taken / hz * 1e6) if taken else 0.0
                extra = ""
                if "accepted_pops" in t:
                    extra = f"  adopted_pops={t['accepted_pops']:,}/{t['computed_pops']:,}"
                print(
                    f"  {name:<10} posted={t.get('posted', 0):>9,}  completed={t.get('completed', 0):>9,}  "
                    f"rejected={t.get('rejected', 0):>4,}  avg_queue={avg_q:>7.2f}us  avg_work={avg_w:>7.2f}us{extra}"
                )


def compare_reports(base_path: Path, cand_path: Path) -> None:
    bp, brec = load_records(base_path)
    cp, crec = load_records(cand_path)
    b = summarize(brec)
    c = summarize(crec)

    def pct_delta(old: float, new: float) -> str:
        if old == 0:
            return "n/a"
        return f"{(new - old) / old * 100.0:+.2f}%"

    print(f"=== OpenSCP A/B Comparison: {bp.name} (baseline) vs {cp.name} (candidate) ===")
    bg, cg = b["gameplay_frames"], c["gameplay_frames"]
    rows = [
        ("FPS", bg["fps"], cg["fps"], ""),
        ("Frame avg (ms)", bg["avg_ms"], cg["avg_ms"], "ms"),
        ("Frame P95 (ms)", bg["p95_ms"], cg["p95_ms"], "ms"),
        ("Frame max (ms)", bg["max_ms"], cg["max_ms"], "ms"),
        ("Present/GPU (ms/f)", bg["present_ms_per_frame"], cg["present_ms_per_frame"], "ms"),
        ("Loading total (ms)", float(b["load_total_ms"]), float(c["load_total_ms"]), "ms"),
        ("Min avail VA (MiB)", float(b["env"]["min_va_avail_mb"]), float(c["env"]["min_va_avail_mb"]), "MiB"),
        ("x64 adopted pops", float(b["traffic"].get("adopted_pops", 0)), float(c["traffic"].get("adopted_pops", 0)), ""),
        ("x86 local pops", float(b["traffic"].get("local_pops", 0)), float(c["traffic"].get("local_pops", 0)), ""),
        ("remotePage posts", float(b["traffic"].get("page_remote_posts", 0)), float(c["traffic"].get("page_remote_posts", 0)), ""),
    ]
    print(f"{'Metric':<22}  {'Baseline':>12}  {'Candidate':>12}  {'Delta':>10}")
    for label, bv, cv, _unit in rows:
        print(f"{label:<22}  {bv:>12.2f}  {cv:>12.2f}  {pct_delta(bv, cv):>10}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("target", nargs="?", type=Path, help="PerfTrace .ndjson file or directory")
    ap.add_argument("--audit40", type=Path, help="Optional paired Audit40 .ndjson file or directory")
    ap.add_argument("--compare", nargs=2, metavar=("BASE", "CAND"), type=Path, help="Side-by-side A/B comparison")
    args = ap.parse_args()

    if args.compare:
        compare_reports(args.compare[0], args.compare[1])
        return 0
    if not args.target:
        ap.print_help()
        return 2
    path, records = load_records(args.target)
    print_report(path, summarize(records), args.audit40)
    return 0


if __name__ == "__main__":
    sys.exit(main())
