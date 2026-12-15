"""Compare aligned sequence ranges. Present cadence never substitutes for geometry."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median


def summarize(events, counters, start, end, draws=None):
    rows = [r for r in events if start <= int(r['present_qpc']) < end]
    if len(rows) < 2 or len({(r['chain'], r['pid'], r['qpc_hz']) for r in rows}) != 1:
        raise ValueError('missing or mixed Present stream')
    hz = int(rows[0]['qpc_hz'])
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
    return dict(intervals=len(intervals), foreground=all(r['foreground_at_poll']=='1' for r in rows),
                geometry_hz=None if draws is None else round(draws*hz/(end-start), 2),
                median_ms=round(median(intervals), 3),
                p95_ms=round(intervals[math.ceil(.95*len(intervals))-1], 3),
                p99_ms=round(intervals[math.ceil(.99*len(intervals))-1], 3),
                hottest_thread_pct=utilization('cpu'), busiest_3d_pct=utilization('gpu'))


def compare(stem, replay, first, stop):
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
        result[label] = summarize(read(path.with_suffix('.present')),
                                  lines(path.with_suffix('.counters')), start, end, draws)
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stem', type=Path)
    parser.add_argument('first', type=int)
    parser.add_argument('stop', type=int)
    parser.add_argument('--replay', type=Path)
    print(json.dumps(compare(**vars(parser.parse_args())), indent=2))
