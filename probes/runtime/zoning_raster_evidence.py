"""Extract pinned development zoning raster tables and instruction references.

Offline PE reads only. Addresses are specific to this unwrapped development EXE.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct


EXPECTED_SHA256 = '03045b870a3b3c405af72e0cd21c07aed1dfa9f08c0b8dd12aece4bcbf1f056e'
# Name, VA, entries, first low-word instruction, first high-word instruction.
TABLES = (
    ('insertUp0', 0xc649d0, 17, 0x821930, 0x821937),
    ('insertUp1', 0xc64948, 17, 0x821953, 0x82195a),
    ('insertDown0', 0xc648c0, 17, 0x821b8d, 0x821b94),
    ('insertDown1', 0xc64838, 17, 0x821bb0, 0x821bb7),
    ('queryUp', 0xc647f0, 9, 0x820f72, 0x820f79),
    ('queryDown', 0xc647a0, 9, 0x821071, 0x821078),
)


def validate_values(tables):
    """Cross-check the recovered byte masks, including the two 8-bit halves."""
    up = [(1 << i) - 1 for i in range(9)]
    down = [255 ^ v for v in up]
    expected = dict(queryUp=up, queryDown=down,
                    insertUp0=up + [255] * 8, insertUp1=[0] * 8 + up,
                    insertDown0=down + [0] * 8, insertDown1=[255] * 8 + down)
    if tables != expected:
        raise ValueError('raster_table_content_mismatch')


def extract(binary):
    data = binary.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if digest != EXPECTED_SHA256:
        raise ValueError('zoning_development_binary_identity_mismatch')
    import capstone
    import pefile
    pe = pefile.PE(data=data, fast_load=True)
    if pe.OPTIONAL_HEADER.ImageBase != 0x400000 or pe.FILE_HEADER.Machine != 0x14c:
        raise ValueError('unexpected_pe_architecture')
    cs = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_32)
    cs.detail = True
    tables, evidence = {}, []
    for name, va, count, low, high in TABLES:
        blob = pe.get_data(va - 0x400000, count * 8)
        if len(blob) != count * 8:
            raise ValueError('truncated_raster_table')
        tables[name] = list(struct.unpack('<' + 'Q' * count, blob))
        refs = []
        for address, displacement in ((low, va), (high, va + 4)):
            raw = pe.get_data(address - 0x400000, 7)
            instructions = list(cs.disasm(raw, address))
            if len(instructions) != 1 or instructions[0].size != 7:
                raise ValueError('invalid_raster_reference_instruction')
            ins = instructions[0]
            memory = ins.operands[1]
            if (ins.mnemonic != 'mov' or memory.type != capstone.x86.X86_OP_MEM
                    or memory.mem.base != 0 or memory.mem.index != capstone.x86.X86_REG_ECX
                    or memory.mem.scale != 8 or memory.mem.disp != displacement):
                raise ValueError('raster_reference_mismatch')
            refs.append(dict(va=hex(address), bytes=raw.hex(), instruction=ins.mnemonic + ' ' + ins.op_str))
        evidence.append(dict(name=name, va=hex(va), entries=count,
                             sha256=hashlib.sha256(blob).hexdigest(), references=refs))
    validate_values(tables)
    return dict(binary=str(binary.resolve()), sha256=digest,
                evidenceKind='offline-pe-and-capstone', tables=tables, evidence=evidence,
                nativeExecutionCompared=False, retailAddressesVerified=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = extract(args.binary)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(dict(sha256=result['sha256'], tables=len(result['tables']),
                          references=sum(len(r['references']) for r in result['evidence']))))


if __name__ == '__main__':
    main()
