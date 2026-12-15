"""Single-use retail capture trigger. Launch before the game, never elevate here."""
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import time


def wait_for_game(executable, timeout=900, *, api=None):
    """Ctrl+Alt+F9 while the requested game is foreground. No input injection."""
    api = api or Windows()
    deadline = time.monotonic() + timeout
    api.register()
    try:
        while time.monotonic() < deadline:
            if api.triggered():
                target = api.foreground()
                if target and target[2] == Path(executable):
                    return target[:2]
            time.sleep(.05)
        raise TimeoutError('capture trigger expired')
    finally:
        api.unregister()


class Windows:
    def __init__(self):
        self.user = c.WinDLL('user32', use_last_error=True)
        self.kernel = c.WinDLL('kernel32', use_last_error=True)
        self.user.GetForegroundWindow.restype = w.HWND
        self.user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
        self.kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
        self.kernel.OpenProcess.restype = w.HANDLE
        self.kernel.QueryFullProcessImageNameW.argtypes = [
            w.HANDLE, w.DWORD, w.LPWSTR, c.POINTER(w.DWORD)]
        self.kernel.CloseHandle.argtypes = [w.HANDLE]

    def register(self):
        if not self.user.RegisterHotKey(None, 1, 0x4003, 0x78):
            raise c.WinError(c.get_last_error())

    def unregister(self):
        self.user.UnregisterHotKey(None, 1)

    def triggered(self):
        msg = w.MSG()
        return self.user.PeekMessageW(c.byref(msg), None, 0x312, 0x312, 1) and msg.wParam == 1

    def foreground(self):
        hwnd = self.user.GetForegroundWindow()
        pid = w.DWORD()
        if not hwnd or not self.user.GetWindowThreadProcessId(hwnd, c.byref(pid)):
            return None
        handle = self.kernel.OpenProcess(0x1000, False, pid.value)
        if not handle:
            return None
        try:
            size = w.DWORD(32768)
            path = c.create_unicode_buffer(size.value)
            if self.kernel.QueryFullProcessImageNameW(handle, 0, path, c.byref(size)):
                return pid.value, hwnd, Path(path.value)
        finally:
            self.kernel.CloseHandle(handle)
