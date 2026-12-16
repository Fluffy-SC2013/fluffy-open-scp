"""Compare aligned sequence ranges. Present cadence never substitutes for geometry."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
from thread_report import correlate, metrics


def summarize(events, counters, start, end, draws=None):
    rows = [r for r in events if start <= int(r['present_qpc']) < end]
    if len(rows) < 2 or len({(r['chain'], r['pid'], r['qpc_hz']) for r in rows}) != 1:
        raise ValueError('missing or mixed Present stream')
    hz = int(rows[0]['qpc_hz'])
    if hz <= 0:
        raise ValueError("invalid QPC frequency")
    stamps = [int(r['present_qpc']) for r in rows]
    intervals = [(b-a)*1000/hz for a, b in zip(stamps, stamps[1:])]
    if any(ms <= 0 or abs(ms-float(r['between_presents_ms'])) > .1
           or not math.isfinite(float(r['between_presents_ms']))
           for ms, r in zip(intervals, rows[1:])):
        raise ValueError('incomplete Present series')
    intervals.sort()
    samples = [r for r in counters if str(r.get('pid')) == rows[0]['pid']
               and r.get('hz') == hz and start <= r['begin'] < r['end'] <= end]
    def utilization(key):
        values = [s[key] for s in samples if s.get(key) is not None and 0 <= s[key] <= 101]
        return round(median(values), 2) if values else None
    return dict(activity=metrics(rows, samples), intervals=len(intervals), foreground=all(r['foreground_at_poll']=='1' for r in rows),
                geometry_hz=None if draws is None else round(draws*hz/(end-start), 2),
                max_ms=round(intervals[-1], 3),
                over_50ms=sum(x > 50 for x in intervals),
                over_100ms=sum(x > 100 for x in intervals),
                over_300ms=sum(x > 300 for x in intervals),
                median_ms=round(median(intervals), 3),
                p95_ms=round(intervals[math.ceil(.95*len(intervals))-1], 3),
                p99_ms=round(intervals[math.ceil(.99*len(intervals))-1], 3),
                hottest_thread_pct=utilization('cpu'), busiest_3d_pct=utilization('gpu'))


def simulation(clip, events):
    """Bracket long Present intervals by the enclosing game observations."""
    from bisect import bisect_left, bisect_right
    stamps = [r['benchmark']['qpc'] for r in clip]
    ticks = [r['tick'] for r in clip]
    if (len(clip) < 2 or any(type(x) is not int or x < 0 for x in stamps + ticks)
            or any(a >= b for a, b in zip(stamps, stamps[1:]))
            or any(a > b for a, b in zip(ticks, ticks[1:]))
            or any(b['sequence'] != a['sequence']+1 for a,b in zip(clip,clip[1:]))):
        raise ValueError('invalid game clock, sequence or tick reset')
    # summarize has validated continuity, chain, PID and frequency.
    rows = [r for r in events if stamps[0] <= int(r['present_qpc']) < stamps[-1]]
    hz = int(rows[0]['qpc_hz'])
    durations = [b-a for a,b in zip(stamps, stamps[1:])]
    elapsed = (stamps[-1]-stamps[0])/hz
    tails = []
    windows = {'advanced': [0, 0], 'unchanged': [0, 0]}
    for a,b in zip(rows, rows[1:]):
        begin, end = int(a['present_qpc']), int(b['present_qpc'])
        ms = (end-begin)*1000/hz
        left = bisect_right(stamps,begin)-1
        right = bisect_left(stamps,end)
        group = windows['advanced' if ticks[right] > ticks[left] else 'unchanged']
        group[0] += 1
        if ms <= 50:
            continue
        group[1] += 1
        tails.append(dict(present_ms=round(ms,3), start_qpc=begin, end_qpc=end,
                          sequence=[clip[left]['sequence'],clip[right]['sequence']],
                          tick_window=[ticks[left],ticks[right]],
                          window_ms=round((stamps[right]-stamps[left])*1000/hz,3)))
    vehicles = [r.get('transport',{}).get('vehicles',{}).get('total') for r in clip]
    return dict(seconds=round(elapsed,6), tick_delta=ticks[-1]-ticks[0],
                ticks_per_second=round((ticks[-1]-ticks[0])/elapsed,3),
                sample_gap_max_ms=round(max(durations)*1000/hz,3),
                tick_windows={key: dict(intervals=count, over_50ms=slow)
                              for key, (count, slow) in windows.items()},
                vehicle_samples=sum(type(v) is int and v >= 0 for v in vehicles),
                samples=len(clip),
                vehicles_median=median(vehicles) if all(type(v) is int and v>=0 for v in vehicles) else None,
                long_present_windows=tails)


def compare(stem, replay, first, stop, threads=None):
    def read(path):
        with path.open(encoding='utf-8-sig') as f:
            return list(csv.DictReader(f))
    def lines(path):
        with path.open(encoding='utf-8-sig') as f:
            return [json.loads(s) for s in f]
    source = lines(stem.with_suffix('.graphics.jsonl'))
    if not 0 <= first < stop < len(source):
        raise ValueError('invalid range')
    clip = source[first:stop+1]
    sizes = {tuple(r['benchmark']['size']) for r in clip}
    if len(sizes) != 1:
        raise ValueError('client size changed')
    result = dict(sequence=[first,stop], size=sizes.pop(), tick=[clip[0]['tick'],clip[-1]['tick']],
                  pose_changes=sum(bool(r.get('pose_changed')) for r in clip[1:]))
    for label, path in [('game',stem), ('replay',replay)]:
        if not path:
            continue
        draws = None
        if label == 'game':
            start, end = [r['benchmark']['qpc'] for r in (clip[0],clip[-1])]
        else:
            frames = [r for r in read(path.with_suffix('.csv'))
                      if first < int(r['sequence']) <= stop+1]
            marks = {}
            for r in frames:
                i = int(r['sequence'])-1
                if (int(r['tick']) != source[i]['tick'] or
                        (int(r['width']),int(r['height'])) != result['size']):
                    raise ValueError('replay mismatch')
                marks.setdefault(i,int(r['qpc']))
            if len(marks) != len(clip):
                raise ValueError('incomplete replay')
            start, end = marks[first], marks[stop]
            draws = sum(int(r['geometry']) for r in frames if int(r['qpc']) < end)
        events = read(path.with_suffix('.present'))
        counters = lines(path.with_suffix('.counters'))
        result[label] = summarize(events, counters, start, end, draws)
        if label == 'game':
            result['simulation'] = simulation(clip, events)
            if threads:
                samples = read(threads)
                for row in samples:
                    for key in ('pid','start','tid','thread_start','hz','begin','end'):
                        row[key] = int(row[key])
                result['thread'] = correlate(samples, events, counters, start, end)
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stem', type=Path)
    parser.add_argument('first', type=int)
    parser.add_argument('stop', type=int)
    parser.add_argument('--replay', type=Path)
    parser.add_argument('--threads', type=Path)
    print(json.dumps(compare(**vars(parser.parse_args())), indent=2))
