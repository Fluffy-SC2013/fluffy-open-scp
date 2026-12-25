"""Check retail resource operations required by the ground RCI recipe candidates."""
import argparse
from pathlib import Path

from unit_rule_resource_bridge import decode


def operations(rule):
    return {(scope, int(op['resourceId'], 16), op['input'], op['output'])
            for scope, group in rule['resourcePrefix'].items() for op in group['values']}


def check(base, ep1):
    guest, total, vacancy = 0x18C38F50, 0x13FCC1CA, 0x4E35BFA5
    occupancy = {('local', guest, 0, 1), ('local', total, 0, 1), ('local', vacancy, 1, 0)}
    release = {(scope, resource, after, before) for scope, resource, before, after in occupancy}
    expected = {
        0x7A41EB3A: {('local', r, 1, 1) for r in (0x1055EA9E, 0x15303B54, 0x54B5A6C6)},
        0x91BF9728: {('local', r, 1, 0) for r in (0x1055EA9E, 0x15303B54, 0x54B5A6C6)},
        0x363704B5: {('local', 0xC34CE87F, 0, 1), ('local', 0x0439AD84, 0, 1)},
        0x774570F5: occupancy, 0x4AA6CB60: release, 0x6B2532D1: release,
        0x9962B361: {('global', 0x1AA9D48F, 1, 0)},
        0x93996808: {('global', 0x4F5740DA, 1, 0)},
        0x21CEA0DB: {('global', 0xDE20D795, 1, 0)},
    }
    counts = {0x767E58EB: 2, 0x46C3DDE3: 2, 0x01F5742A: 4,
              0x4265E2EF: 4, 0xB557BD02: 5, 0x96C9B4AD: 6}
    for path, contracts in [(base, expected), (ep1, counts)]:
        report = decode(path.read_bytes(), set(contracts))
        records = {row['ruleId']: row for row in report['matches'] if row['scope'] == 'unit'}
        for identity, contract in contracts.items():
            rule = records[identity]
            valid = (contract.issubset(operations(rule)) if isinstance(contract, set)
                     else rule['fromBinOps']['count'] == contract)
            if not valid:
                raise ValueError(f'{path}: rule {identity:08X} failed static contract')
        print(f"{path.name}: {len(contracts)} rule checks passed; SHA256 {report['sha256']}")


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('base', type=Path)
    parser.add_argument('ep1', type=Path)
    args = parser.parse_args()
    check(args.base, args.ep1)
