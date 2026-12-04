"""Offline Omega income audit using the existing ERZ resource-prefix probe.

No game process access or package mutations. UI symbols are evidence labels,
not proof that the winning runtime package exposes the same implementation.
"""
import argparse
import hashlib
import json
import re
import struct
from pathlib import Path

from unit_rule_resource_bridge import decode
from school_rule_schedule import sim_info


def audit(binary, ui_paths):
    symbols = {}
    sources = []
    for path in ui_paths:
        raw = path.read_bytes()
        sources.append({'path': str(path), 'sha256': hashlib.sha256(raw).hexdigest()})
        for name, value in re.findall(r'(kResourceID\w+)\s*[=:]\s*(\d+)', raw.decode('utf-8')):
            symbols[int(value)] = name
    data = binary.read_bytes()
    # Existing decoder validates the complete layout before returning evidence.
    if data[:13] != struct.pack('>III', 5, 2, 14) + b'\0':
        raise ValueError('unsupported ERZ identity')
    count = struct.unpack_from('>I', data, 13)[0]
    offset, ids = 17, set()
    for _ in range(count):
        ids.add(struct.unpack_from('>I', data, offset)[0])
        offset += 132
        edges = struct.unpack_from('>I', data, offset)[0]
        offset += 4 + edges * 12 + 8
        if offset > len(data):
            raise ValueError('unit record bounds')
    report = decode(data, ids)
    pool = data[report['poolOffset']:report['poolOffset'] + report['poolSize']]
    selected = []
    for row in report['matches']:
        found = False
        for ops in row.get('resourcePrefix', {}).values():
            for op in ops['values']:
                name = symbols.get(int(op['resourceId'], 16))
                if name:
                    op['symbol'] = name
                    found |= 'Omega' in name or 'Franchis' in name
        if found:
            sim_offset = struct.unpack_from('>i', data, row['offset'] + 8)[0]
            row['schedule'] = sim_info(pool, sim_offset)
            selected.append(row)
    report.update(matches=selected, binaryPath=str(binary), uiSources=sources,
                  selection='UI-named Omega resources in decoded unit resource prefix only')
    report['limitations'].extend([
        'UI symbol corpus is incomplete; unnamed Omega resources are not selected',
        'No runtime observation, no deployment identity claim, no full control-flow decoding',
    ])
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--ui', type=Path, action='append', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = audit(args.binary, args.ui)
    args.out.write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'exact': result['exact'], 'sha256': result['sha256'],
                      'selectedRules': len(result['matches']), 'out': str(args.out)}))
