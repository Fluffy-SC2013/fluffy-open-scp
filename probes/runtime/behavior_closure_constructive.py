"""Constructive separation of a behavior closure from a retail unit assembly.

Read-only, offline. Complements behavior_closure_slicer.py (PR #15). The slicer
starts from the whole unit assembly and needs hand-picked --exclude-bundle /
--cut-bin values to converge. This probe starts from the other end:

1. seed    = bundle(s) that declare the target state bin (e.g. OpenGuestsW2).
2. business= continuation closure (success/fail) from the seed's mounted roots.
3. classify every local bin the business touches by WHO PRODUCES it. The op shape
   is not a role: a gate "check" and a real "consume" are both input=1/output=0.
4. grow    = add declarer bundles of business outputs and of constant gates.
5. reads of bins produced elsewhere are cut candidates. A candidate is OPTIONAL
   when the guarded branch's fail side still reaches every owned write its
   success side reaches.
6. mount only the grown set, then run the slicer for the minimal closure and the
   external contracts (part of the host interface; sink flag gates are not
   covered by the slicer and must be audited separately).

Nothing here writes to the game install.
"""
from __future__ import annotations

import argparse
import json
import sys
from collections import defaultdict, deque
from pathlib import Path
from typing import Any

try:  # package import (python -m probes.runtime.xxx / unittest)
    from . import behavior_closure_slicer as slicer
except ImportError:  # direct script import
    from probes.runtime import behavior_closure_slicer as slicer  # type: ignore

REPO = Path(__file__).resolve().parents[2]
DEFAULT_CATALOG = REPO / "src-tauri/resources/sc5/behavior-bin-catalog.json"


def is_producer(inp: int, out: int) -> bool:
    """Adds an amount that was not taken in the same op."""
    return out > 0 and out != inp


def is_taker(inp: int, out: int) -> bool:
    """Takes an amount (consumption, or take-and-put-back test)."""
    return inp > 0


def bundle_of(label: str | None) -> str:
    return label.split("@")[0].upper() if label else "-"


class Assembly:
    """Specialized rules, mounted roots and evaluated bins of one unit assembly."""

    def __init__(self, rules: dict[int, dict[str, Any]], roots: list[dict[str, Any]],
                 bins: dict[int, dict[str, Any]], mounted: list[str]):
        self.rules = rules
        self.roots = roots
        self.bins = bins
        self.mounted = mounted
        self.rule_to_bags: dict[int, set[str]] = defaultdict(set)
        for root in roots:
            if root.get("ruleId"):
                self.rule_to_bags[root["ruleId"]].add(root["bag"])
        seen: set[int] = set()
        queue: deque[int] = deque(r["ruleId"] for r in roots if r.get("ruleId"))
        while queue:
            rid = queue.popleft()
            if not rid or rid == 0xFFFFFFFF or rid in seen or rid not in rules:
                continue
            seen.add(rid)
            for nxt in (rules[rid]["successRuleId"], rules[rid]["failRuleId"]):
                if nxt and nxt != 0xFFFFFFFF and nxt not in seen:
                    self.rule_to_bags[nxt].update(self.rule_to_bags[rid])
                    queue.append(nxt)
        self.producers: dict[int, set[int]] = defaultdict(set)
        for rid, rule in rules.items():
            for op in rule["resOpsByScope"][0]:
                if is_producer(op["input"], op["output"]):
                    self.producers[op["resource"]].add(rid)

    def local_ops(self, rid: int) -> list[tuple[int, int, int]]:
        return [(op["resource"], op["input"], op["output"]) for op in self.rules[rid]["resOpsByScope"][0]]

    def continuation(self, seeds) -> set[int]:
        out: set[int] = set()
        queue = deque(seeds)
        while queue:
            rid = queue.popleft()
            if not rid or rid == 0xFFFFFFFF or rid in out or rid not in self.rules:
                continue
            out.add(rid)
            queue.extend([self.rules[rid]["successRuleId"], self.rules[rid]["failRuleId"]])
        return out

    def owned_writes(self, rules, owned: set[int]) -> set[tuple[int, int]]:
        return {(res, rid) for rid in rules for res, _inp, out in self.local_ops(rid) if res in owned and out > 0}


def seed_bundles_for(asm: Assembly, targets: list[int]) -> set[str]:
    return {bundle_of(asm.bins[t]["declaredBy"]) for t in targets
            if t in asm.bins and asm.bins[t].get("declaredBy")}


