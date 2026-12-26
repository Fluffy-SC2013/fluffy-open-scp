"""Exercise the shipped viewer with an isolated EA41, EA42, EA43, EA44, EA45 EA46 or EA47 replay."""
import json
import os
from pathlib import Path
import subprocess
import sys
import uuid

here = Path(__file__).resolve().parent
root = Path(os.environ["TMP"]).resolve()
assert root.is_relative_to(here.parents[2] / "tmp")
work = root / ("coverage-" + uuid.uuid4().hex)
source, viewer = map(Path, sys.argv[1:])
logs = work / "OpenSCP" / source.name
logs.mkdir(parents=True)
row = next(s for f in sorted(source.glob("*.ndjson"), reverse=True)
           if (s := json.loads(f.read_bytes().splitlines()[-1]))["replay"]
           and s["tasks"]["route"]["accepted_pops"])
assert row["replay"]
route = row["tasks"]["route"]
accepted, local = route["accepted_pops"], route["local_pops"]
assert accepted and local


def check(expected, *flags, status=0):
    result = subprocess.run([viewer, *flags], env=dict(os.environ, LOCALAPPDATA=str(work)),
                            capture_output=True, encoding="utf8")
    output = result.stdout.replace(",", ".")
    assert result.returncode == status and expected in output, output
    if expected.endswith("unknown"):
        assert "Session adoption" not in output, output


def save(part):
    path = logs / f'{row["session"]}-{part:05}.ndjson'
    path.write_text(json.dumps(row) + "\n", encoding="utf8")
    return path


save(1)
check("Coverage unknown", "--en", status=2)
check("本次寻路接管率", "--zh", "--replay")
args = ("--en", "--replay")
check(f"Session adoption = {100*accepted/(accepted+local):.4f}%", *args)
if row["ea"] >= 47:
    for label in ["Gear 1", "Gear 2", "Gear 3", "Other or unknown  1 updates", "Native pedestrian pool calls 1"]:
        check(label, *args)
    check("行人原生池调度 1 次", "--zh", "--replay")
    route["speed47"][1][6] += 1
    save(1)
    check("Inconsistent speed totals", *args)
    route["speed47"][1][6] -= 1
    save(1)
if row["ea"] >= 42:
    a = row["load42"]
    assert len(a) == 96 and a[6] >= a[5] >= a[3] >= a[1] > 0
    assert sum(a[12:21]) == a[6] - a[0] and a[29] == 512
    assert a[49:62:2] == [0, 7, 6, 2, 6, 4, 0]
    check("加载屏首次可见至界面更新返回的各状态用时", "--zh", "--replay")
    check("Elapsed by mask from screen to UI return", *args)
    for index, value in [(1, 0), (6, 0), (9, 25), (10, 1), (12, a[12]+1),
                         (48, a[6]+1), (49, 9)]:
        row["load42"] = a.copy()
        row["load42"][index] = value
        save(1)
        check("Loading screen interval incomplete", *args)
    row["load42"] = a
    save(1)
if row["ea"] >= 43:
    x = row["load43"]
    assert len(x) == 96 and sum(x[:7]) == a[18] and x[31] == x[36] == 2
    check("Total verified", *args)
    check("分段合计已核对", "--zh", "--replay")
    for index in [0, 29, 52, 67]:
        row["load43"] = x.copy()
        row["load43"][index] += 1
        save(1)
        check("State 6 breakdown unavailable" if index < 52 else "Inconsistent save counts", *args)
    row["load43"] = x
    save(1)
if row["ea"] >= 44:
    z = row["load44"]
    check("x64 totals verified", *args)
    check("64 位核对通过", "--zh", "--replay")
    for index in [32, 33, 49, 68, 80, 85, 95]:
        row["load44"] = z.copy()
        row["load44"][index] += 1
        save(1)
        check("Gap breakdown incomplete", *args)
    row["load44"] = z
    save(1)
if row["ea"] >= 45:
    if row["ea"] >= 46:
        check("Whole turns applied 128", *args)
        check("整轮采用 128 次", "--zh", "--replay")
    check("Busy primary passes 2/2", *args)
    check("追加分发有任务", "--zh", "--replay")
    for index in [39, 40, 41, 42, 44, 45, 47]:
        row["load44"] = z.copy()
        row["load44"][index] += 1
        save(1)
        check("Inconsistent dispatch counts", *args)
    row["load44"] = z
    save(1)
row["seq"] += 1
route["local_pops"] += 100
save(2)
row["session"] = "9999999999999999999-1"
route.update(ordinal=2, accepted_pops=0, local_pops=900)
path = save(1)
check(f"Session adoption = {100*accepted/(accepted+local+1000):.4f}%", *args)
for field, value in [("stock_fallbacks", 1), ("ordinal", 3), ("active_calls", 1),
                     ("ledger_valid", False), ("overflow", True)]:
    old = route[field]
    route[field] = value
    save(1)
    if field == "overflow":
        check("Audit incomplete", *args, status=1)
    else:
        check("Full adoption unknown", *args)
    route[field] = old
row["reason"] = "interval"
save(1)
check("Full adoption unknown", *args)
path.write_bytes(b"{")
check("Full adoption unknown", *args)

for i, (x86, x64) in enumerate([(900, 0), (0, 100)]):
    trace = work / f"444-123-{i+1:05}.ndjson"
    trace.write_text(json.dumps(dict(seq=i, event="window", traffic=dict(
        local_pops=x86, adopted_pops=x64))) + "\n", encoding="utf8")
cmd = [sys.executable, here / "analyze_perf_trace.py", trace]
assert "observed x64 share=10.00%" in subprocess.check_output(cmd, text=True)
trace.write_bytes(b"{")
assert subprocess.run(cmd, capture_output=True).returncode != 0
print(f"PASS EA{row['ea']} viewer, segment aggregation, incomplete plays and legacy 10% case")
