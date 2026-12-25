import unittest
from city_frame_scenes import compare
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

    def test_comparable_windows(self):
        data = [self.header]
        for start, ms in enumerate((10, 20, 25, 40, 10)):
            for i in range(0, 1000, ms):
                data.append(f"SimCity.exe,1,a,{start+i/1000},{ms}")
        csv = "\n".join(data)
        result = compare(csv, [0, 1, 2, 3, 4], 1)
        self.assertEqual(result["delta_ms"]["present"]["running_minus_paused_traffic"], 15)
        self.assertEqual(result["delta_ms"]["present"]["traffic_minus_empty_paused"], 15)
        self.assertIsNone(result["delta_ms"]["display"]["traffic_minus_empty_paused"])
        self.assertEqual(result["scenes"]["traffic_running"]["present"]["over_16_67ms"], 24)
        for invalid in ([0, 0, 1, 2], [0, 1, 2, 4.5], [0, 1, 2, float("nan")]):
            with self.assertRaises(ValueError):
                compare(csv, invalid, 1)
        with self.assertRaises(ValueError):
            compare(csv.replace(",1,a,3", ",2,a,3"), [0, 1, 2, 3], 1)

    def test_invalid_samples_are_not_a_pass(self):
        for lines in [[], [self.header], [self.header, "SimCity.exe,2,1,1,1", "SimCity.exe,2,1,2,nan"]]:
            with self.assertRaises(ValueError):
                analyze(lines)


if __name__ == "__main__":
    unittest.main()
