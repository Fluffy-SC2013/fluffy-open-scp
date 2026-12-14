import unittest

from live_monitor import Diagnostic, Series, TickSeries


def event(t, focus=1, chain=3):
    return dict(pid=9, chain=chain, foreground_at_poll=focus, qpc_hz=1000,
                cpu_start_qpc=t, cpu_frame_ms=20, displayed_ms=25, gpu_busy_ms=5)


class LiveTests(unittest.TestCase):
    def test_focus_change_and_timeout(self):
        series = Series()
        for i in range(101):
            series.add(event(1+20*i), 1)
        self.assertEqual(series.stats(1)['displayed_fps'], 40)
        self.assertEqual(series.stats(1)['window_displayed_fps'], 40)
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


class DiagnosticTests(unittest.TestCase):
    def sample(self, start, **changes):
        f = dict(chain=1, qpc_hz=1000, foreground=1, span_s=10, intervals=150,
                 timing_mismatches=0, displayed_fps=15, over_50ms=120,
                 begin_qpc=start, end_qpc=start+10000)
        f.update(changes)
        return dict(frames=f, counters=dict(pid=42, start=1, cpu=99, gpu=13))

    def test_disjoint_only(self):
        diag = Diagnostic()
        for start in (1, 501, 1000, 10001, 10002, 20001):
            diag.observe(self.sample(start))
        report = diag.report('complete')
        self.assertEqual(report['accepted'], 3)
        self.assertEqual(report['slow_windows'], 3)
        self.assertEqual(diag.remaining({}), 0)

    def test_missing_or_background(self):
        diag = Diagnostic()
        for fields in (dict(foreground=0), dict(intervals=99), dict(span_s=9.7),
                       dict(timing_mismatches=1), dict(displayed_fps=None)):
            diag.observe(self.sample(1, **fields))
        row = self.sample(1)
        row['counters']['cpu'] = None
        diag.observe(row)
        self.assertEqual(diag.report('timeout')['accepted'], 0)

    def test_new_chain(self):
        diag = Diagnostic()
        diag.observe(self.sample(1))
        diag.observe(self.sample(10001, chain=2))
        self.assertEqual(len(diag.windows), 1)
        self.assertEqual(diag.remaining(self.sample(15001, chain=2)['frames']), 15)

    def test_cpu_split(self):
        s = Series()
        for i in range(4):
            s.add(dict(event(i*20+1), cpu_busy_ms=18, cpu_wait_ms=2), i/50)
        self.assertEqual(s.stats(0.1)['cpu_wait_ms'], 2)
        self.assertEqual(s.stats(0.1)['cpu_busy_ms'], 18)

    def test_window_thread_matches_clock_pid_and_whole_interval(self):
        diag = Diagnostic()
        def observe(begin, end, user, pid=42, hz=1000, tid=7):
            diag.counter(dict(start=1, pid=pid, tid=tid, window=dict(
                tid=7, hz=hz, begin=begin, end=end, user=user, kernel=2)))
        observe(1, 1000, 90)
        observe(1100, 2000, 94, tid=8)
        observe(0, 10, 20)
        observe(9000, 10002, 30)
        observe(2000, 3000, 20, pid=2)
        observe(2100, 2300, 25, hz=2000)
        diag.observe(self.sample(1))
        self.assertEqual(diag.windows[0]['window_thread'],
                         dict(tid=7, samples=2, hottest=1, user=92, kernel=2))

    def test_mixed_window_owners_are_not_combined(self):
        diag = Diagnostic()
        for tid in (7, 8):
            diag.counter(dict(start=1, pid=42, tid=tid, window=dict(
                tid=tid, hz=1000, begin=100*tid, end=100*tid+90, user=90)))
        diag.observe(self.sample(1))
        self.assertIsNone(diag.windows[0]['window_thread'])

class TickTests(unittest.TestCase):
    def test_moving_then_stalled(self):
        series = TickSeries()
        for i in range(61):
            series.append((21, 1000, 100*i, min(i, 30)), i/10)
        self.assertEqual(series.summary(6)['status'], 'stalled')
        frame = dict(begin_qpc=500, end_qpc=2500, qpc_hz=1000)
        result = series.summary(6, frame)
        self.assertEqual(result['ticks_per_second'], 10)
        self.assertEqual(result['samples'], 21)
        self.assertEqual(result['status'], 'moving')
        self.assertEqual(series.summary(7)['status'], 'gap')

    def test_resets(self):
        for point in ((1, 1000, 3000, 31), (2, 1000, 2100, 22),
                      (1, 1000, 2100, 0), (1, 1000, 2000, 21),
                      (1, 2000, 2100, 21)):
            series = TickSeries()
            for i in range(21):
                series.append((1, 1000, 100*i, i), i/10)
            series.append(point, 2.1)
            self.assertEqual(series.summary(2.1)['status'], 'sampling')

    def test_no_false_pause(self):
        series = TickSeries()
        for i in range(21):
            series.append((1, 1000, 100*i+500, 0), i/10)
        frame = dict(begin_qpc=0, end_qpc=2500, qpc_hz=1000)
        self.assertEqual(series.summary(2, frame)['status'], 'sampling')
        frame['qpc_hz'] = 2000
        self.assertEqual(series.summary(2, frame)['status'], 'gap')
        for status in ('denied', 'missing', 'unsupported', 'search'):
            series.append(status, 2)
            self.assertEqual(series.summary(2), dict(status=status))
