import struct
import tempfile
import unittest
from pathlib import Path

from map_runtime_snapshot import capture, section_ranges


class SnapshotTests(unittest.TestCase):
    def setUp(self):
        self.data = bytearray(0x5000)
        self.data[:2] = b'MZ'
        struct.pack_into('<I', self.data, 60, 0x80)
        self.data[0x80:0x84] = b'PE\0\0'
        struct.pack_into('<HH', self.data, 0x84, 0x14c, 3)
        struct.pack_into('<H', self.data, 0x94, 0xe0)
        self.table = 0x178
        for i, (name, flags) in enumerate([(b'.text', 0x60000020), (b'.rdata', 0x40000040), (b'.data', 0xc0000040)]):
            at = self.table+i*40
            struct.pack_into('<8sIII', self.data, at, name, 0x1000, (i+1)*0x1000, 0x1000)
            struct.pack_into('<I', self.data, at+36, flags)
        self.module = {'base': 0x400000, 'size': len(self.data)}

    def read(self, address, size):
        return bytes(self.data[address-0x400000:address-0x400000+size])

    def test_only_code_and_constants_are_captured(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / 'capture'
            report = capture(self, self.module, out)
            self.assertEqual([x['name'] for x in report['sections']], ['.text', '.rdata'])
            self.assertTrue((out / 'metadata.json').is_file())
            self.assertFalse((out / 'section-2.bin').exists())

    def test_outside_and_overlap_are_rejected(self):
        for rva in (0x1000, 0x5000):
            struct.pack_into('<I', self.data, self.table+40+12, rva)
            with self.assertRaises(ValueError):
                section_ranges(self, self.module)

    def test_non_x86_is_rejected(self):
        struct.pack_into('<H', self.data, 0x84, 0x8664)
        with self.assertRaises(ValueError):
            section_ranges(self, self.module)


if __name__ == '__main__':
    unittest.main()
