import struct
import unittest

from expand_map_environment_stage import GOLDEN_ENVIRONMENT, LANZHOU_ENVIRONMENT, membership_body


class EnvironmentMembershipTest(unittest.TestCase):
    def test_golden_new_and_stock_take_the_expected_original_branch(self):
        for prefix in [bytes.fromhex("81be207a0200"), bytes.fromhex("817c2438")]:
            compare = prefix + struct.pack("<I", GOLDEN_ENVIRONMENT)
            body = membership_body(compare, LANZHOU_ENVIRONMENT)
            self.assertEqual(body[:len(compare)], compare)
            self.assertEqual(body[len(compare):len(compare) + 2], bytes((0x74, len(compare))))
            self.assertEqual(body[-4:], struct.pack("<I", LANZHOU_ENVIRONMENT))
            # Execute the two generated CMPs and their JE's instruction-length
            # effect; the unchanged original JNE consumes the final ZF.
            for actual in [GOLDEN_ENVIRONMENT, LANZHOU_ENVIRONMENT, 0, 0xC8156BE2]:
                zero = actual == struct.unpack("<I", body[len(compare)-4:len(compare)])[0]
                if not zero:
                    zero = actual == struct.unpack("<I", body[-4:])[0]
                self.assertEqual(zero, actual in [GOLDEN_ENVIRONMENT, LANZHOU_ENVIRONMENT])


if __name__ == "__main__":
    unittest.main()
