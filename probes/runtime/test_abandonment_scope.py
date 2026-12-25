import unittest

from .abandonment_scope import ABANDONED, RCI_CATEGORY, RCI_ZONES, abandoned_growth_candidate


class ScopeTests(unittest.TestCase):
    def candidate(self, **changes):
        row = dict(props={0x0AFE27B1: ("Key", 0, RCI_CATEGORY), 0x092F9CB4: ("Key", 0, 42)},
                   flags=ABANDONED, unit_ref=(20, 4), lot_ref_owner=(20, 4),
                   lot_zone=next(iter(RCI_ZONES)), grown_by_zoning=True, standalone=True,
                   pending_destroy=False)
        return abandoned_growth_candidate(**{**row, **changes})

    def test_only_abandoned_growth(self):
        for zone in RCI_ZONES:
            self.assertTrue(self.candidate(lot_zone=zone))
        for bit in (12, 13, 14, 15, 16, 20, 22, 27, 38):
            self.assertFalse(self.candidate(flags=ABANDONED | (1 << bit)))
        for flags in (0, 1 << 22, 1 << 15, None):
            self.assertFalse(self.candidate(flags=flags))

    def test_unrelated_or_stale(self):
        for change in (dict(grown_by_zoning=False), dict(grown_by_zoning=None),
                       dict(standalone=False), dict(pending_destroy=True), dict(lot_zone=0),
                       dict(lot_ref_owner=(20, 5)), dict(unit_ref=None, lot_ref_owner=None),
                       dict(props={0x0AFE27B1: ("Key", 0, 0x406CCC43), 0x092F9CB4: ("Key", 0, 42)}),
                       dict(props={0x0AFE27B1: ("Key", 0, RCI_CATEGORY)})):
            with self.subTest(change=change):
                self.assertFalse(self.candidate(**change))
