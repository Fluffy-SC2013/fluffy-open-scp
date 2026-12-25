"""Survey bundle transitions for editor behavior signatures in retail simulation tables."""
import argparse
import json
from pathlib import Path

from .behavior_closure_slicer import (
    PROP_BUNDLES, PROP_EXCLUDED_BUNDLES, PROP_TYPE_ID, RetailBehaviorStore, collect_bag_roots, unwrap_id,
)
from .behavior_lineage import label, parent

# Alternatives and shared dependencies are separate observations, never a classifier.
MARKERS = {
    "utilities-core": "48939D96 825B4CA4 D7C62954",
    "labor": "D07C5A04 F236BB93",
    "education": "6C042367 6C042366",
    "tourism": "02E94AD8 E15369A2 75D22FD0 75D22FD1 75D22FD2 BD999F77",
    "office": "6A326F41 DD6E83EC",
    "commercial": "1C1F597B 1C1F5978 1C1F597A F51AB185 8A7231A2 8A7231A1 8A7231A0 3A8263E2",
    "casino": "352F4263 3B8EEF5B CA726CB4 30645625",
    "hotel": "729A6625 729A6626 729A6627 8748B5A5",
    "fusion-power": "6D26CFD5 4106B159 26A2E32F",
    "controlnet": "E678CDF8 8936DD32 27DFB0D6 1CBF8227 19B072F3 A0E03A4E",
    "residence": "9DEF44FB 78A730CD 78A730CE 78A730CF 933F0FBF 44F5CF6C",
    "park": "6EA8E701 265FB8DD 265FB8DE 265FB8DF EA0254BF 7187A49D 5FFA86B9",
    "tree": "E7690450",
    "landvalue": "8BA6D35D",
}


def active(props):
    enabled = {unwrap_id(v) for k in PROP_BUNDLES if k in props for v in props[k][2]}
    if PROP_EXCLUDED_BUNDLES in props:
        enabled.difference_update(unwrap_id(v) for v in props[PROP_EXCLUDED_BUNDLES][2])
    return {f"{v:08X}" for v in enabled}


def survey(store):
    rows = {}
    for key, (_, local) in sorted(store.records.items()):
        if key[0] != PROP_TYPE_ID or key[1] not in (0x40E0C000, 0x61EFC000):
            continue
        seen = set()
        while key in store.records:
            if key in seen:
                raise ValueError(f"Parent cycle at {label(key)}")
            seen.add(key)
            if key in rows:
                break
            before = parent(local)
            now = active(store.effective_props(key))
            old = active(store.effective_props(before)) if before in store.records else set()
            rows[key] = dict(parent=label(before) if before else None,
                             baseline="resolved" if before in store.records else
                             "unloaded" if before else "root",
                             active=sorted(now), added=sorted(now-old), removed=sorted(old-now))
            if before not in store.records:
                break
            key = before
            local = store.records[key][1]
    units = {label(k): row for k, row in rows.items() if k[1] in (0x40E0C000, 0x61EFC000)}
    summary = {}
    for node, ids in MARKERS.items():
        summary[node] = {bid: dict(
            tables=sum(bid in r["active"] for r in units.values()),
            starts=[label(k) for k, r in rows.items() if bid in r["added"]
                    and r["baseline"] == "resolved"],
            stops=[label(k) for k, r in rows.items() if bid in r["removed"]])
            for bid in ids.split()}
    # Keep native providers separate by group. Rule data is the slicer’s raw lookup,
    # without property specialisation or any claim that a rule actually fired.
    providers = {}
    markers = {int(b, 16) for ids in MARKERS.values() for b in ids.split()}
    for key in sorted(store.records):
        if key[1] & 0xFFFF != 0xC700 or key[2] not in markers:
            continue
        props = store.effective_props(key)
        roots = collect_bag_roots(label(key), props)
        for root in roots:
            record = store.rules.get(root["ruleId"])
            if record:
                owner, rule = record
                root.update(owner=owner, operations=rule["resOpsByScope"],
                            success=rule["successRuleId"], failure=rule["failRuleId"])
        providers[label(key)] = roots
    return dict(providers=providers, tables=len(units), summary=summary,
                cohorts=compare_siblings(rows), rows={label(k): r for k, r in rows.items()})


def compare_siblings(rows):
    """Find additions exclusive to marker-positive siblings, retaining controls."""
    groups = {}
    for key, row in rows.items():
        if row["baseline"] == "resolved":
            groups.setdefault(row["parent"], {})[label(key)] = set(row["added"])
    result = {}
    for parent_id, group in groups.items():
        if len(group) < 2:
            continue
        contrasts = {}
        for marker in sorted({i for ids in MARKERS.values() for i in ids.split()}):
            positive = [k for k, ids in group.items() if marker in ids]
            negative = [ids for ids in group.values() if marker not in ids]
            if positive and negative:
                common = set.intersection(*(group[k] for k in positive))
                contrasts[marker] = dict(positive=positive,
                                         exclusive=sorted(common.difference(*negative)))
        result[parent_id] = dict(members=list(group), contrasts=contrasts,
                                 shared=sorted(set.intersection(*group.values())))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game-root", type=Path, required=True)
    print(json.dumps(survey(RetailBehaviorStore(parser.parse_args().game_root)), indent=2))
