import struct
import unittest

import retail_graphics as graphics
from retail_city_stream import encode
from test_asset_watch import Memory

I = graphics.IDENTITY
P = (1,0,0,0, 0,0,1,1, 0,2,0,0, 0,0,-1,0)


def camera(x):
    world = I[:12]+(x,0,0,1)
    view = I[:12]+(-x,0,0,1)
    clip = graphics.product(P, view)
    return struct.pack('<64f', *world, *view, *P, *clip)


class GraphicsTests(unittest.TestCase):
    def test_torn_or_ambiguous(self):
        data = camera(1)
        self.assertEqual(graphics.viewer(data[:-16]+bytes(16)), [])
        mem = Memory()
        mem.put(0, '4096s', data*2)
        self.assertIsNone(graphics.Observations().sample(mem, 0, 0, 0)[0])

    def test_paused_camera_packet(self):
        mem = Memory()
        obs = graphics.Observations()
        mem.put(0, '4096s', bytes(512)+camera(1))
        first, _ = obs.sample(mem, 0, 0, 70)
        self.assertIsNotNone(first)
        self.assertIsNone(obs.sample(mem, 0, 1, 70)[0])
        mem.put(0, '4096s', bytes(512)+camera(2))
        second, record = obs.sample(mem, 0, 2, 70)
        self.assertTrue(record['pose_changed'])
        wire, _ = encode(dict(environment=1,tick=70), 2, 70, [], {}, second)
        self.assertEqual(len(wire), 101)
        self.assertEqual(wire[36], 1)
        self.assertEqual(struct.unpack_from('<16f',wire,37), second)

    def test_agent_position_never_becomes_building_edit(self):
        mem = Memory()
        header = bytearray(4096)
        struct.pack_into('<9I',header,0x168,65536,65592,65592,70000,70004,70004,80000,80001,80001)
        mem.put(0,'4096s',header)
        mem.put(70000,'<I',123)
        obs = graphics.Observations()
        for x in (10,11):
            mem.put(65536,'<I4f36x',0,x,1,2,1)
            matrix, record = obs.sample(mem,0,x,x)
            self.assertIsNone(matrix)
            self.assertEqual(record['slot_deltas'], x-10)
