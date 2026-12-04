import unittest
import random

from zoning_grid_routing import Layout, MaskIndex, MASK64


class ZoningGridRoutingTest(unittest.TestCase):
    def test_chunk_dimensions_and_handles(self):
        for cells, chunks in [(8, 7), (16, 15), (32, 31)]:
            layout = Layout((0, 0), (cells, cells))
            self.assertEqual(layout.chunks, (chunks, chunks))
            for y in range(chunks):
                for x in range(chunks):
                    self.assertEqual(layout.decode(layout.encode((x, y))), (x, y))

    def test_last_cell_uses_previous_anchor(self):
        layout = Layout((-1024, -1024), (8, 8))
        self.assertEqual(layout.anchor((1000, 1000)), (6, 6))
        candidates, q, _ = layout.point_route((1000, 1000))
        self.assertEqual(candidates, [48])
        self.assertEqual(q, 3)

    def test_all_four_cells_of_one_anchor_are_queryable(self):
        layout = Layout((0, 0), (32, 32))
        index = MaskIndex(layout)
        index.upsert(91, (24, 20), [MASK64] * 4)
        for x in (24, 25):
            for y in (20, 21):
                self.assertEqual(index.point_query((x * 256 + 16, y * 256 + 16), 1), [91])
        self.assertEqual(index.point_query((26 * 256 + 16, 20 * 256 + 16), 1), [])

    def test_subcell_axes_match_native_shift_order(self):
        layout = Layout((0, 0), (8, 8))
        _, q, bit = layout.point_route((32 * 3 + 1, 32 * 5 + 1))
        self.assertEqual((q, bit), (0, 1 << 29))
        index = MaskIndex(layout)
        index.upsert(10, (0, 0), [bit, 0, 0, 0])
        self.assertEqual(index.point_query((97, 161), 3), [10])
        self.assertEqual(index.point_query((161, 97), 3), [])

    def test_move_remove_reset_and_shutdown(self):
        index = MaskIndex(Layout((0, 0), (32, 32)))
        index.upsert(1, (0, 0), [MASK64] * 4)
        index.upsert(1, (28, 0), [MASK64] * 4)
        self.assertEqual(index.point_query((1, 1), 1), [])
        self.assertEqual(index.point_query((28 * 256 + 1, 1), 1), [1])
        index.remove(1)
        self.assertEqual(index.records, {})
        self.assertEqual(index.buckets, {})
        index.shutdown()
        with self.assertRaises(ValueError):
            index.point_query((1, 1), 1)
        index.reset()
        self.assertEqual(index.point_query((1, 1), 1), [])

    def test_hit_limit_and_invalid_update_keep_existing_record(self):
        index = MaskIndex(Layout((0, 0), (8, 8)))
        for parcel_id in (1, 2):
            index.upsert(parcel_id, (0, 0), [MASK64] * 4)
        self.assertEqual(len(index.point_query((1, 1), 1)), 1)
        with self.assertRaises(ValueError):
            index.upsert(1, (0, 0), [-1] * 4)
        self.assertEqual(len(index.point_query((1, 1), 3)), 2)

    def test_rectangular_layout_uses_x_stride(self):
        layout = Layout((0, 0), (16, 8))
        self.assertEqual(layout.encode((14, 6)), 104)
        self.assertEqual(layout.decode(104), (14, 6))

    def test_boundaries_and_half_open_domain_are_explicit(self):
        layout = Layout((-4096, -4096), (32, 32))
        self.assertEqual(layout.point_route((-4096, -4096)), ([0], 0, 1))
        self.assertEqual(layout.point_route((-3840, -4096))[0], [0, 1])
        for point in ((4096, 0), (-4097, 0), (float('nan'), 0)):
            with self.assertRaises(ValueError):
                layout.point_route(point)

    def test_queries_match_full_scan_without_using_bucket_routes(self):
        rng = random.Random(20261128)
        layout = Layout((-4096, -4096), (32, 32))
        index = MaskIndex(layout)
        source = []
        for parcel_id in range(300):
            anchor = (rng.randrange(31), rng.randrange(31))
            masks = [rng.getrandbits(64) for _ in range(4)]
            index.upsert(parcel_id, anchor, masks)
            source.append((parcel_id, anchor, masks))
        for _ in range(500):
            # Interior subcell centers avoid any unresolved endpoint semantics.
            sx, sy = rng.randrange(256), rng.randrange(256)
            point = (-4096 + sx * 32 + 16, -4096 + sy * 32 + 16)
            cx, cy = sx // 8, sy // 8
            q = cx % 2 + 2 * (cy % 2)
            bit = 1 << ((sx % 8) * 8 + sy % 8)
            expected = {pid for pid, (ax, ay), masks in source
                        if ax <= cx <= ax + 1 and ay <= cy <= ay + 1 and masks[q] & bit}
            self.assertEqual(set(index.point_query(point, 1000)), expected)


if __name__ == '__main__':
    unittest.main()
