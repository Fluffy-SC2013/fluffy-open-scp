import hashlib
import unittest
import gzip
from http_plaintext_summary import HttpSummary


class SummaryTests(unittest.TestCase):
    def test_raw_and_gzip_playlog_version_probe(self):
        decoded = (24).to_bytes(4, 'big') + b'private simulation state' * 10000
        for compressed in (False, True):
            inner = gzip.compress(decoded, mtime=0) if compressed else decoded
            body = b'\xa5' * 16 + inner + b'\x5a' * 16
            wire = b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: ' + str(len(body)).encode() + b'\r\n\r\n' + body
            parser = HttpSummary()
            rows = []
            for i in range(0, len(wire), 13):
                rows += parser.feed(wire[i:i + 13])
            parser.end()
            self.assertEqual(rows[0]['log_version_candidate'], 24)
            self.assertEqual(rows[0]['inner_compression'], 'gzip' if compressed else 'raw_candidate')
            self.assertFalse(rows[0]['inner_validated'])
            self.assertTrue(rows[0]['playlog_end_marker'])
            self.assertLessEqual(len(parser.prefix), 256)

    def test_playlog_marker_and_footer_across_chunks(self):
        body = b'\xa5' * 16 + bytes(range(40)) + b'\x5a' * 16
        parser = HttpSummary()
        wire = b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: 72\r\n\r\n' + body
        rows = []
        for value in wire:
            rows += parser.feed(bytes([value]))
        parser.end()
        self.assertEqual(rows[0]['body_kind'], 'playlog-marker')
        self.assertTrue(rows[0]['playlog_end_marker'])

    def test_repeated_unused_headers_are_ignored(self):
        parser = HttpSummary()
        rows = parser.feed(b'GET /simcity/box/42 HTTP/1.1\r\nX-Test: one\r\nX-Test: two\r\n\r\n')
        parser.end()
        self.assertEqual(len(rows), 1)
        self.assertNotIn('X-Test', str(rows))

    def test_split_upload_and_reply_at_every_boundary(self):
        body = b'\x1f\x8b' + bytes(range(31))
        request = (b'PUT /simcity/box/123/delta/456?sessionid=SECRET HTTP/1.1\r\n'
                   b'Cookie: PRIVATE\r\nContent-Length: 33\r\n\r\n' + body)
        for split in range(len(request) + 1):
            parser = HttpSummary()
            rows = parser.feed(request[:split]) + parser.feed(request[split:])
            parser.end()
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]['route'], '/simcity/box/<value>/delta/<value>')
            self.assertEqual(rows[0]['sha256'], hashlib.sha256(body).hexdigest())
            self.assertEqual(rows[0]['body_kind'], 'gzip')
            self.assertNotIn('SECRET', str(rows))
            self.assertNotIn('PRIVATE', str(rows))
        parser = HttpSummary(response=True)
        reply = b'HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n12345678'
        rows = []
        for value in reply:
            rows += parser.feed(bytes([value]))
        parser.end()
        self.assertEqual(rows[0]['body_bytes'], 8)

    def test_chunked_and_following_response_bytewise(self):
        parser = HttpSummary(response=True)
        wire = (b'HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n'
                b'2\r\nab\r\n1\r\nc\r\n0\r\nX-Private: omit\r\n\r\n'
                b'HTTP/1.1 204 No Content\r\n\r\n')
        rows = []
        for value in wire:
            rows += parser.feed(bytes([value]))
        parser.end()
        self.assertEqual([r['body_bytes'] for r in rows], [3, 0])
        self.assertEqual(rows[0]['sha256'], hashlib.sha256(b'abc').hexdigest())

    def test_fail_closed(self):
        for head in (b'Content-Length: 2\r\nContent-Length: 2',
                     b'Content-Length: 2\r\nTransfer-Encoding: chunked',
                     b'Content-Length: 999999999', b'Transfer-Encoding: gzip'):
            parser = HttpSummary(response=True)
            with self.assertRaises(ValueError):
                parser.feed(b'HTTP/1.1 200 OK\r\n' + head + b'\r\n\r\n')
            with self.assertRaises(ValueError):
                parser.feed(b'anything')
        parser = HttpSummary(response=True)
        parser.feed(b'HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n123')
        with self.assertRaises(ValueError):
            parser.end()


if __name__ == '__main__':
    unittest.main()
