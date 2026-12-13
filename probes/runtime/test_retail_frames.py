import unittest
from retail_frames import report


def row(t, chain='0', frame=20):
    return dict(pid='1', chain=chain, qpc_hz='10000', cpu_start_qpc=str(t),
                cpu_frame_ms=str(frame), gpu_busy_ms='NaN', displayed_ms='0',
                foreground_at_poll='1')


class Tests(unittest.TestCase):
    def test_separate_streams_and_missing_display_samples(self):
        a, b = report([row(10), row(1, '2'), row(210), row(601, '2')])
        self.assertEqual(a['interval_fps'], 50)
        self.assertIsNone(a['displayed_fps'])
        self.assertIsNone(a['gpu_busy_median_ms'])
        self.assertEqual(a['timing_mismatches'], 0)
        self.assertEqual(b['timing_mismatches'], 1)
        self.assertEqual(b['over_50ms'], 1)

    def test_invalid_time(self):
        for rows in ([row(10), row(10)], [row(10, frame='nan'), row(210)]):
            with self.assertRaises(ValueError):
                list(report(rows))

    def test_display_duration(self):
        rows = [row(1), row(201), row(401)]
        rows[0].update(displayed_ms='25', gpu_busy_ms='4.5')
        rows[1].update(displayed_ms='NaN')
        result, = report(rows)
        self.assertEqual(result['displayed_fps'], 40)
        self.assertEqual(result['gpu_busy_median_ms'], 4.5)
        self.assertEqual(result['p95_ms'], 20)


if __name__ == '__main__':
    unittest.main()
