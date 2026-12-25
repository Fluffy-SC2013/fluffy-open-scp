from unittest import TestCase
from probes.runtime.hotel_sink_gate_audit import gate


class SinkGateTests(TestCase):
    def test_expected_values_stay_paired_with_declared_bit_order(self):
        props = {0x0A810F29: ('Array', 0, [29, 8, 19]),
                 0x0A810F2A: ('Array', 0, [True, False, True])}
        self.assertEqual(gate(props)['requiredSet'], [29, 19])
        self.assertEqual(gate(props)['requiredClear'], [8])
        props[0x0A810F2A] = ('Array', 0, [True])
        with self.assertRaises(ValueError):
            gate(props)
