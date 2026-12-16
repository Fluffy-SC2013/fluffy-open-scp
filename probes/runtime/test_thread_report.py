import unittest

from thread_report import correlate, metrics


class ThreadTests(unittest.TestCase):
    def setUp(self):
        self.events = [dict(pid='3', qpc_hz='1000', present_qpc=t,
                            cpu_busy_ms=v, cpu_wait_ms='NaN')
                       for t,v in [(10,'0'),(60,'41'),(140,'75')]]
        self.counters = [dict(pid=3, start=42, hz=1000, begin=0, end=200,
                              window=dict(tid=7, cpu=92, kernel=3))]
        self.samples = [dict(pid=3, start=42, hz=1000, tid=7, thread_start=43,
                             role='window', begin=t, end=t+5, state=state,
                             reason='UserRequest' if state=='Wait' else '')
                        for t,state in [(20,'Ready'),(58,'Running'),(71,'Wait'),(100,'Running')]]

    def report(self):
        return correlate(self.samples,self.events,self.counters,0,200)

    def test_complete_samples_only(self):
        report = self.report()
        self.assertEqual(report['acquired'],4)
        self.assertEqual(report['retained'],3)
        self.assertEqual(report['query_median_ms'],5)
        self.assertEqual(report['at_most_50ms']['states'],dict(Ready=1))
        self.assertEqual(report['over_50ms']['states'],dict(Wait=1,Running=1))
        self.assertEqual(report['over_50ms']['wait_reasons'],dict(UserRequest=1))
        self.assertEqual(report['long_intervals'][0]['max_gap_ms'],35)

    def test_missing_samples_do_not_imply_waiting(self):
        self.samples=self.samples[:1]
        report=self.report()
        self.assertEqual(report['over_50ms']['sampled_intervals'],0)
        self.assertEqual(report['long_intervals'][0]['states'],{})

    def test_mixed_identity_or_time_rejected(self):
        original=self.samples[-1]
        for key in ('tid','pid','start','hz','thread_start','begin'):
            self.samples[-1]=dict(original,**{key:1})
            with self.assertRaises(ValueError):
                self.report()
        self.samples[-1]=original
        self.counters[0]['window']['tid']=9
        with self.assertRaises(ValueError):
            self.report()
        self.counters=[]
        with self.assertRaises(ValueError):
            self.report()

    def test_metrics_separate_window_and_present(self):
        result=metrics(self.events,self.counters)
        self.assertEqual(result['at_most_50ms']['cpu_busy_ms']['median'],41)
        self.assertEqual(result['over_50ms']['cpu_busy_ms']['median'],75)
        self.assertIsNone(result['over_50ms']['cpu_wait_ms']['median'])
        self.assertEqual(result['window_threads'][0]['cpu']['median'],92)
