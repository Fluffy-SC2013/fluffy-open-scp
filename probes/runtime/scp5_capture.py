"""Collect QPC-aligned PresentMon events and Windows CPU/GPU counters."""
import csv
import ctypes
from pathlib import Path
import subprocess
import argparse
import retail_frames


def sample(pid, name, prefix, api, seconds, pipe):
    tool = Path(__file__).with_name('live_counters.ps1')
    with prefix.with_suffix('.counters').open('xb') as counters, \
            prefix.with_suffix('.present').open('x', newline='', encoding='ascii') as events:
        worker = subprocess.Popen(['powershell.exe', '-NoProfile', '-File', str(tool),
                                   '-ProcessName', name, '-ProcessId', str(pid)],
                                  stdout=counters, stdin=subprocess.DEVNULL,
                                  creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            retail_frames.capture(ctypes.CDLL(str(api.resolve(strict=True))), pid, pipe,
                                  seconds, csv.writer(events), fields=retail_frames.PRESENT_FIELDS)
        finally:
            worker.terminate()
            worker.wait()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pid', type=int)
    parser.add_argument('name', choices=['SimCity', 'city_present'])
    parser.add_argument('prefix', type=Path)
    parser.add_argument('api', type=Path)
    parser.add_argument('--seconds', type=int, choices=range(3, 121), default=60)
    parser.add_argument('--pipe', default=None)
    args = parser.parse_args()
    sample(**vars(args))