def classify(asm: Assembly, targets: list[int], seed_bundles: set[str] | None = None) -> dict[str, Any]:
    """Pure ownership classification and constructive growth. Returns a JSON-ready report."""
    seeds = set(seed_bundles or seed_bundles_for(asm, targets))
    seed_roots = [r["ruleId"] for r in asm.roots if bundle_of(r["bag"]) in seeds and r.get("ruleId")]
    business = asm.continuation(seed_roots)

    owned: set[int] = set(targets)
    takers: dict[int, list[int]] = defaultdict(list)
    outputs: dict[int, list[int]] = defaultdict(list)
    for rid in business:
        for res, inp, out in asm.local_ops(rid):
            if is_taker(inp, out):
                takers[res].append(rid)
            if is_producer(inp, out):
                outputs[res].append(rid)
    for res, info in asm.bins.items():
        if bundle_of(info.get("declaredBy")) in seeds and outputs.get(res):
            owned.add(res)

    keep: set[str] = set(seeds)
    heavy: dict[str, int] = {}
    rows: list[dict[str, Any]] = []
    cut_candidates: list[tuple[int, str]] = []
    for res in sorted(set(takers) | set(outputs)):
        info = asm.bins.get(res, {})
        decl = bundle_of(info.get("declaredBy"))
        produced_all = asm.producers.get(res, set())
        outside = produced_all - business
        roots_n = sum(1 for r in asm.roots if bundle_of(r["bag"]) == decl)
        if res in owned:
            kind = "owned"
        elif outputs.get(res) and decl != "-":
            kind = "output_needs_declarer"
            keep.add(decl)
            if roots_n:
                heavy[decl] = roots_n
        elif outputs.get(res):
            kind = "dangling_output"
        elif decl in seeds:
            # Declared by the seed but never produced by the business: an input port
            # that some other business feeds. It stays at its initial value on a new host.
            kind = "foreign_fed_inlet"
            cut_candidates.append((res, kind))
        elif not produced_all and isinstance(info.get("initialClamped"), int) and info["initialClamped"] > 0:
            kind = "constant_gate"
            keep.add(decl)
        elif not produced_all and decl != "-":
            kind = "dead_gate"
            cut_candidates.append((res, kind))
        elif not produced_all:
            kind = "undeclared_never_produced"
            cut_candidates.append((res, kind))
        else:
            kind = "foreign_produced_read"
            cut_candidates.append((res, kind))
        rows.append({
            "resource": slicer.hex32(res), "class": kind, "declaredBy": decl,
            "capacity": info.get("capacity"), "initial": info.get("initialClamped"),
            "takenBy": len(takers.get(res, [])), "producedByBusiness": len(outputs.get(res, [])),
            "producedOutside": len(outside),
        })

    cuts, required = [], []
    for res, kind in cut_candidates:
        for rid in takers.get(res, []):
            rule = asm.rules[rid]
            sides = {}
            for name, nxt in (("success", rule["successRuleId"]), ("fail", rule["failRuleId"])):
                reach = asm.continuation([nxt]) if nxt not in (0, 0xFFFFFFFF) else set()
                sides[name] = asm.owned_writes(reach, owned)
            here = asm.owned_writes([rid], owned)
            optional = sides["success"] <= sides["fail"] | here
            providers = sorted({bundle_of(b) for p in asm.producers.get(res, ()) for b in asm.rule_to_bags.get(p, ())})
            cuts.append({
                "resource": slicer.hex32(res), "class": kind, "rule": slicer.hex32(rid),
                "verdict": "optional" if optional else "required",
                "successOwnedWrites": len(sides["success"]), "failOwnedWrites": len(sides["fail"]),
            })
            if not optional:
                required.append({"resource": slicer.hex32(res), "providers": providers})

    return {
        "seedBundles": sorted(seeds),
        "businessRuleCount": len(business),
        "businessRules": [slicer.hex32(r) for r in sorted(business)],
        "bins": rows,
        "keepBundles": sorted(keep),
        "heavyDeclarers": {k: v for k, v in sorted(heavy.items())},
        "cutCandidates": cuts,
        "requiredExternal": required,
    }


def closure_interface(asm: Assembly, targets: set[int]) -> dict[str, Any]:
    """Slicer result for one assembly plus its external contracts grouped by object."""
    result = slicer.slice_behavior_closure(asm.rules, asm.roots, asm.bins, target_resources=targets)
    grouped: dict[str, dict[str, int]] = defaultdict(lambda: defaultdict(int))
    for contract in result["externalContracts"]:
        obj = contract.get("sink") or contract.get("resource")
        if obj is None and "bit" in contract:
            obj = f"bit{contract['bit']}"
        if obj is not None:
            grouped[contract["kind"]][obj] += 1
    unclosed: dict[str, int] = defaultdict(int)
    for path in result["unclosedPaths"]:
        unclosed[path["kind"]] += 1
    declarers = sorted({
        bundle_of(asm.bins[int(b["resource"], 16)]["declaredBy"])
        for b in result["requiredLocalBins"] if b.get("declaredBy") and int(b["resource"], 16) in asm.bins
    })
    return {
        "slicedRuleCount": result["slicedRuleCount"],
        "slicedRules": result["slicedRules"],
        "retainedBundles": sorted(bundle_of(b) for b in result["retainedBundles"]),
        "declarers": declarers,
        "requiredLocalBins": result["requiredLocalBins"],
        "externalContracts": {k: dict(v) for k, v in sorted(grouped.items())},
        "unclosedPaths": dict(unclosed),
    }


