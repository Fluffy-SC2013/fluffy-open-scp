import random
import unittest
from unittest.mock import patch

from zoning_grid_routing import Layout, MaskIndex, MASK64
from zoning_grid_queries import cell_mask_query, parcel_mask_query, temporary_parcel_query


class ZoningGridQueriesTest(unittest.TestCase):
    def index(self):
        return MaskIndex(Layout((-4096, -4096), (32, 32)))

    def test_cross_cell_hit_is_deduplicated_and_query_marker_is_not_shared(self):
        index = self.index()
        index.upsert(1, (24, 20), [MASK64] * 4)
        cells = [((24, 20), 1), ((25, 20), 1), ((24, 20), 1)]
        self.assertEqual(cell_mask_query(index, cells, 5), [1])
        self.assertEqual(cell_mask_query(index, cells, 5), [1])

    def test_same_parity_far_away_does_not_alias(self):
        index = self.index()
        index.upsert(1, (24, 20), [MASK64] * 4)
        index.upsert(2, (28, 20), [MASK64] * 4)
        self.assertEqual(parcel_mask_query(index, 1, 10), [1])

    def test_neighbor_overlap_and_disjoint_bits(self):
        index = self.index()
        index.upsert(1, (24, 20), [1] * 4)
        index.upsert(2, (25, 21), [1] * 4)
        index.upsert(3, (25, 21), [2] * 4)
        self.assertEqual(set(parcel_mask_query(index, 1, 10)), {1, 2})

    def test_temporary_record_is_cleaned_on_hit_cap_and_exception(self):
        index = self.index()
        index.upsert(1, (24, 20), [MASK64] * 4)
        before = (dict(index.records), {k: dict(v) for k, v in index.buckets.items()})
        self.assertEqual(len(temporary_parcel_query(index, 90, (24, 20), [1] * 4, 1)), 1)
        self.assertEqual((index.records, index.buckets), before)
        with patch('zoning_grid_queries.parcel_mask_query', side_effect=RuntimeError('probe failure')):
            with self.assertRaises(RuntimeError):
                temporary_parcel_query(index, 90, (24, 20), [1] * 4, 5)
        self.assertEqual((index.records, index.buckets), before)

    def test_existing_record_cannot_be_used_as_temporary(self):
        index = self.index()
        index.upsert(1, (24, 20), [1] * 4)
        with self.assertRaises(ValueError):
            temporary_parcel_query(index, 1, (1, 1), [0] * 4, 1)
        self.assertEqual(index.layout.decode(index.records[1][0]), (24, 20))

    def test_invalid_masks_or_cells_are_rejected_even_after_a_possible_hit(self):
        index = self.index()
        index.upsert(1, (0, 0), [1] * 4)
        for tail in [((32, 0), 1), ((0, 0), -1)]:
            with self.assertRaises(ValueError):
                cell_mask_query(index, [((0, 0), 1), tail], 1)

    def test_uncapped_parcel_queries_match_full_scan_of_absolute_cell_masks(self):
        rng = random.Random(29112026)
        index = self.index()
        expanded = {}
        for pid in range(150):
            anchor = (rng.randrange(31), rng.randrange(31))
            masks = [rng.getrandbits(64) for _ in range(4)]
            index.upsert(pid, anchor, masks)
            expanded[pid] = {(x, y): masks[x % 2 | (2 * (y % 2))]
                             for x in (anchor[0], anchor[0] + 1)
                             for y in (anchor[1], anchor[1] + 1)}
        for query, query_masks in expanded.items():
            expected = {pid for pid, target in expanded.items()
                        if any(mask & target.get(cell, 0) for cell, mask in query_masks.items())}
            self.assertEqual(set(parcel_mask_query(index, query, 1000)), expected)


if __name__ == '__main__':
    unittest.main()
