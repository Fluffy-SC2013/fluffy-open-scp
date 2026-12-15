import unittest
from scp5_report import summarize


def row(t):
    return dict(chain='1', pid='5', qpc_hz='1000', present_qpc=str(t),
                between_presents_ms='10', foreground_at_poll='1')


class Tests(unittest.TestCase):
    def test_draws_do_not_follow_present_rate(self):
        rows = [row(t) for t in range(0, 1000, 10)]
        result = summarize(rows, [], 0, 1000, 19)
        self.assertEqual((result['geometry_hz'], result['p99_ms']), (19, 10))
        self.assertIsNone(result['hottest_thread_pct'])
        self.assertIsNone(summarize(rows, [], 0, 1000)['geometry_hz'])

    def test_discontinuous_stream_rejected(self):
        for pair in ([row(0), row(20)], [row(0), dict(row(10), chain='2')]):
            with self.assertRaises(ValueError):
                summarize(pair, [], 0, 100)
