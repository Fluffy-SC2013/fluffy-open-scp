import hashlib
import unittest
import gzip
from http_plaintext_summary import HttpSummary


class SummaryTests(unittest.TestCase):
    def test_delivery_target_is_consumed_before_next_action(self):
        header = b''.join(n.to_bytes(4, 'big') for n in (29, 1, 1, 1, 0))
        delivery = bytes.fromhex('dc00000b0000303900000007')
        stop = bytes.fromhex('c4000004')
        for length in range(4, len(delivery)):
            body = b'\xa5'*16 + gzip.compress(header + delivery[:length], mtime=0) + b'\x5a'*16
            p = HttpSummary()
            rows = p.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
            self.assertNotIn('v29_known_prefix_hex', rows[0])
        body = b'\xa5'*16 + gzip.compress(header + delivery + stop + b'PRIVATE', mtime=0) + b'\x5a'*16
        p = HttpSummary()
        rows = p.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
        self.assertEqual(bytes.fromhex(rows[0]['v29_known_prefix_hex']), delivery + stop)
        self.assertEqual(rows[0]['v29_prefix_stop_id'], 4)
        self.assertEqual(rows[0]['v29_prefix_stop_header_bytes'], 4)

    def test_complete_known_preview_is_not_reported_as_full_log(self):
        header = b''.join(n.to_bytes(4, 'big') for n in (29, 1, 1, 1, 0))
        actions = bytes.fromhex('c2000009c1000002') + bytes(16) + bytes.fromhex('c300000000000002')
        body = b'\xa5'*16 + gzip.compress(header + actions, mtime=0) + b'\x5a'*16
        p = HttpSummary()
        rows = p.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
        self.assertEqual(bytes.fromhex(rows[0]['v29_known_prefix_hex']), actions)
        self.assertEqual(rows[0]['v29_prefix_stop_reason'], 'bounded_preview')

    def test_known_prefix_stops_before_unhandled_payload(self):
        header = b''.join(n.to_bytes(4, 'big') for n in (29, 1, 1, 1, 0))
        known = bytes.fromhex('d7020007c000000a')
        unknown_header = bytes.fromhex('c4000004')
        body = b'\xa5'*16 + gzip.compress(header + known + unknown_header + b'PRIVATE', mtime=0) + b'\x5a'*16
        p = HttpSummary()
        rows = p.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
        self.assertEqual(bytes.fromhex(rows[0]['v29_known_prefix_hex']), known + unknown_header)
        self.assertEqual(rows[0]['v29_prefix_stop_id'], 4)
    def test_only_first_action_header_is_exported(self):
        header = b''.join(n.to_bytes(4, 'big') for n in (29, 123, 456, 789, 0))
        action = bytes.fromhex('c1fefffeffffff85000003e7')
        body = b'\xa5' * 16 + gzip.compress(header + action + b'PRIVATE PAYLOAD', mtime=0) + b'\x5a' * 16
        parser = HttpSummary()
        rows = parser.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: ' + str(len(body)).encode() + b'\r\n\r\n' + body)
        self.assertEqual(rows[0]['v29_first_action_header_hex'], action.hex())
        self.assertEqual(rows[0]['v29_first_action_id'], 1)
    def test_v29_header_export_stops_before_actions(self):
        header = b''.join(n.to_bytes(4, 'big') for n in (29, 123, 456, 789, 1, 0x10203040, 7))
        body = b'\xa5' * 16 + gzip.compress(header + b'PRIVATE ACTIONS', mtime=0) + b'\x5a' * 16
        parser = HttpSummary()
        rows = parser.feed(b'PUT /simcity/box/1/delta/session/2 HTTP/1.1\r\nContent-Length: ' + str(len(body)).encode() + b'\r\n\r\n' + body)
        self.assertEqual(bytes.fromhex(rows[0]['v29_header_hex']), header)
        self.assertEqual(rows[0]['v29_addon_count'], 1)
        self.assertNotIn(b'PRIVATE'.hex(), rows[0]['v29_header_hex'])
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
            self.assertLessEqual(len(parser.prefix), 4096)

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
