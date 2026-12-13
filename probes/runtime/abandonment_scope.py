"""Read-only check for shared abandonment paths. Run with python -m probes.runtime.abandonment_scope GAME_ROOT."""
import argparse
import json
from pathlib import Path

from .behavior_closure_slicer import RetailBehaviorStore, hex32, unwrap_id
from .city_basic_behavior_audit import R, C, I, TOWER_R, TOWER_C

ABANDONED = 1 << 11  # simcity.kUnitFlagAbandoned


# cUnitLotEntry reads the category key. The zone entry key is distinct
# from the live lot's residential/commercial/industrial zoning type.
RCI_CATEGORY = 0x3C72D675
RCI_ZONES = {0xC51657E5, 0x617C1F67, 0x1C8B3668}
BLOCKED = sum(1 << bit for bit in (12, 13, 14, 15, 16, 20, 22, 27, 38))


def rci_template(props):
    category = props.get(0x0AFE27B1)
    zone = props.get(0x092F9CB4)
    return bool(category and zone and unwrap_id(category[2]) == RCI_CATEGORY
                and unwrap_id(zone[2]) not in (0, 0xFFFFFFFF))


def abandoned_growth_candidate(*, props, flags, unit_ref, lot_ref_owner, lot_zone,
                               grown_by_zoning, standalone, pending_destroy):
    """Read-only predicate for a live snapshot. Unknown provenance fails closed."""
    return (grown_by_zoning is True and standalone is True and pending_destroy is False
            and lot_zone in RCI_ZONES and rci_template(props)
            and isinstance(unit_ref, tuple) and len(unit_ref) == 2
            and all(type(n) is int and 0 <= n < 0xFFFFFFFF for n in unit_ref)
            and unit_ref == lot_ref_owner
            and type(flags) is int and 0 <= flags < 1 << 64
            and bool(flags & ABANDONED) and not flags & BLOCKED)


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
            props = store.effective_props(store.resolve_unit_tgi(sample))
            rows[unit["unitTgi"]] = {"rciTemplate": rci_template(props), "writers": sorted(hits)}
        groups[label] = rows

    def union(tower):
        return {rid for name, rows in groups.items() if name.startswith("tower") == tower
                for hits in rows.values() for rid in hits["writers"]}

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
