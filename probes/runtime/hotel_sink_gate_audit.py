"""Compare retail hotel intake and checkout sink gates with mounted rule consumers."""
import argparse
import json
from collections import deque
from pathlib import Path

from probes.runtime.behavior_closure_slicer import (
    PROP_TYPE_ID, PROP_BUNDLES, PROP_EXCLUDED_BUNDLES, RetailBehaviorStore,
    collect_bag_roots, hex32, specialise_unit_rule, unwrap_id,
)

MODE = 0xC1FC9671


def gate(props):
    def value(key, default):
        return props[key][2] if key in props else default
    bits = value(0x0A810F29, [])
    values = value(0x0A810F2A, [])
    if len(bits) != len(values) or len(set(bits)) != len(bits):
        raise ValueError("Ambiguous sink flag tests")
    return dict(requiredSet=[b for b, v in zip(bits, values) if v],
                requiredClear=[b for b, v in zip(bits, values) if not v],
                keyResource=hex32(unwrap_id(value(0x0A810F28, 0))),
                connected=value(0x0DA7921B, False), invert=value(0x0B555629, False))


def audit(store, host, intake, checkout):
    tgi = store.resolve_unit_tgi(host)
    props = store.effective_props(tgi)
    def ids(column):
        return [unwrap_id(v) for v in props[column][2]] if column in props else []
    excluded = set(ids(PROP_EXCLUDED_BUNDLES))
    roots = collect_bag_roots(host, props)
    for column in PROP_BUNDLES:
        for bid in ids(column):
            if bid in excluded:
                continue
            for owner, key, _ in store.by_instance.get(bid, []):
                if key[1] & 0xffff == 0xc700:
                    roots.extend(collect_bag_roots(f"{hex32(bid)}@{owner}", store.effective_props(key)))
    gates = {}
    for sink in (intake, checkout):
        key = (PROP_TYPE_ID, 0x40E0C500, sink)
        if key not in store.records:
            raise ValueError(f"Missing base simulation sink {hex32(sink)}")
        gates[hex32(sink)] = gate(store.effective_props(key))
    # Keep predecessor information separately for each manual callback.
    def walk(entries):
        paths = {}
        queue = deque((r["ruleId"], []) for r in entries)
        while queue:
            rid, path = queue.popleft()
            if rid in paths or rid in (0, 0xffffffff):
                continue
            paths[rid] = path
            if rid in store.rules:
                rule = rules.get(rid)
                if rule is None:
                    rule = rules[rid] = specialise_unit_rule(store.rules[rid][1], props)
                for branch in ("success", "fail"):
                    queue.append((rule[branch+"RuleId"], path + [[hex32(rid), branch]]))
        return paths
    rules = {}
    all_paths = walk(roots)
    uses = {}
    for rid, rule in rules.items():
        ops = [o for scope in rule["resOpsByScope"] for o in scope if o["resource"] == MODE]
        reads = [o for o in rule["fromBinOps"] if o["sourceResource"] == MODE]
        if ops or reads or rule["dynamicScaleSource"] == MODE:
            uses[hex32(rid)] = dict(ops=ops, fromBin=reads, flags=rule["flagsPayload"])
    manual = []
    sink_gate = gates[hex32(intake)]
    bits = sum(1 << b for b in sink_gate["requiredSet"] + sink_gate["requiredClear"])
    for entry in (e for e in roots if e["kind"] == "player_callback"):
        writers = []
        for rid, path in walk([entry]).items():
            flags = rules.get(rid, {}).get("flagsPayload") or {}
            if (flags.get("unitClear", 0) | flags.get("unitSet", 0)) & bits:
                writers.append(dict(rule=hex32(rid), path=path, flags=flags))
        manual.append(dict(entry=entry, writers=writers))
    return dict(host=host, rulesExamined=len(rules), unresolved=[hex32(r) for r in all_paths if r not in rules],
                sinkGates=gates, mountedReceivers=[e for e in roots if e.get("sinkId") in (intake, checkout)],
                observedModeReferences=uses, manualCallbacks=manual)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    store = RetailBehaviorStore(args.game_root)
    cases = [("40E0C000:528D052D", 0x729A6626, 0x8645F30B),
             ("40E0C000:39AB8CB4", 0x729A6625, 0x8645F308),
             ("40E0C000:494BEE3A", 0x729A6627, 0x8645F30A)]
    result = [audit(store, *case) for case in cases]
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2), encoding="utf8")
    for row in result:
        print(row["host"], row["rulesExamined"], row["sinkGates"],
              [e["entry"]["bag"] for e in row["manualCallbacks"] if e["writers"]])
