"""Read-only process telemetry around manual city load markers."""
import ctypes as c
from ctypes import wintypes as w
import time


class ProcessCounters:
    def __init__(self, pid):
        self.api = c.WinDLL("kernel32", use_last_error=True)
        self.api.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
        self.api.OpenProcess.restype = w.HANDLE
        self.api.GetProcessTimes.argtypes = [w.HANDLE] + [c.POINTER(c.c_ulonglong)] * 4
        self.api.GetProcessIoCounters.argtypes = [w.HANDLE, c.POINTER(c.c_ulonglong)]
        self.api.CloseHandle.argtypes = [w.HANDLE]
        self.api.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
        self.api.WaitForSingleObject.restype = w.DWORD
        # SYNCHRONIZE + PROCESS_QUERY_LIMITED_INFORMATION, held across all marks.
        self.handle = self.api.OpenProcess(0x101000, False, pid)
        if not self.handle:
            raise c.WinError(c.get_last_error())

    def close(self):
        self.api.CloseHandle(self.handle)

    def sample(self, foreground):
        times = [c.c_ulonglong() for _ in range(4)]
        io = (c.c_ulonglong * 6)()
        if not self.api.GetProcessTimes(self.handle, *(c.byref(t) for t in times)):
            raise c.WinError(c.get_last_error())
        if not self.api.GetProcessIoCounters(self.handle, io):
            raise c.WinError(c.get_last_error())
        if self.api.WaitForSingleObject(self.handle, 0) != 258:
            raise RuntimeError("observed process exited or unavailable")
        return dict(ns=time.monotonic_ns(), created=times[0].value,
                    cpu_100ns=times[2].value + times[3].value,
                    reads=io[0], read_bytes=io[3], foreground=foreground)


def phases(marks, samples):
    if len(marks) != 3 or not 2 <= len(samples) <= 20000:
        raise ValueError("incomplete load observations")
    fields = ("ns", "created", "cpu_100ns", "reads", "read_bytes")
    previous = None
    indices = {}
    for i, s in enumerate(samples):
        if (any(type(s.get(k)) is not int or s[k] < 0 for k in fields)
                or type(s.get("foreground")) is not bool or not s["created"]):
            raise ValueError("invalid process counters")
        if previous and (previous["created"] != s["created"] or previous["ns"] >= s["ns"]
                         or any(previous[k] > s[k] for k in fields[2:])):
            raise ValueError("process changed or counters reset")
        indices[s["ns"]] = i
        previous = s
    if not (marks[0] < marks[1] < marks[2] and marks[0] == samples[0]["ns"]
            and marks[2] == samples[-1]["ns"] and marks[1] in indices):
        raise ValueError("load marks do not match samples")
    result = {}
    for name, start, end in zip(("enter_to_visible", "visible_to_ready"), marks, marks[1:]):
        part = samples[indices[start]:indices[end]+1]
        a, b = part[0], part[-1]
        cpu_ns = (b["cpu_100ns"] - a["cpu_100ns"]) * 100
        result[name] = dict(wall_ms=round((end-start)/1e6, 3),
                            process_cpu_ms=round(cpu_ns/1e6, 3),
                            mean_busy_cores=round(cpu_ns/(end-start), 3),
                            read_ops=b["reads"]-a["reads"],
                            read_bytes=b["read_bytes"]-a["read_bytes"],
                            foreground_all=all(s["foreground"] for s in part),
                            max_gap_ms=round(max(y["ns"]-x["ns"] for x,y in zip(part,part[1:]))/1e6,3))
    first = next(((a,b) for a,b in zip(samples,samples[1:])
                  if b["read_bytes"] > a["read_bytes"]), None)
    result["first_process_read_window_ms"] = (
        [round((s["ns"]-marks[0])/1e6, 3) for s in first] if first else None)
    return result
