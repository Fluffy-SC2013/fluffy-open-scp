"""Summarize native evidence without treating a slot or queue event as a task."""
import argparse
from collections import Counter
import json
from pathlib import Path


def summarize(rows, status):
    phases, rules = Counter(), {}
    failures, invalid, identities, changed, bridges = 0, 0, set(), [], []
    last_sequence = 0
    for row in rows:
        sequence = row.get('sequence')
        if type(sequence) is not int or sequence <= last_sequence:
            raise ValueError('invalid_event_sequence')
        last_sequence = sequence
        phases[row.get('phase', 'unknown')] += 1
        if row.get('channel') == 'hero-villain.error':
            invalid += 1
            continue
        if row.get('channel') != 'hero-villain.native' or row.get('schema') != 1:
            raise ValueError('unsupported_event')
        if row.get('phase') == 'transaction-op-queued':
            continue  # Queuing is not proof that redirect/destroy executed.
        if row.get('phase') in ['transaction-redirect', 'transaction-destroy']:
            a, b = row.get('beforeTransaction'), row.get('afterTransaction')
            if row.get('readErrors') or not row.get('nativeBoundaryObserved') or not a or not b:
                invalid += 1
                continue
            if row['phase'] == 'transaction-redirect' and a['slot'] == b['slot'] and a.get('identityComplete') and b.get('identityComplete') and b.get('active'):
                bridges.append(dict(sequence=sequence, game=row['game'], before=[a['slot'], a['stamp']], after=[b['slot'], b['stamp']], observedNativeRedirect=True))
            continue
        if row.get('readErrors') or row.get('sameUnit') is not True or row.get('sameRule') is not True:
            invalid += 1
            continue
        before, after = row['before'], row['after']
        if not all(s.get('stableUnitEntry') and s.get('stableUnitStamp') for s in [before, after]):
            invalid += 1
            continue
        key = row['ruleId']
        record = rules.setdefault(key, dict(eligibility=0, denied=0, execution=0))
        if row['phase'] == 'eligibility':
            record['eligibility'] += 1
            if row.get('nativeAllowed') is False:
                failures += 1
                record['denied'] += 1
        elif row['phase'] == 'execution':
            record['execution'] += 1
        for snap in [before, after]:
            tx = snap.get('transaction')
            if tx and tx.get('identityComplete') and tx.get('stableStamp'):
                identities.add((snap['game'], tx['slot'], tx['stamp']))
        a, b = before.get('transaction'), after.get('transaction')
        if a and b and (a['slot'], a['stamp']) != (b['slot'], b['stamp']):
            changed.append(dict(sequence=sequence, before=[a['slot'], a['stamp']],
                                after=[b['slot'], b['stamp']], joined=False))
    incomplete = bool(status.get('errors') or status.get('summary', {}).get('errors') or
                      status.get('summary', {}).get('dropped') or invalid)
    return dict(phases=dict(phases), rules=rules, nativeDenied=failures,
                invalidRows=invalid, distinctTransactionIdentities=len(identities),
                identityChanges=changed, captureIncomplete=incomplete,
                nativeRedirectBridges=bridges,
                gameplayAcceptance='pending',
                limitations=['Denied includes transport preflight and scheduled checks',
                             'Rule execution return is not success-chain acceptance',
                             'Changed stamps are not joined without explicit redirect execution',
                             'Before/after bin deltas are whole-call net effects, not per-op writes',
                             'No event does not prove absence of behavior'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    args = parser.parse_args()
    status = json.loads((args.capture / 'status.json').read_text(encoding='utf-8'))
    rows = [json.loads(line) for line in (args.capture / 'trace.jsonl').read_text(encoding='utf-8').splitlines() if line]
    report = summarize(rows, status)
    (args.capture / 'analysis.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps(report))
