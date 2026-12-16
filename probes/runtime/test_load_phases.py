import os
import unittest

from load_phases import ProcessCounters, phases
from scp5_report import simulation, summarize


def sample(ms, cpu, reads):
    return dict(ns=ms*1000000, cpu_100ns=cpu*10000, created=1,
                reads=reads, read_bytes=reads*32, foreground=True)


class PhaseTests(unittest.TestCase):
    def setUp(self):
        self.samples = [sample(0,0,0),sample(50,100,0),sample(120,160,2),sample(200,200,3)]
        self.marks = [self.samples[i]['ns'] for i in (0,2,3)]

    def test_counter_deltas_and_brackets(self):
        self.samples[1]['foreground'] = False
        result = phases(self.marks,self.samples)
        first = result['enter_to_visible']
        self.assertFalse(first['foreground_all'])
        self.assertEqual(first['mean_busy_cores'],1.333)
        self.assertEqual(first['max_gap_ms'],70)
        self.assertEqual(result['first_process_read_window_ms'],[50,120])
        self.assertEqual(result['visible_to_ready']['read_bytes'],32)
        for s in self.samples:
            s['read_bytes'] = s['reads'] = 0
        self.assertIsNone(phases(self.marks,self.samples)['first_process_read_window_ms'])

    def test_invalid_data_rejected(self):
        for change in [dict(created=2),dict(ns=0),dict(reads=5),dict(cpu_100ns=-1)]:
            samples = self.samples.copy()
            samples[1] = dict(samples[1], **change)
            with self.assertRaises(ValueError):
                phases(self.marks,samples)
        with self.assertRaises(ValueError):
            phases([0,1,200000000],self.samples)

    @unittest.skipUnless(os.name=='nt','Windows process counters')
    def test_live_self(self):
        c = ProcessCounters(os.getpid())
        try:
            samples = [c.sample(True) for _ in range(3)]
            phases([s['ns'] for s in samples], samples)
        finally:
            c.close()

    def test_tick_envelopes_and_strict_thresholds(self):
        clip = [dict(sequence=i, tick=t, benchmark=dict(qpc=i*100))
                for i,t in enumerate([7,7,8,9,10,11])]
        events = [dict(chain='1',pid='1',qpc_hz=1000,present_qpc=t,
                       between_presents_ms=ms,foreground_at_poll='1')
                  for t,ms in [(0,1),(50,50),(150,100),(460,310)]]
        report = summarize(events,[],0,500)
        self.assertEqual([report[k] for k in ['over_50ms','over_100ms','over_300ms']],[2,1,1])
        info = simulation(clip,events)
        self.assertEqual(info['ticks_per_second'],8)
        self.assertEqual(info['long_present_windows'][0]['tick_window'],[7,8])
        self.assertIsNone(info['vehicles_median'])
        self.assertEqual(info['tick_windows']['unchanged'],dict(intervals=1,over_50ms=0))
        self.assertEqual(info['tick_windows']['advanced'],dict(intervals=2,over_50ms=2))
        clip[3]['tick'] = 0
        with self.assertRaises(ValueError):
            simulation(clip,events)
