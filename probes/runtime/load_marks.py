"""Mark entry, first city view and control with Ctrl+Alt+F8 in the foreground game."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import time

from performance_report import load_times


def foreground_pid(user):
    pid = w.DWORD()
    user.GetWindowThreadProcessId(user.GetForegroundWindow(), c.byref(pid))
    return pid.value


def capture(pid, timeout, counters=None, samples=None):
    user = c.WinDLL('user32', use_last_error=True)
    user.GetForegroundWindow.restype = w.HWND
    user.GetWindowThreadProcessId.argtypes = (w.HWND, c.POINTER(w.DWORD))
    msg = w.MSG()
    marks = []
    next_poll = 0
    deadline = time.monotonic() + timeout
    # WM_HOTKEY, MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, VK_F8.
    if not user.RegisterHotKey(None, 1, 0x4003, 0x77):
        raise c.WinError(c.get_last_error())
    try:
        print(__doc__, flush=True)
        while time.monotonic() < deadline:
            if counters and marks and time.monotonic() >= next_poll:
                samples.append(counters.sample(foreground_pid(user) == pid))
                next_poll = time.monotonic() + .05
            if not user.PeekMessageW(c.byref(msg), None, 0x312, 0x312, 1):
                time.sleep(.005)
                continue
            if msg.message != 0x312 or msg.wParam != 1 or foreground_pid(user) != pid:
                continue
            if counters:
                samples.append(counters.sample(True))
                marks.append(samples[-1]["ns"])
                next_poll = time.monotonic() + .05
            else:
                marks.append(time.monotonic_ns())
            print(len(marks), flush=True)
            if len(marks) == 3:
                return marks
        raise TimeoutError('incomplete manual marks')
    finally:
        user.UnregisterHotKey(None, 1)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('pid', type=int)
    p.add_argument('output', type=Path)
    p.add_argument('--timeout', type=int, default=300)
    p.add_argument('--process', action='store_true', help='collect process CPU and I/O between marks')
    a = p.parse_args()
    if not 0 < a.pid < 2**32 or not 1 <= a.timeout <= 900 or a.output.exists():
        p.error('expected a PID, 1..900 s timeout and new output path')
    from load_phases import ProcessCounters, phases
    samples = []
    counters = ProcessCounters(a.pid) if a.process else None
    try:
        marks = capture(a.pid, a.timeout, counters, samples)
    finally:
        if counters:
            counters.close()
    result = dict(pid=a.pid, marks_ns=marks, **load_times(marks))
    if samples:
        result["phases"] = phases(marks, samples)
        result["samples"] = samples
    with a.output.open('x', encoding='utf-8') as f:
        json.dump(result, f)
    print({k:v for k,v in result.items() if k!="samples"})
