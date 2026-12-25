"""H&V corpus-bounded ArgScript expansion, with source and macro provenance.

Supports only the constructs exercised by these supplied scripts. Unknown
condition grammar fails; unresolved external variables remain explicit.
Not a general ArgScript compiler or executable ERZ writer.
"""
import argparse
import ast
import fnmatch
import hashlib
import json
import re
from pathlib import Path

from hero_villain_source_audit import fnv1, early_identity
from unit_rule_resource_bridge import decode


def strip_comment(line):
    quote = None
    for i, char in enumerate(line):
        if char in '\"\'' and (i == 0 or line[i - 1] != '\\'):
            quote = None if quote == char else char if quote is None else quote
        if char == '#' and quote is None:
            return line[:i].strip()
    return line.strip()


def condition(text):
    def match(m):
        value, pattern = (x.strip().strip('\"\'') for x in m.groups())
        if any(c in pattern for c in '[]'):
            raise ValueError('unsupported wildcard pattern')
        return str(fnmatch.fnmatchcase(value.lower(), pattern.lower()))
    text = re.sub(r'\bmatch\s*\(\s*([^,()]+)\s*,\s*([^()]+)\s*\)', match, text, flags=re.I)
    tree = ast.parse(text.strip(), mode='eval')
    def run(node):
        if isinstance(node, ast.Constant) and isinstance(node.value, bool):
            return node.value
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.Not):
            return not run(node.operand)
        if isinstance(node, ast.BoolOp) and isinstance(node.op, (ast.Or, ast.And)):
            values = [run(x) for x in node.values]
            return any(values) if isinstance(node.op, ast.Or) else all(values)
        raise ValueError('unsupported condition: ' + text)
    return run(tree.body)


