from pathlib import Path
import unittest

from zoning_grid_routing import Layout, MaskIndex, MASK64
from zoning_polygon_raster import load_tables, rasterize, polygon_query


EVIDENCE = Path(__file__).resolve().parent / 'fixtures/zoning-raster-dev.json'


class ZoningPolygonRasterTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tables = load_tables(EVIDENCE)

    def layout(self):
        return Layout((0, 0), (32, 32))

    def test_clockwise_full_cell_and_reversed_winding(self):
        polygon = [(0, 0), (0, 256), (256, 256), (256, 0)]
        masks = dict(rasterize(self.layout(), polygon, self.tables))
        self.assertEqual(masks[(0, 0)], MASK64)
        # Native half-plane routine is winding dependent; never auto-normalize.
        self.assertEqual(rasterize(self.layout(), polygon[::-1], self.tables), [])

    def test_small_square_uses_conservative_edge_cells(self):
        masks = dict(rasterize(self.layout(), [(64, 64), (64, 128), (128, 128), (128, 64)], self.tables))
        # Native +32 offsets conservatively include both boundary subcell columns.
        expected = sum(1 << (8 * x + y) for x in range(2, 5) for y in range(2, 5))
        self.assertEqual(masks[(0, 0)], expected)

    def test_cross_cell_and_far_map_queries(self):
        index = MaskIndex(self.layout())
        index.upsert(1, (24, 20), [MASK64] * 4)
        index.upsert(2, (0, 0), [MASK64] * 4)
        polygon = [(6300, 5300), (6300, 5450), (6450, 5450), (6450, 5300)]
        self.assertEqual(polygon_query(index, polygon, self.tables, 10), [1])
        self.assertGreater(len(rasterize(index.layout, polygon, self.tables)), 1)

    def test_cyclic_vertex_rotation_and_short_duplicate_edge(self):
        polygon = [(31, 64), (96, 210), (220, 80)]
        reference = rasterize(self.layout(), polygon, self.tables)
        self.assertTrue(reference)
        for offset in (1, 2):
            self.assertEqual(rasterize(self.layout(), polygon[offset:] + polygon[:offset], self.tables), reference)
        self.assertEqual(rasterize(self.layout(), [polygon[0]] + polygon, self.tables), reference)

    def test_translation_by_whole_cells_preserves_masks(self):
        polygon = [(31, 64), (96, 210), (220, 80)]
        original = rasterize(self.layout(), polygon, self.tables)
        shifted = rasterize(self.layout(), [(x + 6144, y + 5120) for x, y in polygon], self.tables)
        self.assertEqual(shifted, [((x + 24, y + 20), mask) for (x, y), mask in original])

    def test_map_upper_boundary_and_invalid_vertices(self):
        self.assertTrue(rasterize(self.layout(), [(7936, 7936), (7936, 8192), (8192, 8192), (8192, 7936)], self.tables))
        for polygon in [[], [(0, 0), (1, 1)], [(0, 0), (0, 20), (9000, 0)]]:
            with self.assertRaises(ValueError):
                rasterize(self.layout(), polygon, self.tables)


if __name__ == '__main__':
    unittest.main()
