"""Print each complete frame window for one process, preserving capture order."""
import argparse
from pathlib import Path


def windows(lines, pid):
    for line in lines:
        if not line.startswith('sdk-present-v1 pid=') or not line.endswith('\n'):
            continue
        row = {key: int(value) for key, value in
               (field.split('=', 1) for field in line.split()[1:])}
        if row['pid'] != pid:
            continue
        hz = row['hz']
        n = row['frames']
        if hz <= 0 or n != 120 or row['active'] not in (0, 1) or min(row.values()) < 0:
            raise ValueError('invalid frame window')
        yield dict(end_qpc=row['end'], active=row['active'],
                   outside_ms=round(1000 * row['outside'] / hz / n, 3),
                   present_ms=round(1000 * row['present'] / hz / n, 3),
                   max_outside_ms=round(1000 * row['max_outside'] / hz, 3),
                   max_present_ms=round(1000 * row['max_present'] / hz, 3),
                   slow=row['slow'], slow_present=row['slow_present'],
                   slow_outside=row['slow_outside'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=Path)
    parser.add_argument('pid', type=int)
    args = parser.parse_args()
    with args.log.open(encoding='utf-8', errors='replace') as source:
        rows = list(windows(source, args.pid))
    if not rows:
        raise SystemExit('no complete frame windows for this PID')
    for item in rows:
        print(item)
