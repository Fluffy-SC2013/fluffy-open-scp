"""Read frame events from an existing PresentMon API 3.3 service, without starting ETW."""
import argparse
import csv
import ctypes as c
from collections import defaultdict
import math
from pathlib import Path
import statistics
import struct
import time


# IntelPresentMon/PresentMonAPI2/PresentMonAPI.h v2.5.1, API 3.3 (x64).
class Element(c.Structure):
    _fields_ = [('metric', c.c_int), ('stat', c.c_int), ('device', c.c_uint),
                ('index', c.c_uint), ('offset', c.c_uint64), ('size', c.c_uint64)]


FIELDS = [(1, 'chain'), (7, 'cpu_start_qpc'), (8, 'cpu_frame_ms'),
          (9, 'cpu_busy_ms'), (10, 'cpu_wait_ms'), (13, 'gpu_time_ms'),
          (14, 'gpu_busy_ms'), (17, 'displayed_ms')]


def check(status, phase):
    if status:
        raise RuntimeError(f'{phase}: PresentMon status {status}')


# PM_METRIC_PRESENT_START_QPC / BETWEEN_PRESENTS (PresentMon API 3.3).
PRESENT_FIELDS = [FIELDS[0], (77, 'present_qpc'), (78, 'between_presents_ms'), *FIELDS[3:]]


def capture(lib, pid, pipe, seconds, writer, stop=None, *, fields=FIELDS):
    freq = c.c_int64()
    if not c.windll.kernel32.QueryPerformanceFrequency(c.byref(freq)) or freq.value <= 0:
        raise RuntimeError('QPC frequency unavailable')
    version = c.create_string_buffer(64)
    check(lib.pmGetApiVersion(version), 'version')
    if struct.unpack_from('<HH', version) != (3, 3) or c.sizeof(c.c_void_p) != 8:
        raise ValueError('requires x64 PresentMon API 3.3')
    session, query = c.c_void_p(), c.c_void_p()
    tracked = False
    if pipe:
        check(lib.pmOpenSessionWithPipe(c.byref(session), pipe.encode('ascii')), 'session')
    else:
        check(lib.pmOpenSession(c.byref(session)), 'session')
    try:
        check(lib.pmStartTrackingProcess(session, pid), 'track')
        tracked = True
        elements = (Element * len(fields))(*(Element(i) for i, _ in fields))
        stride = c.c_uint()
        check(lib.pmRegisterFrameQuery(session, c.byref(query), elements,
                                        c.c_uint64(len(elements)), c.byref(stride)), 'query')
        if not 64 <= stride.value <= 4096 or any(
                e.size != 8 or e.offset + e.size > stride.value for e in elements):
            raise ValueError('unexpected metric layout')
        buf = c.create_string_buffer(stride.value * 512)
        writer.writerow(['pid', 'qpc_hz', 'foreground_at_poll', *(name for _, name in fields)])
        user = c.windll.user32
        user.GetForegroundWindow.restype = c.c_void_p
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline and (stop is None or not stop.is_set()):
            count = c.c_uint(512)
            check(lib.pmConsumeFrames(query, pid, buf, c.byref(count)), 'consume')
            if count.value > 512:
                raise ValueError('frame overflow')
            owner = c.c_uint()
            user.GetWindowThreadProcessId(c.c_void_p(user.GetForegroundWindow()), c.byref(owner))
            for i in range(count.value):
                values = [struct.unpack_from('<Q' if j < 2 else '<d', buf,
                                             i * stride.value + e.offset)[0]
                          for j, e in enumerate(elements)]
                writer.writerow([pid, freq.value, int(owner.value == pid), *values])
            if count.value < 512:
                time.sleep(.05)
    finally:
        if query:
            lib.pmFreeFrameQuery(query)
        if tracked:
            lib.pmStopTrackingProcess(session, pid)
        lib.pmCloseSession(session)


def tail_stats(ordered):
    # Nearest-rank P99. Low FPS uses the mean duration of the slowest 1%.
    n = len(ordered)
    low = 1000/statistics.mean(ordered[-math.ceil(n/100):]) if n >= 100 else None
    return dict(p99_ms=round(ordered[math.ceil(n*.99)-1], 3),
                one_percent_low_fps=round(low, 2) if low is not None else None)


def report(rows):
    groups = defaultdict(list)
    for row in rows:
        groups[(row['pid'], row['chain'], int(row['qpc_hz']))].append(row)
    for (pid, chain, hz), events in groups.items():
        if len(events) < 2:
            continue
        stamps = [int(r['cpu_start_qpc']) for r in events]
        if hz <= 0 or stamps[0] <= 0 or any(a >= b for a, b in zip(stamps, stamps[1:])):
            raise ValueError('invalid or nonmonotonic frame timestamps')
        ms = [(b-a)*1000/hz for a, b in zip(stamps, stamps[1:])]
        frame = [float(r['cpu_frame_ms']) for r in events[:-1]]
        if not all(math.isfinite(v) and v > 0 for v in frame):
            raise ValueError('invalid CPU frame time')
        busy = [float(r['gpu_busy_ms']) for r in events]
        busy = [x for x in busy if math.isfinite(x) and x >= 0]
        displayed = [float(r['displayed_ms']) for r in events]
        displayed = [x for x in displayed if math.isfinite(x) and x > 0]
        yield dict(pid=pid, chain=chain, qpc_hz=hz, **tail_stats(sorted(ms)), intervals=len(ms), span_s=round(sum(ms)/1000, 3),
                   foreground_samples=sum(int(r['foreground_at_poll']) for r in events),
                   gpu_busy_median_ms=round(statistics.median(busy), 3) if busy else None,
                   display_samples=len(displayed),
                   displayed_fps=round(1000/statistics.mean(displayed), 2) if displayed else None,
                   interval_fps=round(1000/statistics.mean(ms), 2),
                   median_ms=round(statistics.median(ms), 3),
                   p95_ms=round(sorted(ms)[math.ceil(len(ms)*.95)-1], 3),
                   over_50ms=sum(v > 50 for v in ms),
                   max_ms=round(max(ms), 3),
                   timing_mismatches=sum(abs(a-b) > .1 for a, b in zip(ms, frame)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('csv', type=Path)
    parser.add_argument('--pid', type=int)
    parser.add_argument('--api', type=Path, help='trusted PresentMonAPI2.dll')
    parser.add_argument('--pipe', help='existing local service control pipe')
    parser.add_argument('--seconds', type=int, choices=range(3, 61), default=15)
    args = parser.parse_args()
    if args.api or args.pid is not None:
        if not args.api or not args.pid or not 0 < args.pid < 2**32:
            parser.error('supply both --api and --pid')
        if args.pipe and not args.pipe.startswith('\\\\.\\pipe\\'):
            parser.error('expected a local pipe')
        lib = c.CDLL(str(args.api.resolve(strict=True)))
        with args.csv.open('x', newline='', encoding='ascii') as out:
            capture(lib, args.pid, args.pipe, args.seconds, csv.writer(out))
    with args.csv.open(newline='', encoding='ascii') as source:
        results = list(report(csv.DictReader(source)))
    if not results:
        raise SystemExit('no frame intervals captured')
    for result in results:
        print(result)
