import struct
import unittest
from test_asset_watch import Memory
import retail_traffic as rt


class TrafficTests(unittest.TestCase):
    def setUp(self):
        m = self.m = Memory()
        self.sampler = rt.Traffic(dict(base=0x400000, size=0x10000))
        m.put(0x264, '<II', 0x10000, 0x10008)
        m.put(0x274, '<II', 0x11000, 0x11010)
        m.put(0x10000, '<II', 0x20000, 0x30000)
        m.put(0x11000, '<IiIi', 0x54abdf8c, 0, 0xe7565405, 1)
        m.put(0x40014, '<II', 0x50000, 0x50000+2*92)
        for i, link in enumerate([0x1dc, 0x160]):
            manager = 0x20000+i*0x10000
            m.put(manager, '<I', 0x401000)
            m.put(manager+12, '<I', 0x40000)
            buckets = 0x60000+i*16
            node = 0x70000+i*1024
            m.put(manager+0x1d0, '<4I', 0, buckets, 2, 1)
            m.put(buckets, '<II', *([node, 0] if not i else [0, node]))
            m.put(node, f'<II{link-8}xI', i, 0x402000+i*16, 0)

    def test_catalog_matches_parallel_index(self):
        m = Memory()
        m.put(0x180, '<11I260x', 0x20000,0x20000,0x20350,0x30000,
              0x200d4,0x20000,0x20350,0x30000,0x40000,0x40008,0x40008)
        m.put(0x30000, '<I', 0x20000)
        m.put(0x20000, '<III', 0,0x50000,101)
        m.put(0x50000, '<III52x', 101,0xB1B104,0x4000C600)
        m.put(0x40000, '<II', 101,0)
        self.assertEqual(rt.entry_catalog(m,0)['entries'][0]['graphics'], [101,0x4000C600])
        m.put(0x40000, '<II', 102,0)
        with self.assertRaises(ValueError):
            rt.entry_catalog(m,0)

    def take(self, tick, age=1):
        self.m.put(rt.SIM_TICK_OFFSET, '<I', tick)
        for i in (0,1):
            self.m.put(0x50000+i*92, '<52xi4x8f', 91+i, tick+i, 2, 3, 1, 0, 0, 1, age)
        return self.sampler.sample(self.m, 0, tick)

    def test_positions_and_reused_slots(self):
        first = self.take(1)
        self.assertEqual(first['pedestrians']['points'][0][:5], [1,92,2,2,3])
        self.assertIsNone(self.take(1))
        for sample in self.take(2).values():
            self.assertEqual(sample['moved'], 1)
        self.assertEqual(self.take(3,0)['vehicles']['moved'], 0)

    def test_cycle_isolated_from_pedestrians(self):
        self.m.put(0x70000, '<II468xI', 0, 0x402000, 0x70000)
        result = self.take(1)
        self.assertEqual(result['vehicles']['error'], 'hash_chain')
        self.assertEqual(result['pedestrians']['sampled'], 1)

    def test_cross_tick_does_not_commit(self):
        self.take(1)
        self.assertEqual(self.sampler.sample(self.m, 0, 2), dict(error='tick_changed'))
        self.assertEqual(self.sampler.last_tick, 1)
        self.assertEqual(self.sampler.stats['vehicles']['ticks'], 1)

    def test_missing_is_not_zero(self):
        self.m.put(0x11000, '<IiIi', 1,0,2,1)
        self.assertEqual(self.take(1), dict(error='missing_vehicles'))
