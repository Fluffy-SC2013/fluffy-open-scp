"""Exercise the shipped viewer with an isolated EA41 cross-process replay."""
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
logs = work / "OpenSCP/Audit41"
logs.mkdir(parents=True)
source, viewer = map(Path, sys.argv[1:])
row = json.loads(sorted(source.glob("*.ndjson"))[0].read_bytes().splitlines()[-1])
assert row["replay"]
route = row["tasks"]["route"]
accepted, local = route["accepted_pops"], route["local_pops"]
assert accepted and local


def check(expected, *flags, status=0):
    result = subprocess.run([viewer, *flags], env=dict(os.environ, LOCALAPPDATA=str(work)),
                            capture_output=True, encoding="utf8")
    output = result.stdout.replace(",", ".")
    assert result.returncode == status and expected in output, output
    if "unknown" in expected:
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
print("PASS EA41 viewer, segment aggregation, incomplete plays and legacy 10% case")
