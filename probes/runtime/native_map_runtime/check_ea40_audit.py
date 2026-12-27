"""Check the most recent independent EA40 replay, never live logs."""
import json
import sys
from pathlib import Path


def check(root, classified=False):
    files = sorted(root.glob("*.ndjson"), reverse=True)
    latest = None
    ends = {}
    for path in files:
        rows = [json.loads(line) for line in path.read_bytes().splitlines()]
        if not rows or rows[0].get("replay") is not True:
            continue
        latest = latest or rows[0]["play"]
        if rows[0]["play"] != latest:
            continue
        for row in rows:
            assert row["replay"] and row["v"] == 1 and row["ea"] in (40, 41, 42, 43, 44, 45, 46, 47, 48, 49)
            assert row["end_qpc"] >= row["start_qpc"] and row["hz"] > 0
            assert row["skipped"] == row["io_errors"] == 0
            for task in row["tasks"].values():
                assert not task["overflow"]
                assert task["posted"] == task["taken"] + task["pending"]
                assert task["pending"] == int(task["pending_mask"], 16).bit_count()
                assert task["taken"] == task["timed"] == task["completed"] + task["rejected"]
                assert task["rejected"] == task["invalid_input"] + task["invalid_size"]
                if "accepted" in task:
                    assert task["completed"] == task["accepted"] + task["replaced"] + task["awaiting_ack"]
        assert rows[0]["reason"] == "start" and rows[-1]["reason"] in ("stop", "parent_exit")
        assert [r["seq"] for r in rows] == list(range(len(rows)))
        ends[rows[-1]["session"]] = rows[-1]
    assert len(ends) == 3, ends.keys()
    active, = [s for s in ends.values() if s["tasks"]["route"]["posted"]]
    assert active["seq"] >= 2
    assert all(t["taken"] for t in active["tasks"].values())
    route = active["tasks"]["route"]
    if active["ea"] >= 46:
        # Four grids, each with 15 local starts of 8 and 15 of 16.
        local_prefixes = 4 * 15 * (8 + 16) if classified else 0
        assert (route["accepted"], route["accepted_pops"]) == (144, 134451 - local_prefixes)
        assert route["sim_updates"] == (4 if active["ea"] >= 47 else 2) and route["sim_steps"] == 3
        if active["ea"] >= 47:
            buckets = route["speed47"]
            assert len(buckets) == 4
            assert all(len(b) == 32 and b[0] == b[20] == 1 and sum(b[6:20]) == b[1] for b in buckets)
            assert [b[4] for b in buckets] == [1, 1, 1, 0]
            for k, field in enumerate(("sim_updates", "sim_update_ticks", "sim_over_budget",
                                       "sim_peak_ticks", "sim_steps", "sim_wall_ticks")):
                assert (max if k == 3 else sum)(b[k] for b in buckets) == route[field]
        if active["ea"] >= 49:
            velocity = route["velocity49"]
            assert len(velocity) == 4
            for v, vehicle in zip(velocity, route["vehicle48"], strict=True):
                assert len(v) == 12 and v[1] <= v[0] and v[2] == sum(v[3:6]) and v[11] <= vehicle[15]
            assert velocity[2][:7] == [5, 2, 1, 1, 0, 0, 2] and velocity[2][11] == 1
            walking = route["pedestrian49"]
            assert len(walking) == 4
            for p in walking:
                assert len(p) == 16 and p[11] <= p[10] and p[14]+p[15] <= p[13]
                assert p[2] <= p[0] and p[7] <= p[5] and p[4] <= p[3] and p[9] <= p[8]
            assert walking[2][:3] == [3, 192, 1] and walking[2][5:8] == [2, 128, 1]
            assert walking[2][3] and walking[2][8]
            assert all(b[26] <= b[7] for b in buckets)
            assert [p[10] for p in walking] == [1, 1, 1, 0]
        if active["ea"] >= 48:
            vehicles = route["vehicle48"]
            assert len(vehicles) == 4
            for v in vehicles:
                assert len(v) == 40 and v[7] == v[8]+v[9]+v[11]
                assert v[13] <= v[12] and v[15] <= v[14] and v[19] <= v[17] <= v[16]
                assert sum(v[22:25]) <= v[21]
                assert v[36] == v[18]+v[19]+v[37] and v[39] <= v[38]
                assert sum(v[32:36]) <= 2*v[24]
            assert vehicles[2][14:16] == ([3, 2] if active["ea"] >= 49 else [2, 1])
            assert vehicles[2][8] >= 3 and vehicles[2][17] >= 2
        assert route["whole_turns"] == (8 if classified else 128) and not route["timeouts"]
        assert 0 < sum(route[k] for k in ("capture_ticks", "await_ticks", "commit_ticks")) <= route["frontier_ticks"]
    else:
        assert (route["accepted"], route["accepted_pops"]) == (16, 8000 + 2303)
    assert route["last_reject_slot"] == 15 and route["invalid_size"] == 1
    assert int(route["pending_mask"], 16) == 1 << 15
    assert route["replaced"] > 0 and route["computed_pops"] > route["accepted_pops"]
    assert active["tasks"]["junction"]["accepted"] == 2
    if root.name in ("Audit41", "Audit42", "Audit43", "Audit44", "Audit45", "Audit46", "Audit47", "Audit48", "Audit49"):
        assert all(s["ea"] == int(root.name[5:]) for s in ends.values())
        by_order = {s["tasks"]["route"]["ordinal"]: s["tasks"]["route"] for s in ends.values()}
        assert set(by_order) == {1, 2, 3}
        assert by_order[1] == route and route["ledger_valid"] and not route["active_calls"]
        assert route["local_pops"] > 0 and route["stock_fallbacks"] == 0
        assert not by_order[2]["ledger_valid"]
        assert by_order[3]["stock_fallbacks"] == 1 and by_order[3]["local_pops"] == 0
    if root.name in ("Audit44", "Audit45", "Audit46", "Audit47", "Audit48", "Audit49"):
        detail = active["load44"]
        assert len(detail) == 96 and detail[95] == 1
        assert detail[0:2] == [2, 512] and detail[32:34] == [2, 0]
        assert detail[48] == detail[68] == detail[80] == 2
        assert detail[49] == detail[69] == active["load43"][5]
    print("PASS five queues, clocks, ACK, rejection, pending and teardown")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without -O")
    check(Path(sys.argv[1]), sys.argv[2:] == ["--classified"])
