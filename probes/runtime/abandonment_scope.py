"""Read-only check for shared abandonment paths. Run with python -m probes.runtime.abandonment_scope GAME_ROOT."""
import argparse
import json
from pathlib import Path

from .behavior_closure_slicer import RetailBehaviorStore, hex32
from .city_basic_behavior_audit import R, C, I, TOWER_R, TOWER_C

ABANDONED = 1 << 11  # simcity.kUnitFlagAbandoned


def abandonment_writers(rules):
    writers = set()
    for rid, (_, rule) in rules.items():
        flags = rule["flagsPayload"] or {}
        if flags.get("unitClear", 0) & flags.get("unitSet", 0) & ABANDONED:
            writers.add(rid)
    return writers


def audit(store):
    writers = abandonment_writers(store.rules)
    if not writers:
        raise ValueError("No local abandonment writes found in the supplied simulation rules")
    targets = {hex32(rid) for rid in writers}
    groups = {}
    # Sample anchors are for regression coverage only, never demolition eligibility.
    for label, samples in (("residential", R), ("commercial", C), ("industrial", I),
                           ("towerResidential", TOWER_R), ("towerCommercial", TOWER_C)):
        rows = {}
        for sample in sorted(samples):
            unit = store.slice_retail_unit(sample, target_rules=writers)
            hits = targets.intersection(unit["closure"]["slicedRules"])
            rows[unit["unitTgi"]] = sorted(hits)
        groups[label] = rows

    def union(tower):
        return {rid for name, rows in groups.items() if name.startswith("tower") == tower
                for hits in rows.values() for rid in hits}

    return {
        "scope": "Static rule paths only. No runtime eligibility or demolition inferred.",
        "localWriters": sorted(targets),
        "sharedWithTower": sorted(union(False) & union(True)),
        "samples": groups,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_root", type=Path)
    args = parser.parse_args()
    print(json.dumps(audit(RetailBehaviorStore(args.game_root)), indent=2))