def assemble(store, unit_spec: str, extra_excluded: set[int] | None = None) -> Assembly:
    """Same steps as RetailBehaviorStore.slice_retail_unit, returning the parts."""
    unit_tgi = store.resolve_unit_tgi(unit_spec)
    main_props = store.effective_props(unit_tgi)
    excluded = set(extra_excluded or set())
    if slicer.PROP_EXCLUDED_BUNDLES in main_props:
        excluded.update(slicer.unwrap_id(v) for v in main_props[slicer.PROP_EXCLUDED_BUNDLES][2])
    owner = store.records[unit_tgi][0]
    ordered = [(f"unit:{slicer.hex32(unit_tgi[1])}:{slicer.hex32(unit_tgi[2])}@{owner}", main_props)]
    mounted: list[str] = []
    for col in slicer.PROP_BUNDLES:
        if col not in main_props:
            continue
        for value in main_props[col][2]:
            bid = slicer.unwrap_id(value)
            if bid in excluded:
                continue
            for b_owner, b_tgi, _ in store.by_instance.get(bid, ()):
                if (b_tgi[1] & 0xFFFF) == 0xC700:
                    ordered.append((f"{slicer.hex32(bid)}@{b_owner}", store.effective_props(b_tgi)))
                    mounted.append(f"{slicer.hex32(bid)}@{b_owner}")
    bins = slicer.evaluate_unit_bins(ordered, main_props)
    roots: list[dict[str, Any]] = []
    for label, bag in ordered:
        roots.extend(slicer.collect_bag_roots(label, bag))
    rules: dict[int, dict[str, Any]] = {}
    queue: deque[int] = deque(r["ruleId"] for r in roots if r.get("ruleId"))
    while queue:
        rid = queue.popleft()
        if not rid or rid == 0xFFFFFFFF or rid in rules or rid not in store.rules:
            continue
        specialized = slicer.specialise_unit_rule(store.rules[rid][1], main_props)
        rules[rid] = specialized
        queue.extend([specialized["successRuleId"], specialized["failRuleId"]])
    return Assembly(rules, roots, bins, mounted)


def run(game_root: Path, catalog: Path | None, unit: str, targets: list[int],
        seed_bundles: set[str] | None, reduced: bool = True) -> dict[str, Any]:
    store = slicer.RetailBehaviorStore(game_root, catalog)
    full = assemble(store, unit)
    report = classify(full, targets, seed_bundles)
    report["unit"] = f"{slicer.hex32(store.resolve_unit_tgi(unit)[2])}"
    report["mountedBundles"] = len(full.mounted)
    report["forwardReachedRules"] = len(full.rules)
    report["fullAssembly"] = closure_interface(full, set(targets))
    if reduced:
        keep = set(report["keepBundles"])
        drop = {int(b.split("@")[0], 16) for b in full.mounted if bundle_of(b) not in keep}
        grown = assemble(store, unit, extra_excluded=drop)
        report["reducedAssembly"] = {
            "mountedBundles": len(grown.mounted),
            "forwardReachedRules": len(grown.rules),
            **closure_interface(grown, set(targets)),
        }
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--game-root", type=Path, required=True)
    parser.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    parser.add_argument("--unit", required=True, help="unit instance hex or T:G:I")
    parser.add_argument("--target", action="append", required=True, type=lambda s: int(s, 0),
                        help="target local bin (repeatable), e.g. 0x4E35BFA5")
    parser.add_argument("--seed-bundle", action="append", default=[],
                        help="override the seed bundle(s); default = declarers of the targets")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    report = run(args.game_root, args.catalog, args.unit, args.target,
                 {b.upper() for b in args.seed_bundle} or None)
    payload = json.dumps(report, indent=2, ensure_ascii=False) + "\n"
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(payload, encoding="utf-8", newline="\n")
    summary = {k: report[k] for k in ("unit", "seedBundles", "businessRuleCount", "keepBundles", "heavyDeclarers")}
    for name in ("fullAssembly", "reducedAssembly"):
        if name in report:
            part = report[name]
            summary[name] = {"slicedRuleCount": part["slicedRuleCount"],
                             "externalContracts": {k: len(v) for k, v in part["externalContracts"].items()},
                             "unclosedPaths": part["unclosedPaths"]}
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
