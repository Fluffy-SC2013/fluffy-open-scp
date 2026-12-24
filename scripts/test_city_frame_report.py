import unittest
from city_frame_report import analyze, intervals


class FrameReportTests(unittest.TestCase):
    header = "Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents"

    def test_hitch_is_retained(self):
        result = intervals([16] * 98 + [40, 120])
        self.assertEqual((result["p95_ms"], result["p99_ms"]), (16, 40))
        self.assertEqual(result["over_33_33ms"], 2)
        self.assertEqual(result["over_50ms"], 1)
        self.assertEqual(result["slowest_1pct_fps"], 8.33)

    def test_independent_streams_and_window(self):
        lines = [self.header, "EA.exe,1,0,0,2"]
        for pid, chain in [(1, "a"), (2, "a"), (1, "b")]:
            for t in [0, 1, 2, 3]:
                lines.append(f"SimCity.exe,{pid},{chain},{t},{20 if t==2 else 500}")
        results = analyze(lines, 1, 3)
        self.assertEqual(len(results), 3)
        for stream in results:
            self.assertEqual(stream["present"]["mean_fps"], 50)
            self.assertIsNone(stream["display"])
            self.assertIsNone(stream["dropped"])

    def test_dropped_is_not_displayed(self):
        result = analyze([self.header + ",Dropped,msBetweenDisplayChange",
                          "SimCity64.exe,2,1,0,0,0,0",
                          "SimCity64.exe,2,1,.01,10,1,NA",
                          "SimCity64.exe,2,1,.02,10,0,20"])[0]
        self.assertEqual(result["present"]["mean_fps"], 100)
        self.assertEqual(result["display"]["mean_fps"], 50)
        self.assertEqual(result["dropped"], 1)

    def test_invalid_samples_are_not_a_pass(self):
        for lines in [[], [self.header], [self.header, "SimCity.exe,2,1,1,1", "SimCity.exe,2,1,2,nan"]]:
            with self.assertRaises(ValueError):
                analyze(lines)


if __name__ == "__main__":
    unittest.main()
