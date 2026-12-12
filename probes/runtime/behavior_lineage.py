"""Read-only comparison of retail Unit ancestry, bundle origins and sibling deltas."""
import argparse
import json
from pathlib import Path

from .behavior_closure_slicer import (
    PROP_BUNDLES, PROP_EXCLUDED_BUNDLES, PROP_PARENT, PROP_TYPE_ID,
    RetailBehaviorStore, hex32, unwrap_id,
)


def label(key):
    return ":".join(f"{v:08X}" for v in key)


def parent(props):
    if PROP_PARENT in props:
        _, t, g, i = props[PROP_PARENT][2]
        return t or PROP_TYPE_ID, g, i


def trace(store, key):
    chain = []
    current = key
    while current:
        if current not in store.records:
            break
        if current in chain:
            raise ValueError(f"Cycle at {label(current)}")
        chain.append(current)
        current = parent(store.records[current][1])

    origins = {}
    levels = []
    previous = set()
    for node in reversed(chain):
        owner, props = store.records[node]
        origins.update(dict.fromkeys(props, label(node)))
        merged = store.effective_props(node)
        active = {unwrap_id(v) for k in PROP_BUNDLES if k in merged for v in merged[k][2]}
        if PROP_EXCLUDED_BUNDLES in merged:
            active.difference_update(unwrap_id(v) for v in merged[PROP_EXCLUDED_BUNDLES][2])
        levels.append(dict(added=list(map(hex32, sorted(active - previous))),
                           removed=list(map(hex32, sorted(previous - active))),
                           tgi=label(node), owner=owner, fields=len(props), columns={
            hex32(k): [hex32(unwrap_id(v)) for v in props[k][2]]
            for k in (*PROP_BUNDLES, PROP_EXCLUDED_BUNDLES) if k in props
        }))

        previous = active

    effective = store.effective_props(key)
    siblings = []
    if len(chain) > 1:
        for other, (_, props) in sorted(store.records.items()):
            if other == key or other[:2] != key[:2] or parent(props) != chain[1]:
                continue
            peer = store.effective_props(other)
            delta = sorted(k for k in effective.keys() | peer.keys()
                           if effective.get(k) != peer.get(k))
            siblings.append(dict(tgi=label(other), changed=[hex32(k) for k in delta]))

    assembly = store.slice_retail_unit(label(key))
    return dict(unit=label(key), unloadedParent=label(current) if current else None, levels=levels, siblings=siblings,
                origins={hex32(k): origins[k] for k in sorted(origins)},
                candidateMatches=assembly["mountedBundles"], excluded=assembly["excludedBundles"],
                forward=assembly["closure"]["forwardReachableCount"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", type=Path, required=True)
    parser.add_argument("units", nargs="+", help="hexadecimal group:instance")
    args = parser.parse_args()
    retail = RetailBehaviorStore(args.game_root)
    print(json.dumps([trace(retail, retail.resolve_unit_tgi(spec)) for spec in args.units],
                     indent=2))
