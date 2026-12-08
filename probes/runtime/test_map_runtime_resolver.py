import struct
import unittest

from map_runtime_resolver import resolve

# Small instruction fixtures from the user's read-only retail capture, 2026-12-08.
PROJECTION = bytes.fromhex('d9053837d200d91c24505152e84cbfffffd9430483c40cd95c24040fb7c7d9053837d2008d4c2414d91c2450518d54247052e826bfffff')
STAMP = bytes.fromhex('f30f103dfc37d0000f28e0f30f58c20f28d9f30f5ce2f30f58caf30f5cdaf30f5cf70f28d6f30f5cef')
ZONING = bytes.fromhex('566810235d0068200886006a318bf16a2456e81a662300')


class ResolverTests(unittest.TestCase):
    def read(self, address, length):
        self.assertEqual(length, 4)
        return {0xd23738: struct.pack('<f', 2048),
                0xd037fc: struct.pack('<f', 1024)}.get(address, b'\0'*4)

    def sections(self):
        return [(0x6824e3, PROJECTION), (0xc0a68a, STAMP), (0x8608f0, ZONING)]

    def test_real_instruction_anchors(self):
        result = resolve(self.sections(), self.read)
        self.assertEqual(result['projection']['helper'], 0x67e440)
        self.assertEqual(result['stamp']['site'], 0xc0a68a)
        self.assertEqual(result['zoning_constructor']['chunks'], 49)

    def test_moved_functions_do_not_require_fixed_addresses(self):
        shifted = [(a+0x10000, c) for a,c in self.sections()]
        result = resolve(shifted, self.read)
        self.assertEqual(result['projection']['site'], 0x6924e3)

    def test_duplicate_is_rejected(self):
        with self.assertRaises(ValueError):
            resolve(self.sections() + [(0x900000, PROJECTION)], self.read)

    def test_missing_or_truncated_is_rejected(self):
        for length in range(len(PROJECTION)):
            with self.assertRaises(ValueError):
                resolve([(0x6824e3, PROJECTION[:length])] + self.sections()[1:], self.read)

    def test_different_width_is_rejected(self):
        with self.assertRaises(ValueError):
            resolve(self.sections(), lambda a,n: struct.pack('<f', 8192))

    def test_mismatched_axis_or_callee_is_rejected(self):
        for offset in (32, 51):
            code = bytearray(PROJECTION)
            code[offset] ^= 1
            with self.assertRaises(ValueError):
                resolve([(0x6824e3, bytes(code))] + self.sections()[1:], self.read)


if __name__ == '__main__':
    unittest.main()
