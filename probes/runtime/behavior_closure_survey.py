"""Sample mounted business entry points across retail Unit assemblies (offline)."""
import argparse
from collections import Counter
import json
from pathlib import Path

from probes.runtime.behavior_closure_slicer import (
    PROP_BUNDLES, PROP_EXCLUDED_BUNDLES, RetailBehaviorStore, collect_bag_roots,
    hex32, unwrap_id,
)

# Native bundle anchors from asset_build_m1. These identify entry families,
# not a declaration that every Unit mounting one implements a whole recipe.
ANCHORS = {
    "residence": [0x999F8484, 0xA7974BCE, 0x8D9AF497],
    "commercial": [0x1C1F5978, 0x1C1F597B, 0x1C1F597A, 0xF51AB185],
    "office": [0x22858A20], "hotel": [0x729A6625, 0x729A6626, 0x729A6627],
    "education": [0x6C042367, 0x6C042366, 0x3256C0A2],
    "tourism": [0x75D22FD0, 0x75D22FD1, 0x75D22FD2],
    "park": [0x6EA8E701], "landvalue": [0x8BA6D35D], "tree": [0xE7690450],
    "casino": [0x3B8EEF5B], "controlnet": [0x8936DD32],
    "fusion-power": [0x6D26CFD5], "utilities-core": [0x48939D96, 0x825B4CA4, 0xD7C62954],
}


def assembly_index(store):
    result = {}
    for tgi in sorted(store.records):
        if tgi[1] & 0xffff != 0xc000:
            continue
        props = store.effective_props(tgi)
        def ids(column):
            return {unwrap_id(v) for v in props[column][2]} if column in props else set()
        result[tgi] = set().union(*(ids(col) for col in PROP_BUNDLES)) - ids(PROP_EXCLUDED_BUNDLES)
    return result


def select_hosts(candidates, anchors, limit):
    selected = []
    covered = set()
    while candidates and len(selected) < limit:
        def score(tgi):
            bags = candidates[tgi]
            diversity = min((len(bags ^ other) for _, other in selected), default=0)
            return len((bags & anchors) - covered), diversity, len(bags & anchors)
        tgi = max(sorted(candidates), key=score)
        bags = candidates.pop(tgi)
        covered.update(bags & anchors)
        selected.append((tgi, bags))
    return selected


def survey(store, limit):
    index = assembly_index(store)
    result = {}
    for node, anchors in ANCHORS.items():
        targets = set(anchors)
        candidates = {key: bags for key, bags in index.items() if targets & bags}
        group = {"eligibleUnits": len(candidates), "samples": []}
        result[node] = group
        sets = []
        for tgi, bags in select_hosts(candidates, targets, limit):
            mounted = sorted(targets & bags)
            roots = []
            for bid in mounted:
                for owner, key, _ in store.by_instance.get(bid, []):
                    if key[1] & 0xffff == 0xc700:
                        roots.extend(collect_bag_roots(f"{hex32(bid)}@{owner}", store.effective_props(key)))
            unit = ":".join(map(hex32, tgi))
            row = {"unit": unit, "anchors": list(map(hex32, mounted)), "entries": roots}
            group["samples"].append(row)
            if not roots:
                row["status"] = "no-rule-entry"
                continue
            target_ids = {r["ruleId"] for r in roots}
            closure = store.slice_retail_unit(unit, target_rules=target_ids)["closure"]
            sliced = set(closure["slicedRules"])
            row["missingEntryRules"] = sorted(set(map(hex32, target_ids)) - sliced)
            row["status"] = ("unresolved" if closure["unclosedPaths"] or row["missingEntryRules"]
                             else "requires-provider" if closure["externalContracts"] else "static-only")
            # Same host and targets, with the selected provider bundles removed.
            # Remaining reachability can be explained by another mounted entry.
            control = store.slice_retail_unit(
                unit, target_rules=target_ids, extra_excluded_bundles=set(mounted)
            )["closure"]
            surviving = set(control["slicedRules"])
            row["withoutAnchors"] = {
                "reachableRules": control["forwardReachableCount"],
                "survivingEntries": sorted(surviving & set(map(hex32, target_ids))),
                "sliceSize": len(surviving),
            }
            row["closure"] = closure
            sets.append(sliced)
        group["sharedRulesAcrossNonemptySlices"] = sorted(set.intersection(*sets)) if sets else []
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=3)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    store = RetailBehaviorStore(args.game_root, Path("src-tauri/resources/sc5/behavior-bin-catalog.json"))
    if not store.records or not store.rules:
        parser.error("No retail properties or rules found under --game-root")
    groups = survey(store, args.samples)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(groups, separators=(",", ":")), encoding="utf8")
    for node, group in groups.items():
        rows = group["samples"]
        print(node, group["eligibleUnits"], len(rows), dict(Counter(r["status"] for r in rows)),
              [r.get("closure", {}).get("slicedRuleCount", 0) for r in rows])


if __name__ == "__main__":
    main()
