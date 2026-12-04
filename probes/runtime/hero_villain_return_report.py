"""Annotate observed H&V calls without joining different transaction identities.

Run after capture cleanup. Resource deltas are whole-call net effects, and a
missing transaction binding is distinct from a zero resource amount.
"""
import argparse
from collections import Counter
import json
from pathlib import Path

from hero_villain_summarize import summarize
from unit_rule_resource_bridge import decode

ROOT = Path(__file__).resolve().parents[2]


def annotate(rows, names, rules):
    result = []
    for row in rows:
        if row.get('phase') != 'execution':
            continue
        before, after = row['before'], row.get('after', {})
        mapping = {index: names.get(key[2:].upper(), key) for key, index in row['resourceMap'].items()}
        tx = before.get('transaction')
        deltas = []
        for scope in ['local', 'global', 'transaction']:
            a, b = before.get(scope), after.get(scope)
            if scope == 'transaction':
                a = a.get('bins') if a else None
                b = b.get('bins') if b else None
            if a is None or b is None:
                continue
            av = {v['resourceIndex']: v['amount'] for v in a['selected']}
            bv = {v['resourceIndex']: v['amount'] for v in b['selected']}
            deltas.extend(dict(scope=scope, resource=mapping.get(index, str(index)), before=value,
                               after=bv[index]) for index, value in av.items()
                          if index in bv and bv[index] != value)
        result.append(dict(sequence=row['sequence'], tick=before['tickBefore'],
                           unit=[before['unitSlot'], before['unitStamp'], before['unitEntryId']],
                           transaction=[tx['slot'], tx['stamp']] if tx else None,
                           creator=tx.get('creator') if tx else None,
                           cargo={mapping.get(v['resourceIndex'], str(v['resourceIndex'])): v['amount']
                                  for v in tx['bins']['selected']} if tx else None,
                           ruleId=row['ruleId'], ruleName=rules.get(row['ruleId']),
                           resourceKey=row['loadedRuleResourceKey'], applyCount=row['applyCount'],
                           bindingAfter=after.get('transaction', {}).get('slot') if after.get('transaction') else None,
                           netDeltas=deltas))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    args = parser.parse_args()
    status = json.loads((args.capture / 'status.json').read_text())
    config = json.loads((args.capture / 'config.json').read_text())
    rows = [json.loads(line) for line in (args.capture / 'trace.jsonl').read_text().splitlines()]
    names = json.loads((args.capture / 'resource-names.json').read_text())
    source = json.loads((ROOT / 'tmp/hero-villain-language-20261128/expanded/rules.json').read_text())
    rules = {'0x' + rule['ruleIdHex'].lower(): rule['name'] for rule in source['rules']}
    events = annotate(rows, names, rules)
    returns = [e for e in events if e['ruleId'] == '0x812fdeac']
    analysis = summarize(rows, status)
    main_ids = {int(e['ruleId'], 16) for e in events if e['resourceKey']['instance'] == '0x622b9cd7'}
    static = decode((ROOT / 'tmp/rule-main-287520926.bin').read_bytes(), main_ids)
    (args.capture / 'observed-main-static.json').write_text(json.dumps(static, indent=2))
    local_follow = bool(config.get('followLocal'))
    report = dict(capture=analysis, localFollow=local_follow, stopReason=status.get('stopReason'), returns=len(returns),
                  returnXPCounts=dict(Counter(str(e['cargo'].get('CriminalXP')) for e in returns)),
                  returnEvents=returns, events=events,
                  limitations=[('Related target local processing captured for selected rule IDs; target-level provenance is not a unique person ID'
                                if local_follow else 'Main target local processing after transport unbinding is outside creator filter'),
                               'Different outbound and return transactions are not joined by slot or story',
                               'Zero XP proves no XP cargo at reception, not a unique failure reason',
                               'Named rules use source hash matches; unnamed main rules retain IDs',
                               'Calls on HQ may also observe skill delivery, not only criminals'])
    (args.capture / 'return-report.json').write_text(json.dumps(report, indent=2))
    (args.capture / 'analysis.json').write_text(json.dumps(analysis, indent=2))
    print(json.dumps({k: report[k] for k in ['returns', 'returnXPCounts', 'capture']}))


if __name__ == '__main__':
    main()
