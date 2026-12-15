import struct
import unittest
from pathlib import Path
from unittest.mock import patch

import retail_scene
from asset_watch import DAY_PERIOD
from test_asset_watch import Memory


class IdentityTests(unittest.TestCase):
    def setUp(self):
        self.mem = Memory()
        self.game, self.graphics = 0x20000, 0x30000
        self.env = 0xf3ee9272
        g = self.game
        self.mem.put(g, '<I', 0x401000)
        self.mem.put(g+16, '<I', 0x50000)
        self.mem.put(0x50000, '<I', 0x402000)
        self.mem.put(0x4020d0, '<I', 0x403000)
        self.mem.put(g+0x3d4, '<I', self.env)
        self.mem.put(g+0x18a4, '<II', 0x60000, 0x60004)
        self.mem.put(g+0x18d4, '<II', 0x70000, 0x70004)
        self.mem.put(0x60000, '<I', DAY_PERIOD)
        self.mem.put(0x70000, '<f', 0.2)
        self.mem.put(g+0x554, '<II', 0x80000, 0x80380)
        self.mem.put(g+0x584, '<II', 0x90000, 0x90004)
        self.owner(self.graphics)
        self.stats = {}

    def owner(self, addr):
        self.mem.put(addr, '<I', 0x404000)
        self.mem.put(addr+12, '<I', self.game)
        self.mem.put(addr+0x10c, '<II', 0xa0000, 0xa0128)

    def discover(self):
        with patch.object(retail_scene, 'private_blocks', side_effect=lambda *a: self.mem.blocks.items()):
            return retail_scene.discover(self.mem, dict(base=0x400000, size=0x10000),
                                         dict(environment=self.env), Path('unused.stop'), stats=self.stats)

    def test_recheck(self):
        city = self.discover()
        self.assertEqual(city.game, self.game)
        self.mem.put(self.graphics+12, '<I', 0)
        with self.assertRaisesRegex(ValueError, 'changed'):
            city.check(self.mem, self.env)

    def test_reject_wrong_clock(self):
        self.mem.put(0x60000, '<I', 0)
        with self.assertRaisesRegex(ValueError, 'missing'):
            self.discover()
        self.assertEqual(self.stats['clocks'], 0)

    def test_reject_ambiguous(self):
        self.owner(0xb0000)
        with self.assertRaisesRegex(ValueError, 'ambiguous'):
            self.discover()
