"""Bounded offline inventory of main UnitRule local control bit 25.

Preserves unknown names and does not claim runtime firing or full control graph.
"""
import argparse
import json
import struct
from pathlib import Path
from unit_rule_resource_bridge import decode
from hero_villain_binding_audit import read_dump, ancestry


def audit(binary, dump_paths):
    data = binary.read_bytes()
    outer = decode(data, set())
    pool = data[outer['poolOffset']:outer['poolOffset'] + outer['poolSize']]
    offset, hits = 17, []
    for _ in range(outer['unitCount']):
        words = struct.unpack_from('>33I', data, offset)
        transports = struct.unpack_from('>I', data, offset + 132)[0]
        control = words[13]
        if control != 0xffffffff:
            if control + 80 > len(pool):
                raise ValueError('control bounds')
            flags = struct.unpack_from('<10Q', pool, control)
            bit = 1 << 25
            if (flags[0] | flags[2]) & bit:
                hits.append(dict(id=f'{words[0]:08X}', offset=offset,
                                 controlOffset=control, test=bool(flags[0] & bit),
                                 testValue=bool(flags[1] & bit), set=bool(flags[2] & bit),
                                 setValue=bool(flags[3] & bit)))
        offset += 144 + 12 * transports
    resource_rows = decode(data, {int(row['id'], 16) for row in hits})
    index = {row['tgi']: row for path in dump_paths for row in read_dump(path)}
    transports = {name: ancestry(index, '41EFC600', instance) for name, instance in [
        ('MaxisMan_SuperCar', '4FE3789B'), ('DrVu_SuperCar', 'A244C9FE'),
        ('MaxisMan_Reticulator', '5E7B19C8')]}
    return dict(binarySha256=outer['sha256'], exact=outer['exact'], controlBit=25,
                controlRows=hits, resourceRows=resource_rows['matches'], transports=transports,
                limitations=['Bit 25 formal enum name not recovered',
                             'Resource prefix is static before specialization',
                             'Template ancestry only; no runtime or geometric reachability claim'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--dump', type=Path, action='append', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = audit(args.binary, args.dump)
    args.out.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(dict(controlRows=len(result['controlRows']),
                          gaps={k: v['missing'] for k, v in result['transports'].items()})))
