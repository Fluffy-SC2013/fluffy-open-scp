import json
import os
from pathlib import Path
import struct
import unittest
from unittest.mock import patch

import retail_city_stream as feed


def fixture():
    if 'OPENSCP_STREAM_BINDINGS' in os.environ:
        return json.loads(Path(os.environ['OPENSCP_STREAM_BINDINGS']).read_text())
    rows = [[(i+1) << 32 | i, 55, 1, 2, 3, [1,0,0,0,0,1,0,0,0,0,1,0,i+1,i+2,3,1]]
            for i in range(12)]
    return dict(environment=4, tick=8, units=rows)


class Memory:
    def __init__(self, scene):
        self.tick = scene['tick']
        self.data = {}
        count = max(b[0] & 0xffffffff for b in scene['units']) + 1
        for addr, base, stride in [(0x554, 0x100000, feed.STRIDE), (0x584, 0x9000000, 4)]:
            self.data[addr] = struct.pack('<II', base, base + stride * count)
        self.rows = []
        for binding in scene['units']:
            slot = binding[0] & 0xffffffff
            raw = bytearray(feed.STRIDE)
            struct.pack_into('<I', raw, 12, binding[1])
            struct.pack_into('<3f', raw, 144, *binding[-1][12:15])
            self.data[0x100000 + slot * feed.STRIDE] = raw
            self.data[0x9000000 + slot * 4] = b'abcd'
            self.rows.append((binding, raw, b'abcd'))

    def read(self, addr, size):
        assert len(self.data[addr]) == size
        return bytes(self.data[addr])

    def u32(self, addr):
        assert addr == feed.TICK_OFFSET
        return self.tick


class Tests(unittest.TestCase):
    def setUp(self):
        self.scene = fixture()
        self.memory = Memory(self.scene)

    @patch.object(feed.time, 'sleep')
    @patch.object(feed, 'discover_game')
    def test_discovery_retry_is_bounded(self, discover, sleep):
        stop = Path('unused.stop')
        discover.side_effect = [ValueError('asset_city_missing'), (1, 2, None), (1, 2, 3)]
        self.assertEqual(feed.locate(None, 0, stop, 3), (1, 2, 3))
        self.assertEqual(sleep.call_count, 2)
        discover.side_effect = ValueError('asset_city_missing')
        with self.assertRaisesRegex(ValueError, 'asset_city_missing'):
            feed.locate(None, 0, stop, 3)
        self.assertEqual(discover.call_count, 6)

    @patch.object(feed, 'discover_game')
    def test_no_retry_on_ambiguity_or_cancel(self, discover):
        discover.side_effect = [ValueError('asset_city_ambiguous'), None]
        with self.assertRaisesRegex(ValueError, 'asset_city_ambiguous'):
            feed.locate(None, 0, Path('unused.stop'), 3)
        with self.assertRaises(InterruptedError):
            feed.locate(None, 0, Path('unused.stop'), 3)
        self.assertEqual(discover.call_count, 2)

    def test_ambiguous(self):
        with self.assertRaises(ValueError):
            feed.calibrate(self.memory.rows[:7])
        for _, raw, _ in self.memory.rows:
            raw[200:212] = raw[144:156]
        with self.assertRaises(ValueError):
            feed.calibrate(self.memory.rows)

    @patch.object(feed, 'assert_city')
    def test_sparse(self, guard):
        def take(current):
            return feed.snapshot(self.memory, (1,0,3,4), self.scene, current)
        calibrated = take(None)
        self.assertEqual(calibrated[0], 144)
        key = calibrated[1][0][0][0]
        slot = key & 0xffffffff
        raw = self.memory.data[0x100000 + slot * feed.STRIDE]
        original = bytes(raw)
        packets = []
        previous = {}
        for seq, dx in enumerate([0, 10, 10, 0]):
            x, = struct.unpack_from('<f', original, 144)
            struct.pack_into('<f', raw, 144, x + dx)
            tick, samples = take(calibrated)
            packet, previous = feed.encode(self.scene, seq, tick, samples, previous)
            packets.append(packet)
        self.assertEqual(list(map(len, packets)), [37,121,37,121])
        self.assertEqual(struct.unpack_from('<Q', packets[1], 37)[0], key)
        self.memory.data[0x9000000 + slot*4] = b'efgh'
        with self.assertRaises(ValueError):
            take(calibrated)
        if 'OPENSCP_STREAM_OUTPUT' in os.environ:
            Path(os.environ['OPENSCP_STREAM_OUTPUT']).write_bytes(b''.join(packets))

    @patch.object(feed, 'assert_city')
    def test_torn_tick(self, guard):
        with patch.object(self.memory, 'u32', side_effect=[10,11]):
            self.assertIsNone(feed.snapshot(self.memory, (1,0,3,4), self.scene, None))


if __name__ == '__main__':
    unittest.main()
