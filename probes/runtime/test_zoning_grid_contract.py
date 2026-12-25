import tempfile
from pathlib import Path
import unittest

from zoning_grid_contract import coordinate_replay, inventory, OPERATIONS


class ZoningGridContractTest(unittest.TestCase):
    def test_half_coast_recorded_centers_are_only_anchor_proxies(self):
        # Saved unit centers, deliberately not claimed to be actual parcel corners.
        for point, expected in [([2139.64, -4021.85], [24, 0]),
                                ([3178.19, -4034.30], [28, 0])]:
            r = coordinate_replay([-4096, -4096, 4096, 4096], point)
            self.assertEqual(r['unclampedAnchorChunk'], expected)
            self.assertEqual(r['legacyInsertionChunk'], [6, 0])
            self.assertTrue(r['anchorClamped'])
            self.assertFalse(r['polygonAndMaskVerified'])

    def test_expansion_sizes_keep_256_meter_cells(self):
        for side, cells in [(2048, 8), (4096, 16), (8192, 32)]:
            h = side / 2
            r = coordinate_replay([-h, -h, h, h], [0, 0])
            self.assertEqual(r['spatialCellsAtOriginalResolution'], [cells, cells])

    def test_seams_use_truncation_and_do_not_translate_twice(self):
        r = coordinate_replay([-4096, -4096, 4096, 4096], [-3840, -4096])
        self.assertEqual(r['unclampedAnchorChunk'], [1, 0])
        self.assertFalse(r['anchorClamped'])

    def test_invalid_and_outside_points_fail(self):
        for point in ([4096, 0], [-4097, 0], [float('nan'), 0]):
            with self.assertRaises(ValueError):
                coordinate_replay([-4096, -4096, 4096, 4096], point)

    def test_missing_lifecycle_source_does_not_pass_inventory(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)
            (path / 'Init.c').write_text('for (i=49; i; --i) mChunks[i];')
            r = inventory(path)
            self.assertFalse(r['inventoryComplete'])
            self.assertFalse(r['nativePatchReady'])
            self.assertEqual(len(r['operations']), len(OPERATIONS))
            init = next(x for x in r['operations'] if x['operation'] == 'Init')
            self.assertEqual(init['sites'][0]['line'], 1)
            self.assertEqual(len(init['sha256']), 64)


if __name__ == '__main__':
    unittest.main()
