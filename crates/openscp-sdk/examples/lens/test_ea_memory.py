import io
import json
import unittest
from datetime import datetime, timezone

from ea_memory import MIB, gate, report


def log(peak=3600, private=2800, working=1900, *, gap=None, read=100, steps=30):
    epoch = 1800000000
    lines = []

    def put(t, message):
        stamp = datetime.fromtimestamp(epoch + t, timezone.utc).isoformat()
        lines.append(f"{stamp} {message}\n")

    put(0, "armed ea=70 runtime=abc")
    put(0, "start pid=42")
    for t in range(151):
        if gap and t in gap:
            continue
        va = 1200 if t < 5 else peak if t <= 80 else 2400
        put(t, f"memory virtual={va*MIB} private={private*MIB} working_set={working*MIB}")
    for seq, reason in [(0, "interval"), (1, "stop")]:
        a = [0] * 96
        a[0], a[6], a[26] = 95, 101, read
        session = f"{(epoch+10)*10**9}-137"
        row = dict(session=session, seq=seq, reason=reason, play="42-101", replay=False,
                   start_qpc=100, end_qpc=170, hz=1, io_errors=0, skipped=0, load42=a,
                   tasks=dict(route=dict(sim_steps=steps)))
        put(152, f"receipt {session}-00001.ndjson {json.dumps(row)}")
    put(153, "exit pid=42 code=0x00000000")
    put(154, "complete pid=42")
    return "".join(lines)


def run(text, pid=None):
    return report(io.StringIO(text), pid)


class LoadBudget(unittest.TestCase):
    def test_memory_phase_ownership(self):
        text = log()
        a = [0] * 96
        a[0], a[6], a[26] = 95, 101, 100
        b = a.copy()
        b[3], b[9], b[36], b[21] = 97, 3, 862, 0
        b[48:54] = [98, 7, 99, 6, 101, 0]
        record = run(text.replace(json.dumps(a), json.dumps(b)))[0]["loads"][0]
        sections = record["phases"]
        self.assertEqual([x["phase"] for x in sections], ["before_world", "world", "mask_7", "mask_6"])
        self.assertEqual([x["samples"] for x in sections], [2, 1, 1, 2])
        self.assertEqual(sections[0]["sampled_change"]["virtual"], 2400)
        self.assertEqual(record["retained_vs_before"]["virtual"], 1200)
        self.assertEqual(record["mesh_requests"], 862)
        missing = run(log(gap=[8]).replace(json.dumps(a), json.dumps(b)))[0]["loads"][0]
        self.assertIsNone(missing["phases"][2]["peak"])
        self.assertIsNone(missing["phases"][3]["sampled_change"])
        b[9] = 25
        self.assertEqual(run(text.replace(json.dumps(a), json.dumps(b)))[0]["loads"][0]["phases"], [])

    def test_deduplicates_and_handles_start_before_worker(self):
        out = run(log())
        self.assertEqual(gate(out), 0)
        row, = out[0]["loads"]
        self.assertEqual(row["status"], "pressure")
        self.assertEqual(row["load_s"], 6)
        self.assertEqual(row["before"]["virtual"], 1200)
        self.assertEqual(row["post_stop_60s"]["virtual"], 2400)
        self.assertEqual(row["min_nominal_room"], 496)

    def test_thresholds_and_comparison(self):
        base = run(log())
        self.assertEqual(gate(run(log(4022))), 1)
        self.assertEqual(gate(run(log(3665)), base), 1)
        self.assertEqual(gate(run(log(3664)), base), 0)
        self.assertEqual(gate(run(log(private=2865)), base), 1)
        self.assertEqual(gate(run(log(working=2300)), base), 0)
        self.assertEqual(gate(run(log(read=101)), base), 2)

    def test_missing_evidence(self):
        for text in ["", log(steps=0), log(gap=range(22, 35)), log().split("complete")[0],
                     log().replace("42-101", "420-101"), log().replace('"replay": false', '"replay": true'),
                     log().replace("0x00000000", "0xCFFFFFFF")]:
            self.assertEqual(gate(run(text)), 2)
        self.assertEqual(gate(run(log(), 99)), 2)
        for error in ["1006", "1008"]:
            self.assertEqual(gate(run(log().replace("memory virtual=", f"dialog {error} ", 1))), 1)

    def test_separate_process_without_city(self):
        out = log() + ("2027-02-23T12:00:00+00:00 start pid=45\n"
                       "2027-02-23T12:00:01+00:00 exit pid=45 code=0xCFFFFFFF\n"
                       "2027-02-23T12:00:02+00:00 complete pid=45\n")
        self.assertEqual(gate(run(out)), 2)
        self.assertEqual(gate(run(out, 42)), 0)
        self.assertEqual(gate(run(out, 45)), 2)

    def test_stop_window_does_not_cross_into_next_city(self):
        lines = log().splitlines()
        receipt = next(line for line in lines if '"seq": 1' in line)
        second = receipt.replace("1800000010000000000", "1800000090000000000")
        lines.insert(-2, second)
        loads = run("\n".join(lines))[0]["loads"]
        self.assertEqual(len(loads), 2)
        self.assertNotIn("post_stop_60s", loads[0])
        self.assertEqual(loads[1]["order"], 2)
        self.assertEqual(loads[1]["city_peak"]["virtual"], 2400)


if __name__ == "__main__":
    unittest.main()
