import unittest
from observe_retail_http import Summaries


class AdapterTests(unittest.TestCase):
    def test_scalar_only_for_matched_session_upload(self):
        rows = []
        observer = Summaries(rows.append)
        for route in ('/simcity/box/42/delta/session/9', '/private/other'):
            observer.feed('write', 'socket', f'PUT {route} HTTP/1.1\r\nContent-Length: 0\r\n\r\n'.encode())
            observer.feed('read', 'socket', b'HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n\0\0\0\0\0\0\0\x07')
        observer.finish()
        self.assertEqual(rows[1]['scalar_u64_be'], 7)
        self.assertFalse(rows[1]['ascii_decimal'])
        self.assertNotIn('scalar_u64_be', rows[3])

    def test_fragments_and_incomplete_record(self):
        rows = []
        observer = Summaries(rows.append)
        for byte in b'PUT /simcity/box/42/delta/9 HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc':
            observer.feed('write', 'private-pointer', bytes([byte]))
        observer.feed('read', 'private-pointer', b'HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n123')
        observer.finish()
        self.assertEqual([r['kind'] for r in rows], ['http', 'incomplete_at_stop', 'finished'])
        self.assertEqual(rows[0]['body_bytes'], 3)
        self.assertNotIn('private-pointer', str(rows))
        self.assertEqual(rows[0]['flow'], rows[1]['flow'])

    def test_midstream_failure_is_visible_and_stops_direction(self):
        rows = []
        observer = Summaries(rows.append)
        for _ in range(2):
            observer.feed('read', 'socket', b'HTTP/1.1 200 OK\r\nContent-Length: bad\r\n\r\n')
        observer.finish()
        self.assertEqual([r['kind'] for r in rows], ['framing_error', 'finished'])
        self.assertEqual(rows[-1]['failed'], 1)


if __name__ == '__main__':
    unittest.main()