class Expander:
    def __init__(self, directory):
        self.files = {p.stem.split('_')[-1]: p for p in directory.glob('HeroesAndVillains-Scripts_257365692_*.aec')}
        self.macros, self.variables, self.output, self.includes = {}, {}, [], []

    def substitute(self, text, params):
        for name, value in params.items():
            text = text.replace('&{' + name + '}', value)
        for _ in range(32):
            old = text
            text = re.sub(r'\$\{([^{}]+)\}|\$(\w+)',
                          lambda m: self.variables.get(m[1] or m[2], m[0]), text)
            if old == text:
                return text
        raise ValueError('variable recursion')

    def file(self, instance, stack=(), calls=()):
        if instance in stack:
            raise ValueError('include cycle')
        path = self.files[instance]
        rows = [dict(text=strip_comment(line), file=str(path), line=i)
                for i, line in enumerate(path.read_text(encoding='utf-8-sig').splitlines(), 1)]
        self.includes.append(dict(path=str(path), sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
        self.lines(rows, {}, stack + (instance,), calls)

    def lines(self, rows, params, stack, calls):
        branches, i = [], 0
        while i < len(rows):
            row = rows[i]; i += 1
            text = self.substitute(row['text'], params)
            if not text:
                continue
            command = text.split()[0].lower().split('(')[0]
            active = all(x['active'] for x in branches)
            if command == 'if':
                value = condition(text[text.lower().index('if') + 2:]) if active else False
                branches.append(dict(parent=active, taken=value, active=active and value))
                continue
            if command in ('elseif', 'else'):
                if not branches:
                    raise ValueError('unmatched branch')
                b = branches[-1]
                value = (condition(text[6:]) if command == 'elseif' else True) if b['parent'] and not b['taken'] else False
                b['active'] = b['parent'] and not b['taken'] and value
                b['taken'] |= value
                continue
            if command == 'endif':
                if not branches:
                    raise ValueError('unmatched endif')
                branches.pop(); continue
            if not active:
                continue
            if command == 'include':
                name = re.fullmatch(r'include\s+"([^"]+)"', text, re.I)[1]
                self.file(f'{fnv1(Path(name).stem):08X}', stack, calls); continue
            if command == 'set':
                _, name, value = text.split(None, 2)
                self.variables[name] = value; continue
            if command == 'define':
                m = re.fullmatch(r'define\s+(\w+)\s*\((.*?)\)', text, re.I)
                if not m:
                    raise ValueError('unsupported define: ' + text)
                body = []
                while i < len(rows) and rows[i]['text'].lower() != 'enddef':
                    body.append(rows[i]); i += 1
                if i == len(rows):
                    raise ValueError('unclosed define')
                i += 1
                self.macros[m[1]] = (m[2].split(), body); continue
            if command == 'create':
                m = re.fullmatch(r'create\s+(\w+)\s*\((.*?)\)', text, re.I)
                if not m:
                    raise ValueError('unsupported create')
                names, body = self.macros[m[1]]
                args = m[2].split()
                if len(args) != len(names):
                    raise ValueError('macro arity')
                call = dict(file=row['file'], line=row['line'], macro=m[1], arguments=args)
                self.lines(body, dict(zip(names, args)), stack, calls + (call,)); continue
            self.output.append(dict(text=text, file=row['file'], line=row['line'], calls=list(calls)))
        if branches:
            raise ValueError('unclosed if')


def rules_of(rows):
    result, stack = [], []
    for row in rows:
        text = row['text']
        match = re.fullmatch(r'(unitRule|globalRule|mapRule)\s+(\w+)', text, re.I)
        if match:
            rule = dict(kind=match[1].lower(), name=match[2], ruleIdHex=f'{fnv1(match[2]):08X}',
                        origin=row, lines=[])
            result.append(rule); stack.append(rule)
        elif text.lower() == 'end':
            if not stack:
                raise ValueError('unmatched rule end')
            stack.pop()
        elif stack:
            stack[-1]['lines'].append(row)
    if stack:
        raise ValueError('unclosed rule')
    names = {r['name'].lower() for r in result}
    for rule in result:
        rule['edges'] = []
        for row in rule['lines']:
            m = re.match(r'(onSuccess|onFail|chain)\s+(\w+)', row['text'], re.I)
            if m:
                rule['edges'].append(dict(kind=m[1].lower(), target=m[2],
                                          external=m[2].lower() not in names, origin=row))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-dir', type=Path, required=True)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--early-binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args(); args.out.mkdir(parents=True, exist_ok=True)
    expander = Expander(args.source_dir)
    for root in ['8F06F716', 'F6ED959D']:
        expander.file(root)
    rules = rules_of(expander.output)
    unit = [r for r in rules if r['kind'] == 'unitrule']
    decoded = decode(args.binary.read_bytes(), {int(r['ruleIdHex'], 16) for r in unit})
    found = {r['ruleIdHex'][2:].upper() for r in decoded['matches'] if r['scope'] == 'unit'}
    for rule in unit:
        rule['lateBinaryIdentityMatch'] = rule['ruleIdHex'] in found
    unresolved = sorted(set(re.findall(r'\$\{[^}]+\}|\$\w+', '\n'.join(x['text'] for x in expander.output))))
    report = dict(sources=expander.includes, variables=expander.variables, rules=rules,
                  unitCount=len(unit), lateMatched=sum(r['lateBinaryIdentityMatch'] for r in unit),
                  lateSha256=decoded['sha256'], earlyIdentity=early_identity(args.early_binary, unit),
                  unresolvedExternalVariables=unresolved,
                  limitations=['Corpus-bounded preprocessor; not general ArgScript',
                               'External main-game variables retained unresolved',
                               'Hash identity does not establish version-equivalent fields or execution'])
    (args.out/'expanded.json').write_text(json.dumps(expander.output, indent=2), encoding='utf-8')
    (args.out/'expanded.er2').write_text('\n'.join(x['text'] for x in expander.output)+'\n', encoding='utf-8')
    (args.out/'rules.json').write_text(json.dumps(report, indent=2), encoding='utf-8')
    print(json.dumps({k:report[k] for k in ['unitCount','lateMatched','earlyIdentity','unresolvedExternalVariables']}))


if __name__ == '__main__':
    main()
