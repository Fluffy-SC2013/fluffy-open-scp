"""Trace mounted action entries to matching specialized rule operations, offline."""
import argparse
from collections import deque
import json
from pathlib import Path

from probes.runtime.behavior_closure_slicer import (
    RetailBehaviorStore, collect_bag_roots, hex32, specialise_unit_rule,
    PROP_BUNDLES, PROP_EXCLUDED_BUNDLES, unwrap_id,
)

# name, host, provider, entry class, simultaneous operation signatures
# (scope, resource, input, output). An integer selects one mounted entry rule.
GUEST, TOTAL, ROOM = 0x18C38F50, 0x13FCC1CA, 0x4E35BFA5
ACTIONS = [
    ("hotel-check-in", "40E0C000:528D052D", 0x729A6626, "sink_receiver",
     [(0, GUEST, 0, 1), (0, TOTAL, 0, 1), (0, ROOM, 1, 0)]),
    ("hotel-check-out", "40E0C000:528D052D", 0x729A6626, "sink_receiver",
     [(0, GUEST, 1, 0), (0, TOTAL, 1, 0), (0, ROOM, 0, 1)]),
    ("hotel-close-vacancy", "40E0C000:528D052D", 0x729A6626, "lifecycle_slot_10",
     [(0, ROOM, 999999, 0)]),
    ("mall-sales-cycle", "61EFC000:4FE60F90", 0xF51AB185, "periodic",
     [(0, 0x55CC52DD, 999999, 0)]),
    ("mall-ledger", "61EFC000:4FE60F90", 0xDD6E83EC, "periodic",
     [(0, 0x0735A595, 0, 999999)]),
    ("school-admit", "61EFC000:0CD20BFB", 0x6C042367, "sink_receiver",
     [(0, 0x2C1DA112, 0, 1), (0, 0x05DAADA6, 1, 0)]),
    ("college-release", "40E0C000:A826FA3E", 0x6C042366, 0x23E737BC,
     [(0, 0x2C1DA112, 1, 0), (1, 0x1A3C152F, 0, 1)]),
]


def trace(root_ids, lookup, wanted):
    queue = deque(sorted(set(root_ids)))
    parent = {rid: None for rid in queue}
    examined, missing, hits = {}, [], []
    while queue:
        rid = queue.popleft()
        rule = lookup(rid)
        if rule is None:
            missing.append(hex32(rid))
            continue
        examined[rid] = rule
        ops = {(op["scope"], op["resource"], op["input"], op["output"])
               for scope in rule["resOpsByScope"] for op in scope}
        if wanted <= ops:
            hits.append(rid)
        for branch in ("success", "fail"):
            nxt = rule[branch + "RuleId"]
            if nxt not in (0, 0xffffffff) and nxt not in parent:
                parent[nxt] = (rid, branch)
                queue.append(nxt)
    paths = []
    for rid in hits:
        writer = hex32(rid)
        path = []
        while parent[rid]:
            prev, branch = parent[rid]
            path.append([hex32(prev), branch, hex32(rid)])
            rid = prev
        paths.append({"writer": writer, "entry": hex32(rid), "steps": path[::-1]})
    return examined, paths, missing


def run(store, spec):
    name, host, bid, kind, effects = spec
    props = store.effective_props(store.resolve_unit_tgi(host))
    def ids(column):
        return {unwrap_id(v) for v in props[column][2]} if column in props else set()
    mounted = bid in set().union(*(ids(c) for c in PROP_BUNDLES)) - ids(PROP_EXCLUDED_BUNDLES)
    entries = []
    if mounted:
        for owner, tgi, _ in store.by_instance.get(bid, []):
            if tgi[1] & 0xffff == 0xc700:
                entries.extend(collect_bag_roots(owner, store.effective_props(tgi)))
    entries = [e for e in entries if kind in (e["ruleId"], e["kind"])]
    def lookup(rid):
        return specialise_unit_rule(store.rules[rid][1], props) if rid in store.rules else None
    examined, paths, missing = trace((e["ruleId"] for e in entries), lookup, set(effects))
    fields = ("resOpsByScope", "fromBinOps", "flagsPayload", "successRuleId", "failRuleId",
              "transportOps", "transportId", "handlerId")
    return dict(action=name, host=host, bundle=hex32(bid), mounted=mounted, entries=entries,
                operationSignature=effects, shortestWitnessPerWriter=paths, missing=missing,
                examined={hex32(rid): {k: rule[k] for k in fields} for rid, rule in examined.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    store = RetailBehaviorStore(args.game_root)
    if not store.records or not store.rules:
        parser.error("No retail assets or rules found")
    results = [run(store, spec) for spec in ACTIONS]
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(results, indent=2), encoding="utf8")
    for r in results:
        print(r["action"],len(r["entries"]),len(r["examined"]),len(r["shortestWitnessPerWriter"]),r["missing"])
