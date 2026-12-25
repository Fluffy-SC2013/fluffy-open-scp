"""Audit the RuleRandomCells counter recurrence; does not execute or patch SimCity.

Source evidence: docs/source-code/SimCity-dev-ida.c,
GB::cEcoMap::RuleRandomCells, recurrence at line 687257.
Counter coverage is not simulation coverage or runtime acceptance.
"""
import argparse
import json


def audit(side):
    if not 1 <= side <= 2048:
        raise ValueError('grid side must be in 1..2048')
    count = side * side
    mask = count - 1
    phase = 0
    period = 0
    while True:
        phase = (phase + 1) & mask
        period += 1
        if phase == 0:
            break
    return {'side': side, 'cellCount': count, 'counterMask': hex(mask),
            'counterPeriod': period, 'fullCounterPeriod': period == count}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--side', type=int, action='append')
    args = parser.parse_args()
    print(json.dumps({'method': 'source-recurrence arithmetic, not native execution',
                      'grids': [audit(side) for side in (args.side or [256, 384, 512, 1024])]},
                     indent=2))


if __name__ == '__main__':
    main()
