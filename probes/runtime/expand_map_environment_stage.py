"""Extend the verified 8192 m runtime gates to another authored city environment.

Each original CMP/JNE stays an equality test. The trampoline first compares
the GOLDEN environment, then the new environment, and returns to the original
JNE. Existing sizing, physics, frontage and flattening instructions are intact.
This stages a file only; it never launches or attaches to SimCity.
"""
import argparse
import hashlib
import json
import struct
from pathlib import Path

import pefile
from capstone import Cs, CS_ARCH_X86, CS_MODE_32

from edgewater_stage_native import stage

SOURCE = "ec73512ead5b540ab0f205b83f0380cf05baf76a9284bef61d2b705e5e61f993"
GOLDEN_ENVIRONMENT = 0xE11F2425
LANZHOU_ENVIRONMENT = 0xD818B3A4
EXPECTED_GATES = 16


def membership_body(compare, environment):
    old = struct.pack("<I", GOLDEN_ENVIRONMENT)
    if not compare.endswith(old) or environment == GOLDEN_ENVIRONMENT:
        raise ValueError("invalid environment comparison")
    added = compare[:-4] + struct.pack("<I", environment)
    # If GOLDEN matched, skip the new CMP without changing its flags.
    return compare + bytes((0x74, len(added))) + added


def describe(source, environment=LANZHOU_ENVIRONMENT):
    original = source.read_bytes()
    if hashlib.sha256(original).hexdigest() != SOURCE:
        raise ValueError("unexpected verified 8192 m runtime identity")
    pe = pefile.PE(data=original)
    decoder = Cs(CS_ARCH_X86, CS_MODE_32)
    old = struct.pack("<I", GOLDEN_ENVIRONMENT)
    rows = []
    at = 0
    while (at := original.find(old, at)) >= 0:
        matches = []
        for start in range(at - 6, at):
            rva = pe.get_rva_from_offset(start)
            instructions = list(decoder.disasm(original[start:at + 6], rva))
            if (len(instructions) >= 2 and instructions[0].mnemonic == "cmp"
                    and instructions[0].address + instructions[0].size == pe.get_rva_from_offset(at + 4)
                    and instructions[1].mnemonic == "jne"):
                matches.append((start, rva, instructions[0]))
        if len(matches) != 1:
            raise ValueError(f"ambiguous runtime environment gate at {at:#x}")
        start, rva, insn = matches[0]
        if not any(section.contains_rva(rva) and section.Characteristics & 0x20000000 for section in pe.sections):
            raise ValueError("environment gate is not executable code")
        stock = original[start:at + 4]
        rows.append({"name": f"environment-{rva:08x}", "rva": hex(rva),
                     "resumeRva": hex(rva + len(stock)), "stock": stock.hex(),
                     "body": membership_body(stock, environment).hex(), "callRva": None})
        at += 4
    if len(rows) != EXPECTED_GATES:
        raise ValueError(f"expected {EXPECTED_GATES} verified environment gates, got {len(rows)}")
    return {"sourceSha256": SOURCE, "environments": [hex(GOLDEN_ENVIRONMENT), hex(environment)], "stubs": rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    workspace = Path(__file__).resolve().parents[2]
    if not args.output.resolve().is_relative_to(workspace / "tmp"):
        parser.error("stage under the workspace tmp directory")
    manifest = describe(args.source)
    result = stage(args.source, describe)
    with args.output.open("xb") as handle:
        handle.write(result)
    manifest["sha256"] = hashlib.sha256(result).hexdigest()
    args.output.with_suffix(".json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(manifest["sha256"])


if __name__ == "__main__":
    main()
