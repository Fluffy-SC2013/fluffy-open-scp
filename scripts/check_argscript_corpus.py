"""Real ER2 source identity, expansion differential and native subset checks.

Returns nonzero unless the complete requested corpus compiles. Partial successes
are written to the report and never promoted to complete acceptance.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--source-package", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--roots", nargs="+", default=["8F06F716", "F6ED959D"])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    os.environ["TMP"] = os.environ["TEMP"] = str(args.out.resolve())
    os.environ["OPENSCP_ER2_SOURCE_PACKAGE"] = str(args.source_package.resolve())
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    sys.dont_write_bytecode = True
    report_path = args.out / "rust-corpus.json"
    if report_path.exists():
        report_path.unlink()
    result = subprocess.run([
        "cargo", "run", "--locked", "-p", "openscp-sdk", "--no-default-features",
        "--features", "argscript,package", "--example", "argscript_corpus", "--",
        str(args.sources.resolve()), str(args.out.resolve()), *args.roots,
    ], cwd=ROOT)
    if not report_path.exists():
        return result.returncode or 1
    report = json.loads(report_path.read_text(encoding="utf-8"))
    # A failed invocation may not reuse a previous report.
    expected_package_hash = hashlib.sha256(args.source_package.read_bytes()).hexdigest()
    if report["referencePackage"]["sha256"] != expected_package_hash:
        raise RuntimeError("reference package identity mismatch")
    sys.path.insert(0, str(ROOT / "crates/sc-argscript/research/python"))
    from argscript_corpus_audit import attempt, load_corpus
    from argscript_syntax import scan
    from hero_villain_field_compare import compare
    from unit_rule_frontend import parse_expanded
    from unit_rule_resource_bridge import decode

    sources, _, _ = load_corpus(args.sources)
    bindings = {row["variable"]: "${" + row["variable"] + "}"
                for row in report["analysisOnlyBindings"]}
    reference = attempt(sources, args.roots, bindings)
    if not reference["complete"]:
        raise RuntimeError(reference["failure"])
    rows = json.loads((args.out / "rust-expanded.json").read_text(encoding="utf-8"))
    if len(rows) != len(reference["rows"]):
        raise RuntimeError("expanded row count differs")
    for ordinal, (rust, original) in enumerate(zip(rows, reference["rows"]), 1):
        tokens = scan(original["text"], "<expanded>")["lines"][0]["tokens"]
        path = re.sub(r"^<macro .*?@(.+):\d+>$", r"\1", original["file"])
        if (rust["arguments"] != [token["value"] for token in tokens]
                or rust["line"] != original["line"]
                or rust["file"].replace("\\", "/") != path.replace("\\", "/")):
            raise RuntimeError(f"source differential failed at row {ordinal}")
    ast = parse_expanded(reference["rows"])
    if ast["diagnostics"]:
        raise RuntimeError(ast["diagnostics"])
    if len(ast["rules"]) != report["rules"]:
        raise RuntimeError("typed rule count differs")
    by_name = {r["name"]: r for r in ast["rules"]}
    field_checks = 0
    for encoded in report["encodedSubset"]:
        data = Path(encoded["path"]).read_bytes()
        if hashlib.sha256(data).hexdigest() != encoded["sha256"]:
            raise RuntimeError("compiled output identity changed")
        decoded = decode(data, {encoded["id"]})
        source = dict(by_name[encoded["name"]])
        source["lines"] = [{"text": row["text"]} for row in source["body"]]
        checked = compare(source, decoded["matches"][0], data)
        if checked["unsupported"] or checked["binaryPrefixTruncated"]:
            raise RuntimeError("independent binary validation has unsupported fields")
        if any(not check["equal"] for check in checked["checks"]):
            raise RuntimeError(f"source/native field mismatch: {encoded['name']}")
        field_checks += len(checked["checks"])
    validation = dict(expandedRowsMatched=len(rows), typedRulesMatched=len(ast["rules"]),
                      encodedSubsetChecked=len(report["encodedSubset"]),
                      independentNativeFieldChecks=field_checks,
                      fullCompilationAccepted=report["fullCompilationAccepted"],
                      gameRuntimeVerified=False)
    (args.out / "validation.json").write_text(
        json.dumps(validation, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(validation), flush=True)
    return 0 if report["fullCompilationAccepted"] and result.returncode == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
