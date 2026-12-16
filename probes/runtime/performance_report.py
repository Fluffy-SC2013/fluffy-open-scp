"""Summarize separate performance observations without assuming synchronized clocks."""
import argparse
import csv
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

import retail_frames
from frame_pilot.report import windows


def rows(path):
    with path.open(encoding='utf-8-sig', newline='') as f:
        yield from csv.DictReader(f)


def ticks(path):
    with path.open(encoding='utf-8-sig', newline='') as f:
        points = [tuple(map(int, line)) for line in csv.reader(f)]
    if len(points) < 2:
        raise ValueError('need two tick samples')
    previous = None
    for t, value in points:
        if t < 0 or not 0 <= value < 2**32 or (previous and (
                previous[0] >= t or previous[1] > value)):
            raise ValueError('invalid tick series or counter reset')
        previous = t, value
    duration = (points[-1][0] - points[0][0]) / 1e9
    delta = points[-1][1] - points[0][1]
    return dict(samples=len(points), seconds=duration, delta=delta,
                ticks_per_second=round(delta / duration, 3))


def process_samples(path, pid):
    records = list(rows(path))
    if not records or any(int(r['pid']) != pid for r in records):
        raise ValueError('empty CPU capture or PID mismatch')
    def number(value):
        x = float(value.replace(',', '.'))
        if not math.isfinite(x) or x < 0:
            raise ValueError('invalid CPU sample')
        return x

    peaks = [number(r['peak_pct']) for r in records if r['peak_pct']]
    return dict(pid=pid, samples=len(records),
                foreground_samples=sum(int(r['foreground']) for r in records),
                process_median_pct=statistics.median(number(r['process_pct']) for r in records),
                peak_thread_samples=len(peaks),
                peak_thread_median_pct=statistics.median(peaks) if peaks else None,
                max_working_set_bytes=max(int(r['working_set_bytes']) for r in records))


def counters(path):
    # Legacy Vegas captures use different names for the selected thread.
    groups = defaultdict(list)
    for r in rows(path):
        if 'top' in r:
            field = 'top'
        elif 'thread' in r:
            field = 'thread'
        elif 'user' in r:
            field = 'cpu'
        else:
            raise ValueError('unrecognized counter schema')
        cpu, gpu = float(r[field]), float(r['gpu'])
        if not all(math.isfinite(x) and x >= 0 for x in (cpu, gpu)):
            raise ValueError('invalid counter')
        groups[r['tid']].append((cpu, gpu))
    return [dict(tid=k, samples=len(v),
                 thread_pct=round(statistics.mean(x for x, _ in v), 2),
                 gpu_engine_pct=round(statistics.mean(y for _, y in v), 2))
            for k, v in groups.items()]


def frames(path, pid):
    with path.open(encoding='utf-8-sig', newline='') as f:
        reader = csv.DictReader(f)
        if 'qpc_hz' in (reader.fieldnames or []):
            return list(retail_frames.report(r for r in reader if int(r['pid']) == pid))
        groups = defaultdict(list)
        for r in reader:
            if int(r['ProcessID']) != pid:
                continue
            ms = float(r['MsBetweenPresents'])
            if not math.isfinite(ms) or ms < 0:
                raise ValueError('invalid Present interval')
            if ms:
                groups[r['SwapChainAddress']].append(ms)
    results = []
    for chain, values in groups.items():
        v = sorted(values)
        results.append(dict(pid=pid, chain=chain, intervals=len(v),
                            present_fps=round(1000/statistics.mean(v), 2),
                            median_ms=statistics.median(v),
                            p95_ms=v[math.ceil(.95*len(v))-1],
                            over_50ms=sum(x > 50 for x in v),
                            **retail_frames.tail_stats(v)))
    return results


def load_times(marks):
    enter, visible, ready = marks
    if not 0 <= enter < visible < ready:
        raise ValueError('expected enter < visible < ready')
    return dict(visible_ms=round((visible-enter)/1e6, 3),
                ready_ms=round((ready-enter)/1e6, 3),
                visible_to_ready_ms=round((ready-visible)/1e6, 3))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('scenario')
    parser.add_argument('--pid', type=int)
    for key in ('frames', 'ticks', 'pilot', 'load', 'counters', 'cpu'):
        parser.add_argument('--'+key, type=Path)
    a = parser.parse_args()
    if (a.frames or a.pilot or a.cpu) and (not a.pid or a.pid < 1):
        parser.error('positive --pid required for frames, pilot or cpu')
    data = {}
    if a.cpu:
        data['cpu'] = process_samples(a.cpu, a.pid)
    if a.frames:
        data['frames'] = frames(a.frames, a.pid)
    if a.ticks:
        data['ticks'] = ticks(a.ticks)
    if a.counters:
        data['counters'] = counters(a.counters)
    if a.pilot:
        with a.pilot.open(encoding='utf-8', errors='replace') as f:
            data['pilot'] = list(windows(f, a.pid))
    if a.load:
        with a.load.open(encoding='utf-8') as f:
            marks = json.load(f)
        if a.pid is not None and marks['pid'] != a.pid:
            parser.error('load PID mismatch')
        data['load'] = dict(pid=marks['pid'], **load_times(marks['marks_ns']))
        if 'samples' in marks:
            from load_phases import phases
            data['load']['phases'] = phases(marks['marks_ns'], marks['samples'])
    if not data or not all(data.values()):
        parser.error('missing samples for requested source or PID')
    print(json.dumps(dict(scenario=a.scenario, observations=data,
                          files={k: getattr(a, k).name for k in data}),
                     allow_nan=False, indent=2))


if __name__ == '__main__':
    main()
