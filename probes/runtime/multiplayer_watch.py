"""Offline-friendly Windows process telemetry. Run at the multiplayer menu."""
import ctypes as c
from ctypes import wintypes as w
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/dynamic/ui-observer"))
from eawebkit_runtime import MemoryRegion, Reader


class Memory(c.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (key, c.c_size_t) for key in (
            "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged",
            "nonpaged", "pagefile", "peak_pagefile", "private")]


def tcp(pid):
    # Preserve every matching TCP row, excluding remote addresses.
    rows = []
    for family, fmt, fields in [(2, "<6I", (0, 2, 4, 5)), (23, "<14I", (12, 5, 11, 13))]:
        size = w.DWORD()
        data = None
        while True:
            rc = c.windll.iphlpapi.GetExtendedTcpTable(data, c.byref(size), False, family, 5, 0)
            if rc != 122:
                break
            data = c.create_string_buffer(size.value)
        if rc:
            raise c.WinError(rc)
        count = struct.unpack_from("<I", data)[0]
        for i in range(count):
            row = struct.unpack_from(fmt, data, 4 + i * struct.calcsize(fmt))
            state, local, remote, owner = (row[j] for j in fields)
            if owner == pid:
                rows.append([4 if family == 2 else 6, state, socket.ntohs(local & 65535),
                             socket.ntohs(remote & 65535)])
    return sorted(rows)


def memory_layout(reader):
    # Query the x86 address space without touching or paging in its contents.
    addr = 0
    info = MemoryRegion()
    while addr < 2**32:
        if not reader.k.VirtualQueryEx(reader.handle, addr, c.byref(info), c.sizeof(info)):
            if c.get_last_error() == 87 and addr >= 0x7fff0000:
                return
            raise c.WinError(c.get_last_error())
        base = info.BaseAddress or 0
        if base + info.RegionSize <= addr:
            raise RuntimeError("Invalid region size")
        if info.State != 0x10000:
            yield [base, info.RegionSize, info.State, info.Type, info.Protect]
        addr = base + info.RegionSize


def sample(reader, pid):
    handle = w.HANDLE(reader.handle)
    mem = Memory()
    mem.cb = c.sizeof(mem)
    times = (c.c_uint64 * 4)()
    io = (c.c_uint64 * 6)()
    k = reader.k
    if not (k.GetProcessTimes(handle, *[c.byref(times, i * 8) for i in range(4)])
            and k.GetProcessIoCounters(handle, c.byref(io))
            and k.K32GetProcessMemoryInfo(handle, c.byref(mem), mem.cb)):
        raise c.WinError(c.get_last_error())
    result = dict(cpu_ms=(times[2] + times[3]) / 10000, working_set=mem.ws,
                  private_bytes=mem.private, page_faults=mem.faults,
                  read_ops=io[0], write_ops=io[1], read_bytes=io[3], write_bytes=io[4])
    try:
        result["tcp"] = tcp(pid)
    except OSError as exc:
        result["tcp_error"] = exc.winerror
    return result


class LimitedReader:
    def __init__(self, pid):
        self.k = c.WinDLL("kernel32", use_last_error=True)
        self.k.OpenProcess.restype = w.HANDLE
        self.handle = self.k.OpenProcess(0x1000, False, pid)
        if not self.handle:
            raise c.WinError(c.get_last_error())
        name = c.create_unicode_buffer(32768)
        size = w.DWORD(len(name))
        if not self.k.QueryFullProcessImageNameW(w.HANDLE(self.handle), 0, name, c.byref(size)):
            error = c.get_last_error()
            self.close()
            raise c.WinError(error)
        self.modules = [{"name": Path(name.value).name}]

    def close(self):
        self.k.CloseHandle(w.HANDLE(self.handle))


def capture(pid, base, seconds=300, clock=time.monotonic, sleep=time.sleep, test=False):
    try:
        reader = Reader(pid)
        limited = False
    except PermissionError:
        reader = LimitedReader(pid)
        limited = True
    try:
        expected = Path(sys.executable).name if test and pid == os.getpid() else "SimCity.exe"
        if not reader.modules or reader.modules[0]["name"].lower() != expected.lower():
            raise ValueError("Unexpected executable")
        directory = base / (datetime.now().strftime("%H%M%S-%f") + "-" + str(pid))
        directory.mkdir(parents=True, exist_ok=False)
        print(directory, flush=True)
        summary = dict(pid=pid, limited_query=limited, seconds=seconds, samples=0, missed=0, tcp_errors=0,
                       status="interrupted", test=test,
                       layout_columns=["base", "size", "state", "type", "protection"],
                       tcp_columns=["ip_version", "state", "local_port", "remote_port"])
        start = clock()
        slot = 0
        last_layout = -1
        try:
            with (directory / "samples.jsonl").open("x", encoding="utf8", buffering=1) as out:
                while True:
                    sleep(max(0, start + min(seconds, slot / 4) - clock()))
                    elapsed = clock() - start
                    if elapsed >= seconds:
                        summary["status"] = "completed"
                        break
                    slot = max(slot, int(elapsed * 4))
                    code = w.DWORD()
                    if not reader.k.GetExitCodeProcess(w.HANDLE(reader.handle), c.byref(code)):
                        raise c.WinError(c.get_last_error())
                    if code.value != 259:
                        summary["status"] = "process_exited"
                        break
                    row = dict(utc=datetime.now(timezone.utc).isoformat(), elapsed=elapsed, slot=slot)
                    row.update(sample(reader, pid))
                    if not limited and int(elapsed) != last_layout:
                        last_layout = int(elapsed)
                        row["layout"] = list(memory_layout(reader))
                        row["layout_end"] = clock() - start
                    out.write(json.dumps(row) + "\n")
                    summary["samples"] += 1
                    summary["tcp_errors"] += int("tcp_error" in row)
                    slot += 1
        except Exception as exc:
            summary.update(status="error", error=str(exc))
            raise
        finally:
            summary["elapsed"] = clock() - start
            summary["missed"] = max(0, min(seconds * 4, int(summary["elapsed"] * 4)) - summary["samples"])
            (directory / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf8")
            print(json.dumps(summary), flush=True)
        return directory
    finally:
        reader.close()


if __name__ == "__main__":
    base = ROOT / "tmp" / datetime.now().strftime("mp-load-%Y%m%d")
    base.mkdir(parents=True, exist_ok=True)
    os.environ["TMP"] = os.environ["TEMP"] = str(base)
    ids = subprocess.check_output(["powershell.exe", "-NoProfile", "-Command",
        "@(Get-Process -Name SimCity -ErrorAction SilentlyContinue).Id"]).split()
    if len(ids) != 1:
        sys.exit("Expected exactly one running SimCity.exe")
    capture(int(ids[0]), base)
