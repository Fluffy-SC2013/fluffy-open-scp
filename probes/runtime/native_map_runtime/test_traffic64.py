"""Run only the detached Win32 test owner and the SDK x64 worker."""
from pathlib import Path
import argparse
from collections import Counter
import json
import zipfile
import struct
import subprocess


def check_machine(path, expected):
    with path.open("rb") as source:
        source.seek(60)
        source.seek(struct.unpack("<I", source.read(4))[0])
        if struct.unpack("<4sH", source.read(6)) != (b"PE\0\0", expected):
            raise ValueError(f"Unexpected PE target for {path}")


def replay(owner, worker, mode="--traffic64-replay"):
    check_machine(owner, 0x14c)
    check_machine(worker, 0x8664)
    child = subprocess.Popen([worker], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        with subprocess.Popen([owner, mode], stdin=child.stdout,
                              stdout=child.stdin) as harness:
            child.stdout.close()
            child.stdin.close()
            try:
                code = harness.wait(timeout=90)
            finally:
                if harness.poll() is None:
                    harness.kill()
            if code:
                raise RuntimeError(f"x86 replay failed with {code}")
        if child.wait(timeout=5):
            raise RuntimeError(f"AMD64 worker failed with {child.returncode}")
    finally:
        if child.poll() is None:
            child.kill()
        child.wait()


def replay_sizes(worker, archive):
    """Use only the four recorded array lengths. All topology and demand are synthetic."""
    name = "sc13-traffic-helper-main/tools/windows-phase0/fixtures/nexthop_twain_cars.json"
    with zipfile.ZipFile(archive) as source:
        if source.getinfo(name).file_size > 2 << 20:
            raise ValueError("Unexpected traffic table size")
        rows = json.loads(source.read(name))["vehicle_pools"]
    groups = Counter()
    for row in rows:
        sizes = [row[k] for k in ("perDir0", "perDir1", "slotsCC", "slotsDC")]
        if all(type(v) is int and 0 < v <= 262144 for v in sizes) and len(set(sizes)) == 1:
            groups[sizes[0]] += 1
    if groups != {331: 391, 358: 85} or len(rows) != 487:
        raise ValueError("Expected the reviewed Twain fixture")
    proc = subprocess.Popen([worker], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    seq = 0

    def call(epoch, op, values):
        nonlocal seq
        seq += 1
        header = struct.pack("<4sIQQI", b"RT64", op, epoch, seq, 4 * len(values))
        proc.stdin.write(header + struct.pack(f"<{len(values)}I", *values))
        proc.stdin.flush()
        tag, status, gen, number, size = struct.unpack("<4sIQQI", proc.stdout.read(28))
        if (tag, status, gen, number) != (b"RT64", 0, epoch, seq) or size > 16:
            raise RuntimeError("Rejected fixture or stale response")
        return struct.unpack(f"<{size // 4}I", proc.stdout.read(size))

    try:
        for n, count in sorted(groups.items()):
            graph = [n, n + 1, count, 64 << 20, 0]
            for i in range(n):
                graph.extend([i, i + 1, max(0, 2*i - 1), min(2*n - 1, 2*i + 2), 0])
            for i in range(n + 1):
                graph.extend([max(0, 2*i - 1), 0])
            if call(n, 1, graph) != (64,):
                raise RuntimeError("Unexpected worker width")
            tokens = []
            for i in range(count):
                pool = [0x3f800000, 0, 1, 0x3f800000, 0, 0] * n
                pool[-5] = i + 1
                call(n, 2, [i, *pool])
                tokens.append(seq)
            for i, token in enumerate(tokens):
                reply = call(n, 3, [i, token, 0, 1000, 0, 1, 0])
                expected, = struct.unpack("<I", struct.pack("<f", 2*(n - 1) - (i + 1)))
                if reply != (n, 0, expected, expected):
                    raise RuntimeError(f"Pool {i} mismatch")
            print(f"PASS {count} synthetic pools of {n} roads")
        proc.stdin.close()
        if proc.wait(timeout=5):
            raise RuntimeError("Worker exit failure")
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("owner", type=Path)
    parser.add_argument("worker", type=Path)
    parser.add_argument("--traffic-fixture", type=Path)
    args = parser.parse_args()
    replay(args.owner.resolve(), args.worker.resolve())
    replay(args.owner.resolve(), args.worker.resolve(), "--traffic64-handoff")
    if args.traffic_fixture:
        replay_sizes(args.worker.resolve(), args.traffic_fixture)
