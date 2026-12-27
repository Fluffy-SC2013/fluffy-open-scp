"""Offline alignment checks for the external EA incident recorder."""
import json
import os
import tempfile
import unittest
from pathlib import Path

from ea_incident import report


class IncidentTests(unittest.TestCase):
    def setUp(self):
        root = Path(__file__).resolve().parents[2] / "tmp"
        base = Path(os.environ["TMP"]).resolve()
        if not base.is_relative_to(root):
            raise RuntimeError("Set TMP to a task folder under repository tmp/")
        scratch = tempfile.TemporaryDirectory(dir=base)
        self.addCleanup(scratch.cleanup)
        self.base = Path(scratch.name)
        self.meta = dict(pid=200, hz=100, start_qpc=1000, end_qpc=9000)
        self.write("session.json", self.meta)
        self.first = "100-333-00001.ndjson"

    def write(self, name, *items):
        (self.base / name).write_text("".join(json.dumps(r)+"\n" for r in items), encoding="utf-8")

    def receipt(self, end=2550, **override):
        data = dict(play="200-1500", hz=100, session="100-333", reason="tick",
                    start_qpc=1500, end_qpc=end, load42=[1200, 0, 0, 0, 0, 0, 2400, 0, 0],
                    tasks={"lane": dict(posted=6, completed=6, pending=0)})
        return {**data, **override}

    def frames(self, *lines):
        (self.base / "present.csv").write_text(
            "pid,qpc_hz,chain,present_qpc\n" + "\n".join(lines), encoding="ascii")

    def test_hang_and_tasks_use_same_clock(self):
        self.write(self.first, self.receipt(2410, tasks={"lane": dict(posted=5, completed=4, pending=1)}),
                   self.receipt(), self.receipt(3000), self.receipt(4400))
        self.write("samples.ndjson", dict(pid=200, qpc=2500, hung=False),
                   dict(pid=200, qpc=3100, hung=True, gpu_dedicated_bytes=0))
        self.frames("200,100,A,2300", "200,100,A,2600", "200,100,B,3400",
                    "203,100,C,2550", "200,1000,D,2500", "200,100,A,9900")
        result = report(self.base, self.base)
        self.assertEqual(result["present_count"], 3)
        self.assertEqual(result["gpu_memory_samples"], 1)
        city = result["cities"][self.first]
        self.assertEqual(city["load_seconds"], 12)
        self.assertEqual(city["tasks_unchanged_s"], 18.5)
        self.assertEqual(city["task_change_after_s"], .1)
        self.assertEqual(city["task_change_by_s"], 1.5)
        self.assertEqual(city["first_window_hung_s"], 7)
        self.assertEqual(city["swapchains"]["A"]["gap_to_hung_s"], 5)
        self.assertEqual(city["swapchains"]["B"]["after_hung"], 1)
        self.assertIsNone(city["swapchains"]["B"]["last_before_hung_s"])

    def test_stale_pid_replay_and_empty_provider_are_not_evidence_of_stall(self):
        self.write(self.first, self.receipt())
        for i, fields in enumerate([dict(start_qpc=10), dict(replay=True),
                                    dict(hz=10), dict(play="3-1500"), dict(end=9100)]):
            self.write(f"101-111-{i}.ndjson", self.receipt(**fields))
        self.frames()
        result = report(self.base, self.base)
        self.assertEqual(list(result["cities"]), [self.first])
        self.assertEqual(result["frame_status"], "unavailable")
        self.assertEqual(result["cities"][self.first]["swapchains"], {})

    def test_reloading_a_second_city_excludes_its_loading_frames_from_first(self):
        self.write(self.first, self.receipt())
        self.write("102-444-00001.ndjson", self.receipt(
            end=8100, play="200-5000", start_qpc=5000, session="102-444",
            load42=[4800, 0, 0, 0, 0, 0, 0, 0, 7]))
        self.frames("200,100,A,2490", "200,100,A,4800")
        first, second = report(self.base, self.base)["cities"].values()
        self.assertEqual(first["swapchains"]["A"]["presents"], 1)
        self.assertEqual(second["swapchains"]["A"]["first_after_s"], 0)
        self.assertIsNone(second["load_seconds"])

    def test_rotation_keeps_the_first_part_and_the_final_receipt(self):
        self.write(self.first, self.receipt())
        self.write("100-333-00002.ndjson", self.receipt(6000, reason="stop"))
        self.frames("200,100,A,2490", "200,100,A,4800")
        result = report(self.base, self.base)
        self.assertEqual(list(result["cities"]), [self.first])
        city = result["cities"][self.first]
        self.assertEqual(city["swapchains"]["A"]["presents"], 2)
        self.assertEqual(city["end_reason"], "stop")
        self.assertEqual(city["last_receipt_s"], 36)

    def test_failure_before_worker_start_still_has_os_timeline(self):
        self.frames("200,100,A,2450", "200,100,B,3300")
        self.write("samples.ndjson", dict(pid=200, qpc=3050, hung=True))
        result = report(self.base, self.base)
        self.assertEqual(result["cities"], {})
        self.assertEqual(result["last_present_before_first_hung_qpc"], 2450)
        self.assertEqual(len(result["near_first_hung"]), 1)

    def test_perf_excludes_load_background_other_chain_and_invalid_metrics(self):
        self.write(self.first, self.receipt())
        lines = ["pid,qpc_hz,chain,present_qpc,foreground_at_poll,gpu_busy_ms,cpu_wait_ms"]
        for q, fg in [(2880, 1), (2900, 1), (2902, 1), (3100, 0), (3700, 1), (3704, 1)]:
            lines.append(f"200,100,A,{q},{fg},0,nan")
        lines.append("200,100,B,3710,1,4,5")
        (self.base / "present.csv").write_text("\n".join(lines), encoding="ascii")
        chains = report(self.base, self.base)["cities"][self.first]["swapchains"]
        self.assertIsNone(chains["B"]["foreground_after_5s"])
        stats = chains["A"]["foreground_after_5s"]
        self.assertEqual(stats["interval_ms"], dict(n=2, p50=20, p95=40, p99=40))
        self.assertEqual(stats["present_rate_hz"], 33.33)
        self.assertIsNone(stats["gpu_busy_ms"])
        self.assertIsNone(stats["cpu_wait_ms"])
        self.assertIsNone(stats["low_1pct_hz"])

    def test_over_budget_costs_only_use_matching_foreground_present(self):
        self.write(self.first, self.receipt())
        lines = [
            "pid,qpc_hz,chain,present_qpc,foreground_at_poll,cpu_busy_ms,cpu_wait_ms,gpu_busy_ms,gpu_time_ms",
            "200,100,A,2900,1,99,99,99,99",
            "200,100,A,2902,1,10,2,6,8",
            "200,100,A,2906,1,31,7,0,0",
            "200,100,A,2999,0,99,99,99,99",
            "200,100,A,3100,1,99,99,99,99",
            "200,100,A,3105,1,nan,8,0,-1",
        ]
        (self.base / "present.csv").write_text("\n".join(lines), encoding="ascii")
        city = report(self.base, self.base)["cities"][self.first]
        stats = city["swapchains"]["A"]["foreground_after_5s"]
        self.assertEqual(stats["over_30fps_budget"], 2)
        self.assertEqual(stats["gpu_time_ms"]["p95"], 8)
        self.assertEqual(stats["cpu_busy_ms"]["n"], 2)
        late = stats["over_30fps_costs"]
        self.assertEqual(late["cpu_busy_ms"], dict(n=1, p50=31, p95=31, p99=31))
        self.assertEqual(late["cpu_wait_ms"]["p95"], 8)
        self.assertIsNone(late["gpu_busy_ms"])
        self.assertIsNone(late["gpu_time_ms"])

    def test_simulation_uses_valid_exclusive_counters_and_never_implies_fps(self):
        b = [0]*32
        b[0], b[1], b[2], b[3] = 20, 60, 8, 7
        b[7], b[8], b[9], b[22] = 10, 48, 2, 29
        route = {"posted": 1, "completed": 1, "pending": 0,
                 "ledger_valid": True, "speed47": [b]+[[0]*32]*3}
        self.write(self.first, self.receipt(tasks={"route": route}),
                   self.receipt(2700, tasks={"route": {**route, "ledger_valid": False}}))
        city = report(self.base, self.base)["cities"][self.first]
        self.assertEqual(city["swapchains"], {})
        stats = city["simulation_entire_session"]
        self.assertEqual(stats["receipt_qpc"], 2550)
        self.assertEqual(stats["by_speed"]["1"], dict(updates=20, mean_ms=30,
                         over_60fps_budget=8, peak_ms=70, walking_ms=5, driving_ms=24, other_ms=1))

    def test_live_snapshot_tolerates_a_partial_last_line(self):
        self.meta.pop("end_qpc")
        self.write("session.json", self.meta)
        self.write("samples.ndjson", dict(pid=200, qpc=2599, hung=True))
        self.write(self.first, self.receipt(), self.receipt(2699))
        with (self.base / self.first).open("a", encoding="utf-8") as f:
            f.write('{"play":')
        result = report(self.base, self.base)
        self.assertEqual(result["first_hung_qpc"], 2599)
        self.assertEqual(result["cities"][self.first]["last_receipt_s"], 1.5)
