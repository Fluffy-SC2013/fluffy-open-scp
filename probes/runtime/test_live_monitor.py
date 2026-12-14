import unittest

from live_monitor import Series


def event(t, focus=1, chain=3):
    return dict(pid=9, chain=chain, foreground_at_poll=focus, qpc_hz=1000,
                cpu_start_qpc=t, cpu_frame_ms=20, displayed_ms=25, gpu_busy_ms=5)


class LiveTests(unittest.TestCase):
    def test_focus_change_and_timeout(self):
        series = Series()
        for i in range(101):
            series.add(event(1+20*i), 1)
        self.assertEqual(series.stats(1)['displayed_fps'], 40)
        self.assertEqual(series.stats(1)['one_percent_low_fps'], 50)
        self.assertFalse(series.stats(4))
        series.add(event(2021, 0), 1.1)
        self.assertFalse(series.stats(1.1))
        series.add(event(2041, 0), 1.2)
        self.assertEqual(series.stats(1.2)['foreground'], 0)
        self.assertIsNone(series.stats(1.2)['one_percent_low_fps'])

    def test_discontinuities(self):
        for changed in (event(25, chain=4), event(1), event(4000)):
            series = Series()
            series.add(event(5), 0)
            series.add(changed, 1)
            self.assertFalse(series.stats(1))

    def test_window_and_unavailable_display(self):
        series = Series()
        for i in range(620):
            sample = event(1+20*i)
            sample['displayed_ms'] = 0
            series.add(sample, i/50)
        result = series.stats(12.4)
        self.assertEqual(result['span_s'], 10)
        self.assertIsNone(result['displayed_fps'])
