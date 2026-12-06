"""Loopback session-upload fixture with durable opaque blobs and synthetic replies.

Run --scratch tmp/<new-directory> for an HTTP smoke check, add --serve to stay up.
This records uploads. It does not apply play logs to CityBox snapshots.
"""
import argparse
import hashlib
import http.client
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import threading
import uuid
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
LIMIT = 1 << 20
UPLOAD = '/simcity/box/41/delta/session/7'
ACK = b'00000001'  # Synthetic constant, no inferred official ID semantics.
DELTA = b'\x69' * 16 + (4).to_bytes(4, 'big') + (0x100000001).to_bytes(8, 'big') + bytes(20) + b'\x96' * 16


class Blobs:
    def __init__(self, root):
        self.root = root
        root.mkdir(parents=True, exist_ok=True)

    def put(self, body):
        digest = hashlib.sha256(body).hexdigest()
        destination = self.root / f'{digest}.blob'
        if destination.exists():
            if destination.read_bytes() != body:
                raise ValueError('existing blob mismatch')
            return digest
        pending = self.root / f'{uuid.uuid4().hex}.pending'
        try:
            with pending.open('xb') as file:
                file.write(body)
                file.flush()
                os.fsync(file.fileno())
            os.replace(pending, destination)
        finally:
            pending.unlink(missing_ok=True)
        return digest

    def read(self, digest):
        if len(digest) != 64 or any(c not in '0123456789abcdef' for c in digest):
            raise ValueError('invalid digest')
        body = (self.root / f'{digest}.blob').read_bytes()
        if hashlib.sha256(body).hexdigest() != digest:
            raise ValueError('corrupt blob')
        return body


def make_server(blobs):
    class Handler(BaseHTTPRequestHandler):
        def setup(self):
            super().setup()
            self.connection.settimeout(3)

        def log_message(self, *_):
            pass

        def reply(self, status, body=b'', media='application/octet-stream'):
            self.send_response(status)
            self.send_header('Content-Length', str(len(body)))
            self.send_header('Content-Type', media)
            self.send_header('Connection', 'close')
            self.end_headers()
            self.wfile.write(body)
            self.close_connection = True

        def do_PUT(self):
            if self.path not in (UPLOAD, '/simcity/box/41/exit', '/simcity/box/42/exit'):
                self.reply(404)
                return
            lengths = self.headers.get_all('Content-Length', [])
            if len(lengths) != 1 or not lengths[0].isascii() or not lengths[0].isdigit() or self.headers.get_all('Transfer-Encoding'):
                self.reply(400)
                return
            size = int(lengths[0])
            if size > LIMIT:
                self.reply(413)
                return
            try:
                body = self.rfile.read(size)
                if len(body) != size:
                    self.reply(400)
                    return
                if self.path.endswith('/exit'):
                    if size:
                        self.reply(400)
                    else:
                        # Explicit fixture policy for own/visit identifiers.
                        self.reply(200 if self.path == '/simcity/box/41/exit' else 403)
                    return
                if self.headers.get('Content-Type') != 'application/octet-stream':
                    self.reply(415)
                    return
                blobs.put(body)
                self.reply(200, ACK, 'text/plain')
            except (OSError, ValueError):
                self.reply(500)

        def do_GET(self):
            if self.path == '/simcity/box/41/serverdelta/1':
                self.reply(200, DELTA)
            else:
                self.reply(404)

    return HTTPServer(('127.0.0.1', 0), Handler)


def request(address, method, path, body=b'', media='application/octet-stream'):
    client = http.client.HTTPConnection(*address, timeout=4)
    try:
        client.request(method, path, body, {'Content-Type': media})
        response = client.getresponse()
        data = response.read()
        assert int(response.getheader('Content-Length')) == len(data)
        return response.status, data
    finally:
        client.close()


def smoke(root):
    upload = b'synthetic play-log fixture\x00\xff'
    digest = hashlib.sha256(upload).hexdigest()
    for iteration in range(2):
        blobs = Blobs(root)
        if iteration:
            assert blobs.read(digest) == upload
        with make_server(blobs) as server:
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                addr = server.server_address
                assert request(addr, 'PUT', UPLOAD, upload) == (200, ACK)
                assert request(addr, 'PUT', UPLOAD, upload) == (200, ACK)
                assert blobs.read(digest) == upload
                assert len(list(root.glob('*.blob'))) == 1
                assert request(addr, 'GET', '/simcity/box/41/serverdelta/1') == (200, DELTA)
                assert request(addr, 'PUT', '/simcity/box/41/exit') == (200, b'')
                assert request(addr, 'PUT', '/simcity/box/42/exit') == (403, b'')
                assert request(addr, 'PUT', '/simcity/box/999/exit')[0] == 404
                assert request(addr, 'PUT', UPLOAD, upload, 'text/plain')[0] == 415
                # Send only an oversized declaration. The server rejects it
                # before accepting a body, avoiding a reset on unread bytes.
                client = http.client.HTTPConnection(*addr, timeout=4)
                try:
                    client.putrequest('PUT', UPLOAD)
                    client.putheader('Content-Length', str(LIMIT + 1))
                    client.endheaders()
                    response = client.getresponse()
                    assert response.status == 413
                    response.read()
                finally:
                    client.close()
            finally:
                server.shutdown()
                worker.join(timeout=4)
                assert not worker.is_alive()
    subprocess.run([sys.executable, '-c',
                    'import sys,hashlib; from pathlib import Path; sys.path.insert(0,sys.argv[1]); '
                    'from citybox_write_milestone import Blobs; '
                    'assert hashlib.sha256(Blobs(Path(sys.argv[2])).read(sys.argv[3])).hexdigest()==sys.argv[3]',
                    str(Path(__file__).resolve().parent), str(root), digest], check=True)
    orphan = root / 'interrupted.pending'
    orphan.write_bytes(b'partial write')
    assert Blobs(root).read(digest) == upload
    orphan.unlink()
    destination = root / f'{digest}.blob'
    destination.write_bytes(b'corrupt')
    try:
        Blobs(root).read(digest)
        raise AssertionError('corruption accepted')
    except ValueError:
        pass
    destination.write_bytes(upload)
    print(json.dumps({'passed': True, 'uploads': 1, 'duplicate_retry': True, 'server_recreation': True,
                      'fresh_process_read': True, 'corruption_rejected': True,
                      'sdk_replay': 'not exercised', 'fixture_policy': True}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--serve', action='store_true')
    args = parser.parse_args()
    scratch = args.scratch.resolve()
    if not scratch.is_relative_to((ROOT / 'tmp').resolve()) or scratch == ROOT / 'tmp':
        parser.error('scratch must be a new subdirectory of project tmp/')
    scratch.mkdir(parents=True, exist_ok=args.serve)
    if args.serve:
        with make_server(Blobs(scratch)) as server:
            print(f'http://127.0.0.1:{server.server_port}', flush=True)
            server.serve_forever()
    else:
        smoke(scratch)


if __name__ == '__main__':
    main()
