"""Incremental HTTP/1.1 summaries for local, authorized protocol observations.

Feed each connection direction independently. Stop on framing errors or EOF.
Only summaries leave this parser. Authentication fields and raw bodies are omitted.
"""
import hashlib
import re
import zlib

LITERALS = frozenset(('simcity', 'rest', 'box', 'state', 'delta', 'session', 'exit',
                     'serverdelta', 'serverdeltas', 'ids.json', 'region.json',
                     'metadata', 'user.json', 'login.json', 'nlogin.json', 'verify'))


def route_template(target):
    path = target.split('?', 1)[0]
    return '/'.join(part if part in LITERALS or not part else '<value>'
                    for part in path.split('/'))


class HttpSummary:
    def __init__(self, response=False, max_body=16 << 20, include_small_scalar=False):
        self.response = response
        self.max_body = max_body
        self.buffer = bytearray()
        self.pending = None
        self.remaining = 0
        self.mode = 'header'
        self.failed = False
        self.include_small_scalar = include_small_scalar

    def feed(self, data):
        if self.failed:
            raise ValueError('stream already failed')
        if len(data) > 65536:
            raise ValueError('split input into chunks <= 65536 bytes')
        self.buffer.extend(data)
        rows = []
        try:
            while self.buffer:
                if self.mode == 'header':
                    end = self.buffer.find(b'\r\n\r\n')
                    if end < 0:
                        if len(self.buffer) > 8192:
                            raise ValueError('header limit')
                        break
                    if end + 4 > 8192:
                        raise ValueError('header limit')
                    self._header(bytes(self.buffer[:end]))
                    del self.buffer[:end + 4]
                    if self.mode == 'fixed' and not self.remaining:
                        rows.append(self._finish())
                elif self.mode == 'fixed' or self.mode == 'chunk':
                    count = min(self.remaining, len(self.buffer))
                    self._body(self.buffer[:count])
                    del self.buffer[:count]
                    self.remaining -= count
                    if not self.remaining:
                        if self.mode == 'fixed':
                            rows.append(self._finish())
                        else:
                            self.mode = 'chunk_crlf'
                elif self.mode == 'chunk_crlf':
                    if len(self.buffer) < 2:
                        break
                    if self.buffer[:2] != b'\r\n':
                        raise ValueError('invalid chunk terminator')
                    del self.buffer[:2]
                    self.mode = 'chunk_size'
                elif self.mode in ('chunk_size', 'trailers'):
                    end = self.buffer.find(b'\r\n')
                    if end < 0:
                        if len(self.buffer) > 4096:
                            raise ValueError('chunk line limit')
                        break
                    if end > 4096:
                        raise ValueError('chunk line limit')
                    line = bytes(self.buffer[:end])
                    del self.buffer[:end + 2]
                    if self.mode == 'trailers':
                        self.trailer_bytes += end + 2
                        if self.trailer_bytes > 8192:
                            raise ValueError('trailer limit')
                        if not line:
                            rows.append(self._finish())
                    else:
                        if not re.fullmatch(rb'[0-9a-fA-F]+', line):
                            raise ValueError('unsupported chunk size or extension')
                        self.remaining = int(line, 16)
                        if self.remaining > self.max_body - self.body_size:
                            raise ValueError('body limit')
                        self.mode = 'chunk' if self.remaining else 'trailers'
                else:
                    raise ValueError('invalid parser state')
        except ValueError:
            self.failed = True
            self.buffer.clear()
            raise
        return rows

    def _header(self, raw):
        lines = raw.split(b'\r\n')
        first = lines.pop(0).decode('ascii')
        fields = {}
        for line in lines:
            name, separator, value = line.partition(b':')
            if not separator or not re.fullmatch(rb'[!#$%&\x27*+.^_`|~0-9A-Za-z-]+', name):
                raise ValueError('invalid header')
            name = name.lower()
            # Unused headers can legally repeat. Retain only framing and media
            # fields, rejecting duplicates whose interpretation would matter.
            if name not in (b'content-length', b'transfer-encoding', b'content-type'):
                continue
            if name in fields:
                raise ValueError('duplicate header')
            fields[name] = value.strip()
        no_body = False
        if self.response:
            match = re.fullmatch(r'HTTP/1\.[01] (\d{3})(?: .*)?', first)
            if not match:
                raise ValueError('invalid status')
            status = int(match[1])
            if status == 101:
                raise ValueError('upgrade requires WebSocket adapter')
            self.pending = {'status': status}
            no_body = status < 200 or status in (204, 304)
        else:
            match = re.fullmatch(r'(GET|PUT|POST|PATCH|DELETE) (/[^ ]*) HTTP/1\.[01]', first)
            if not match:
                raise ValueError('unsupported request')
            self.pending = {'method': match[1], 'route': route_template(match[2]),
                            'active': bool(re.search(r'[?&]active=true(?:&|$)', match[2]))}
        length = fields.get(b'content-length')
        transfer = fields.get(b'transfer-encoding')
        if length is not None and transfer is not None:
            raise ValueError('ambiguous framing')
        if transfer is not None and transfer.lower() != b'chunked':
            raise ValueError('unsupported transfer encoding')
        if length is not None and not re.fullmatch(rb'\d{1,12}', length):
            raise ValueError('invalid content length')
        self.remaining = int(length or 0)
        if self.remaining > self.max_body:
            raise ValueError('body limit')
        if self.response and not no_body and length is None and transfer is None:
            raise ValueError('close-delimited response requires EOF adapter')
        self.mode = 'chunk_size' if transfer else 'fixed'
        if no_body:
            self.mode, self.remaining = 'fixed', 0
        media = fields.get(b'content-type', b'').split(b';')[0].lower()
        self.pending['content_type'] = media.decode('ascii') if media in (
            b'application/simcity-box', b'application/octet-stream', b'application/json') else 'other'
        self.digest = hashlib.sha256()
        self.body_size = self.trailer_bytes = 0
        self.prefix = bytearray()
        self.suffix = bytearray()

    def _body(self, data):
        self.body_size += len(data)
        if self.body_size > self.max_body:
            raise ValueError('body limit')
        self.digest.update(data)
        self.prefix.extend(data[:max(0, 4096 - len(self.prefix))])
        self.suffix = (self.suffix + data)[-16:]

    def _finish(self):
        prefix = bytes(self.prefix)
        kind = 'gzip' if prefix.startswith(b'\x1f\x8b') else 'opaque'
        if prefix[:16] == b'\x69' * 16:
            kind = 'delta-marker'
        if prefix[:16] == b'\xa5' * 16:
            kind = 'playlog-marker'
        row = dict(self.pending, body_bytes=self.body_size, sha256=self.digest.hexdigest(), body_kind=kind)
        if kind == 'playlog-marker':
            row['playlog_end_marker'] = bytes(self.suffix) == b'\x5a' * 16
            inner = prefix[16:min(len(prefix), max(16, self.body_size - 16))]
            row['inner_compression'] = 'gzip' if inner.startswith(b'\x1f\x8b') else 'raw_candidate'
            header = inner
            if row['inner_compression'] == 'gzip':
                try:
                    header = zlib.decompressobj(31).decompress(inner, 4096)
                except zlib.error:
                    header = b''
                    row['inner_compression'] = 'invalid_gzip_prefix'
            if len(header) >= 4:
                row['log_version_candidate'] = int.from_bytes(header[:4], 'big')
            if row.get('log_version_candidate') == 29 and len(header) >= 20:
                count = int.from_bytes(header[16:20], 'big')
                end = 20 + 8 * count
                if count <= 256 and len(header) >= end:
                    # Only the statically verified script/tick/add-on header,
                    # never action data, login fields or account identifiers.
                    row['v29_header_hex'] = header[:end].hex()
                    row['v29_addon_count'] = count
                    first = header[end:end + 4]
                    if len(first) == 4:
                        word = int.from_bytes(first, 'big')
                        action_id = (word >> 24) & 63
                        if word >> 30 == 3 and action_id < 47:
                            size = 4 + (4 if word & 65535 == 65534 else 0) + (4 if (word >> 16) & 255 == 254 else 0)
                            if len(header) >= end + size:
                                row['v29_first_action_header_hex'] = header[end:end + size].hex()
                                row['v29_first_action_id'] = action_id
                    cursor = end
                    for _ in range(64):
                        if len(header) < cursor + 4:
                            break
                        word = int.from_bytes(header[cursor:cursor + 4], 'big')
                        action_id = (word >> 24) & 63
                        if word >> 30 != 3 or action_id >= 47:
                            break
                        size = 4 + (4 if word & 65535 == 65534 else 0) + (4 if (word >> 16) & 255 == 254 else 0)
                        if len(header) < cursor + size:
                            break
                        if action_id not in (0, 1, 2, 3, 23, 25, 28, 34):
                            row['v29_known_prefix_hex'] = header[end:cursor + size].hex()
                            row['v29_prefix_stop_id'] = action_id
                            row['v29_prefix_stop_header_bytes'] = size
                            break
                        if action_id in (25, 28):
                            size += 8
                        if action_id == 3:
                            size += 4
                        if action_id == 1:
                            if len(header) < cursor + size + 16:
                                break
                            count = int.from_bytes(header[cursor + size + 12:cursor + size + 16], 'big')
                            if count > 256:
                                break
                            size += 16 + count * 4
                        if len(header) < cursor + size:
                            break
                        cursor += size
                    if 'v29_known_prefix_hex' not in row and cursor > end:
                        row['v29_known_prefix_hex'] = header[end:cursor].hex()
                        row['v29_prefix_stop_reason'] = 'bounded_preview'
            # Prefix probing never validates gzip EOF/CRC or log actions.
            row['inner_validated'] = False
        if self.response and self.include_small_scalar and self.body_size == 8:
            row['scalar_u64_be'] = int.from_bytes(prefix, 'big')
            row['scalar_u64_le'] = int.from_bytes(prefix, 'little')
        self.pending = None
        self.mode = 'header'
        return row

    def end(self):
        if self.failed or self.mode != 'header' or self.buffer:
            raise ValueError('incomplete or failed stream')
