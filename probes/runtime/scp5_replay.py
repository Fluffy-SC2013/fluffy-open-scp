"""Replay a verified capture at original QPC cadence in an independent Vulkan window."""
import argparse
import csv
import json
from pathlib import Path
import struct
import subprocess
import sys
import time


def copy_block(src, dest, limit):
    size = src.read(4)
    length, = struct.unpack('<I', size)
    if not 0 < length <= limit:
        raise ValueError('invalid block length')
    data = src.read(length)
    if len(data) != length:
        raise EOFError('truncated block')
    dest.write(size + data)


def replay(args):
    stem = args.stem
    with stem.with_suffix('.present').open() as f:
        hz = int(next(csv.DictReader(f))['qpc_hz'])
    with stem.with_suffix('.graphics.jsonl').open() as f:
        samples = [json.loads(line) for line in f]
    size = {tuple(r['benchmark']['size']) for r in samples}
    if len(size) != 1 or hz <= 0:
        raise ValueError('unstable client size or clock')
    w, h = size.pop()
    stamps = [r['benchmark']['qpc'] for r in samples]
    if any(b <= a for a,b in zip(stamps,stamps[1:])):
        raise ValueError('clock regressed')
    seconds = int((stamps[-1]-stamps[0])/hz)+6
    cmd = [args.viewer, '--benchmark', f'{w}x{h}', 'vulkan', args.save, args.map,
           args.data, str(seconds), '--benchmark-track', '--replay', '--fxaa']
    output = args.output
    with args.stream.open('rb') as src, output.with_suffix('.csv').open('xb') as rows, \
            output.with_suffix('.log').open('xb') as log, \
            subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=rows, stderr=log) as app:
        capture = [sys.executable, '-B', Path(__file__).with_name('scp5_capture.py'),
                   str(app.pid), 'city_present', output, args.api, '--seconds', str(seconds)]
        if args.pipe:
            capture.extend(['--pipe', args.pipe])
        with subprocess.Popen(capture) as monitor:
            copy_block(src, app.stdin, 64 << 20)
            app.stdin.flush()
            start = time.perf_counter() + 2
            for i, stamp in enumerate(stamps):
                head = src.read(37)
                magic, _, _, seq, tick, edits, camera = struct.unpack('<4sIQQQIB',head)
                if (magic,seq,tick) != (b'SCP1',i,samples[i]['tick']) or edits!=0 or camera>1:
                    raise ValueError('wrong stream for recording')
                payload = src.read(84*edits+64*camera)
                time.sleep(max(0,start+(stamp-stamps[0])/hz-time.perf_counter()))
                app.stdin.write(head+payload)
                copy_block(src,app.stdin,1<<20)
                app.stdin.flush()
            app.stdin.close()
            if src.read(1) or app.wait() or monitor.wait():
                raise RuntimeError('replay or monitoring failed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ('stem','stream','output','viewer','save','map','data','api'):
        parser.add_argument(field,type=Path)
    parser.add_argument('--pipe')
    replay(parser.parse_args())
