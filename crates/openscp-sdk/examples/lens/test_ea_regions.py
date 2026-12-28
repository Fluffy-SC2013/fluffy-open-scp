import io
import unittest
from datetime import datetime, timezone

from ea_regions import MIB, report
from test_ea_memory import log


def sample(t, n, size, count, changes):
    stamp = datetime.fromtimestamp(1800000000+t, timezone.utc).isoformat()
    room = (4096-size)*MIB
    return (f"{stamp} regions n={n} free={room} hole={room} count={count} "
            f"ms=1 changes={changes} end\n")


def play():
    frames = [
        sample(4.8, 0, 16, 1, f"1/X/{16*MIB}/{4*MIB},"),
        sample(5.1, 1, 47, 2, f"2/P/{31*MIB}/{7*MIB},"),
        sample(5.5, 2, 47, 2, f"2/P/{31*MIB}/0,"),
        sample(6, 3, 16, 1, "-2,"),
        sample(12, 4, 32, 2, f"3/X/{16*MIB}/{8*MIB},"),
        sample(140.1, 5, 32, 2, f"1/X/{16*MIB}/{2*MIB},"),
    ]
    return "".join(sorted(log().splitlines(keepends=True) + frames,
                          key=lambda line: datetime.fromisoformat(line.split()[0])))


class Regions(unittest.TestCase):
    def test_x86_reuse_and_retention(self):
        first, second = report(io.StringIO(play()+play()))
        self.assertEqual(first, second)
        self.assertEqual(first["min_largest_hole"], 4049)
        load, = first["loads"]
        self.assertEqual(load["phases"]["load"]["released_va"], 31)
        self.assertEqual(load["phases"]["load"]["decommitted"], 7)
        retained = load["retained_60s"]
        self.assertEqual(retained["new_commit_by_reservation_first_seen"], {"city": 8})
        self.assertEqual(retained["by_shape"]["exec_16"]["net_commit"], 6)
        self.assertEqual(retained["by_shape"]["exec_16"]["net_va"], 16)
        self.assertEqual(retained["largest_increases"][0]["id"], 3)

    def test_reject_missing_or_corrupt_deltas(self):
        for text in (play().replace("n=2 ", "n=9 "), play().replace("count=2", "count=9")):
            with self.assertRaises(ValueError):
                list(report(io.StringIO(text)))

    def test_no_false_release_on_partial_log(self):
        first, = report(io.StringIO(play().split("regions n=3")[0]+"regions n=3 "))
        self.assertFalse(first["closed"])
        self.assertNotIn("released_va", first["observed_changes"])
        self.assertEqual(first["observed_changes"]["decommitted"], 7)
        self.assertEqual(first["loads"], [])


if __name__ == "__main__":
    unittest.main()
