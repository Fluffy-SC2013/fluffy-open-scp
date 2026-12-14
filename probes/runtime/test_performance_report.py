import io
import unittest
from unittest.mock import Mock

from performance_report import process_samples, counters, frames, load_times, ticks
from retail_frames import tail_stats


def source(text):
    return Mock(open=Mock(return_value=io.StringIO(text)))


class ReportTests(unittest.TestCase):
    def test_load(self):
        self.assertEqual(load_times([1, 1000001, 4000001]),
                         dict(visible_ms=1, ready_ms=4, visible_to_ready_ms=3))
        for marks in ([1, 1, 2], [3, 2, 4], [1, 2]):
            with self.assertRaises(ValueError):
                load_times(marks)

    def test_ticks(self):
        self.assertEqual(ticks(source('10,4\n500000010,9'))['ticks_per_second'], 10)
        self.assertEqual(ticks(source('1,4\n2,4'))['ticks_per_second'], 0)
        for bad in ('1,1', '1,2\n1,3', '1,5\n2,2'):
            with self.assertRaises(ValueError):
                ticks(source(bad))

    def test_tail(self):
        self.assertIsNone(tail_stats([10]*99)['one_percent_low_fps'])
        self.assertEqual(tail_stats([10]*198+[30, 50]),
                         dict(p99_ms=10, one_percent_low_fps=25))

    def test_v1(self):
        csv = 'ProcessID,SwapChainAddress,MsBetweenPresents\n1,a,0\n1,a,20\n2,a,90\n1,b,60'
        a, b = frames(source(csv), 1)
        self.assertEqual(a['present_fps'], 50)
        self.assertEqual(b['over_50ms'], 1)
        self.assertEqual(frames(source(csv), 3), [])

    def test_v2(self):
        csv = ('pid,chain,qpc_hz,cpu_start_qpc,cpu_frame_ms,gpu_busy_ms,displayed_ms,foreground_at_poll\n'
               '1,a,1000,1,20,NaN,0,1\n2,a,1000,5,20,0,0,1\n1,a,1000,21,20,NaN,0,1')
        result, = frames(source(csv), 1)
        self.assertEqual(result['p99_ms'], 20)
        self.assertIsNone(result['displayed_fps'])

    def test_counters(self):
        a, b = counters(source('tid,thread,cpu,gpu\n5,23,105,8\n6,67,101,9'))
        self.assertEqual((a['thread_pct'], b['thread_pct']), (23, 67))
        with self.assertRaises(ValueError):
            counters(source('tid,top,gpu\n1,10,NaN'))

    def test_process_samples(self):
        csv = ('pid,foreground,process_pct,peak_pct,working_set_bytes\n'
               '15,1,125,,512\n15,0,25,20,256')
        stats = process_samples(source(csv), 15)
        self.assertEqual(stats['peak_thread_samples'], 1)
        self.assertEqual(stats['process_median_pct'], 75)
        self.assertEqual(stats['foreground_samples'], 1)
        with self.assertRaises(ValueError):
            process_samples(source(csv), 16)
