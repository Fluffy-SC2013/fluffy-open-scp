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


def capture(pid, timeout):
    user = c.WinDLL('user32', use_last_error=True)
    user.GetForegroundWindow.restype = w.HWND
    user.GetWindowThreadProcessId.argtypes = (w.HWND, c.POINTER(w.DWORD))
    msg = w.MSG()
    marks = []
    deadline = time.monotonic() + timeout
    # WM_HOTKEY, MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, VK_F8.
    if not user.RegisterHotKey(None, 1, 0x4003, 0x77):
        raise c.WinError(c.get_last_error())
    try:
        print(__doc__, flush=True)
        while time.monotonic() < deadline:
            if not user.PeekMessageW(c.byref(msg), None, 0x312, 0x312, 1):
                time.sleep(.005)
                continue
            if msg.message != 0x312 or msg.wParam != 1 or foreground_pid(user) != pid:
                continue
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
    a = p.parse_args()
    if not 0 < a.pid < 2**32 or not 1 <= a.timeout <= 900 or a.output.exists():
        p.error('expected a PID, 1..900 s timeout and new output path')
    marks = capture(a.pid, a.timeout)
    result = dict(pid=a.pid, marks_ns=marks, **load_times(marks))
    with a.output.open('x', encoding='utf-8') as f:
        json.dump(result, f)
    print(result)
