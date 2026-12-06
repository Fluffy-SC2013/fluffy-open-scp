"""Timed, fingerprint-checked TLS boundary observer for an already-running game.

Requires Frida and a locally verified build profile. Writes summaries under tmp/.
The user starts the game. Raw TLS plaintext is processed only in memory.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import threading
from collections import defaultdict, deque

from http_plaintext_summary import HttpSummary

ROOT = Path(__file__).resolve().parents[2]


class Summaries:
    def __init__(self, emit):
        self.emit = emit
        self.streams = {}
        self.aliases = {}
        self.failures = set()
        self.requests = defaultdict(deque)

    def feed(self, direction, socket, data):
        flow = self.aliases.setdefault(socket, len(self.aliases) + 1)
        key = flow, direction
        if key in self.failures:
            return
        if len(self.streams) >= 128 and key not in self.streams:
            self.failures.add(key)
            self.emit({'kind': 'limit', 'flow': flow, 'direction': direction})
            return
        parser = self.streams.setdefault(key, HttpSummary(response=direction == 'read', include_small_scalar=True))
        try:
            rows = parser.feed(data)
        except ValueError as error:
            self.failures.add(key)
            self.emit({'kind': 'framing_error', 'flow': flow, 'direction': direction, 'error': str(error)})
            return
        for row in rows:
            scalar_be = row.pop('scalar_u64_be', None)
            scalar_le = row.pop('scalar_u64_le', None)
            if direction == 'write':
                if len(self.requests[flow]) >= 64:
                    self.failures.add(key)
                    self.emit({'kind': 'request_queue_limit', 'flow': flow})
                    return
                self.requests[flow].append((row['method'], row['route']))
            elif row['status'] >= 200 and self.requests[flow]:
                method, route = self.requests[flow].popleft()
                if (flow, 'write') not in self.failures:
                    row.update(request_method=method, request_route=route)
                    if method == 'PUT' and route == '/simcity/box/<value>/delta/session/<value>' and scalar_be is not None:
                        row.update(scalar_u64_be=scalar_be, scalar_u64_le=scalar_le)
                        row['ascii_decimal'] = all(48 <= byte <= 57 for byte in scalar_be.to_bytes(8, 'big'))
            self.emit(dict(row, kind='http', flow=flow, direction=direction))

    def finish(self):
        for (flow, direction), parser in self.streams.items():
            if (flow, direction) in self.failures:
                continue
            try:
                parser.end()
            except ValueError:
                self.emit({'kind': 'incomplete_at_stop', 'flow': flow, 'direction': direction})
        self.emit({'kind': 'finished', 'stream_directions': len(self.streams), 'failed': len(self.failures)})


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('--pid', type=int, required=True)
    args.add_argument('--profile', type=Path, required=True)
    args.add_argument('--out', type=Path, required=True)
    args.add_argument('--seconds', type=int, default=120)
    options = args.parse_args()
    if not 1 <= options.seconds <= 300:
        args.error('seconds must be between 1 and 300')
    output = options.out.resolve()
    if not output.is_relative_to((ROOT / 'tmp').resolve()):
        args.error('output must be inside project tmp/')
    profile = json.loads(options.profile.read_text(encoding='utf-8-sig'))
    entries = profile['entries']
    if set(entries) != {'read', 'write'}:
        args.error('profile needs read and write entries')
    for entry in entries.values():
        if not 0 < entry['rva'] < profile['image_size'] - 101 or len(entry['sha256']) != 64:
            args.error('invalid profile')
    output.parent.mkdir(parents=True, exist_ok=True)
    import frida
    with output.open('x', encoding='utf-8') as file:
        def emit(row):
            row['utc'] = datetime.now(timezone.utc).isoformat()
            file.write(json.dumps(row) + '\n')
            file.flush()
        summaries = Summaries(emit)
        stop = threading.Event()
        session = frida.attach(options.pid)
        try:
            def detached(reason, _crash):
                emit({'kind': 'detached', 'reason': reason})
                stop.set()
            session.on('detached', detached)
            verification = session.create_script('''
rpc.exports = { check(rvas) {
 const m = Process.getModuleByName('SimCity.exe');
 return {size:m.size, bytes:rvas.map(rva => Array.from(new Uint8Array(m.base.add(rva).readByteArray(101))))};
}};
''')
            verification.load()
            checked = verification.exports_sync.check([entries[name]['rva'] for name in ('read', 'write')])
            if checked['size'] != profile['image_size']:
                raise ValueError('image size mismatch')
            for name, blob in zip(('read', 'write'), checked['bytes'], strict=True):
                if hashlib.sha256(bytes(blob)).hexdigest() != entries[name]['sha256']:
                    raise ValueError('instruction fingerprint mismatch')
            verification.unload()
            source = (Path(__file__).with_suffix('.js')).read_text(encoding='utf-8')
            source = source.replace('__ENTRIES__', json.dumps(entries)).replace('__DURATION__', str(options.seconds * 1000))
            script = session.create_script(source)
            def receive(message, data):
                if message['type'] != 'send':
                    emit({'kind': 'agent_error'})
                    stop.set()
                    return
                event = message['payload']
                if event['kind'] == 'data':
                    summaries.feed(event['direction'], event['socket'], data)
                else:
                    emit({'kind': event['kind']})
                    if event['kind'] in ('stopped', 'agent_read_error', 'limit'):
                        stop.set()
            script.on('message', receive)
            script.load()
            print('READY', flush=True)
            stop.wait(options.seconds + 2)
        finally:
            try:
                if 'script' in locals():
                    script.unload()
            finally:
                session.detach()
            summaries.finish()


if __name__ == '__main__':
    main()
