"""Describe sampled thread states and PresentMon metrics separately."""
from bisect import bisect_left
from collections import Counter
import math
from statistics import median


def metrics(rows, counters):
    def metric(group, key):
        values = []
        for row in group:
            try:
                value = float(row.get(key, ''))
            except (TypeError, ValueError):
                continue
            if math.isfinite(value) and value >= 0:
                values.append(value)
        return dict(samples=len(values), median=round(median(values), 3) if values else None)

    result = {}
    # These are fields of the corresponding PresentMon record. They do not
    # identify the window thread or time spent executing simulation code.
    hz = int(rows[0]['qpc_hz'])
    for long, name in [(False, 'at_most_50ms'), (True, 'over_50ms')]:
        group = [r for prev, r in zip(rows,rows[1:])
                 if ((int(r['present_qpc'])-int(prev['present_qpc']))*1000 > 50*hz) == long]
        result[name] = dict(records=len(group), **{
            k: metric(group, k) for k in ('cpu_busy_ms', 'cpu_wait_ms', 'gpu_busy_ms')})
    windows = [r['window'] for r in counters if r.get('window')]
    result['window_threads'] = [
        dict(tid=tid, **{key: metric([w for w in windows if w['tid'] == tid], key)
                         for key in ('cpu', 'user', 'kernel', 'switches')})
        for tid in sorted({w['tid'] for w in windows})]
    return result


def correlate(samples, events, counters, start, end):
    """Only include snapshots whose entire acquisition fits between two Presents."""
    rows = [r for r in events if start <= int(r['present_qpc']) < end]
    if len(rows) < 2 or not samples:
        raise ValueError('missing thread or Present data')
    pid, hz = int(rows[0]['pid']), int(rows[0]['qpc_hz'])
    starts = {r['start'] for r in counters if r.get('pid') == pid and r.get('hz') == hz
              and r.get('begin', end) < end and r.get('end', start) > start and 'start' in r}
    if len(starts) != 1 or hz <= 0:
        raise ValueError('missing or ambiguous process identity')
    tid = samples[0]['tid']
    born = samples[0]['thread_start']
    if tid <= 0 or born <= 0 or samples[0]['role'] not in ('window', 'selected'):
        raise ValueError('invalid thread identity')
    if samples[0]['role'] == 'window':
        owners = {r['window']['tid'] for r in counters if r.get('window') and
                  r.get('pid') == pid and r['begin'] < end and r['end'] > start}
        if owners != {tid}:
            raise ValueError('window thread mismatch')
    times = [int(r['present_qpc']) for r in rows]
    buckets = [[] for _ in times[1:]]
    previous = -1
    acquisition = []
    for s in samples:
        if (s['pid'] != pid or s['start'] not in starts or s['hz'] != hz or
                s['tid'] != tid or s['thread_start'] != born or s['role'] != samples[0]['role']
                or not previous <= s['begin'] <= s['end']):
            raise ValueError('mixed or discontinuous thread snapshots')
        previous = s['end']
        if start <= s['begin'] <= s['end'] < end:
            acquisition.append((s['end']-s['begin'])*1000/hz)
        index = bisect_left(times, s['end']) - 1
        if 0 <= index < len(buckets) and s['begin'] >= times[index]:
            buckets[index].append(s)
    if not acquisition:
        raise ValueError('no aligned thread snapshots')
    result = dict(tid=tid, role=samples[0]['role'], long_intervals=[],
                  acquired=len(acquisition), retained=sum(map(len,buckets)),
                  query_median_ms=round(median(acquisition),3),
                  query_max_ms=round(max(acquisition),3))
    groups = {False: [], True: []}
    for a,b,items in zip(times,times[1:],buckets):
        long = (b-a)*1000 > 50*hz
        groups[long].append(items)
        if long:
            points = [a] + [s['end'] for s in items] + [b]
            result['long_intervals'].append(dict(start_qpc=a, end_qpc=b,
                max_gap_ms=round(max(y-x for x,y in zip(points, points[1:]))*1000/hz,3),
                states=dict(Counter(s['state'] for s in items))))
    for long, key in [(True,'over_50ms'),(False,'at_most_50ms')]:
        flat = [s for part in groups[long] for s in part]
        result[key] = dict(intervals=len(groups[long]), sampled_intervals=sum(map(bool,groups[long])),
                           states=dict(Counter(s['state'] for s in flat)),
                           wait_reasons=dict(Counter(s['reason'] for s in flat if s['state']=='Wait')))
    if not any(buckets):
        raise ValueError('no aligned thread snapshots')
    return result
