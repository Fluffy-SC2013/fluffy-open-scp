"""Native-derived lexical examples, malformed inputs and real corpus checks."""
import json
import copy
import subprocess
import sys
import tempfile
from pathlib import Path
import unittest

from argscript_syntax import scan
from hero_villain_expand import Expander, rules_of
from unit_rule_frontend import parse_expanded, quantity
from unit_rule_frontend_audit import compare_typed

ROOT = Path(__file__).resolve().parents[2]


def rows(text):
    return [dict(text=line, file='fixture.er2', line=i, calls=[])
            for i, line in enumerate(text.splitlines(), 1)]


class LexicalContract(unittest.TestCase):
    def values(self, text):
        result = scan(text)
        self.assertEqual(result['diagnostics'], [])
        return [t['value'] for line in result['lines'] for t in line['tokens']]

    def test_lossless_source_nested_block_comments_and_original_positions(self):
        source = '  local#< hidden #< nested #> #> R out 2 # tail\r\n#<\r\nignored\r\n#>\r\n'
        doc = scan(source, 'source.er2')
        self.assertEqual(doc['diagnostics'], [])
        self.assertEqual(''.join(line['raw'] for line in doc['lines']), source)
        token = doc['lines'][0]['tokens'][1]
        self.assertEqual(token['value'], 'R')
        self.assertEqual(source[token['span']['start']:token['span']['end']], 'R')
        self.assertEqual(token['span']['column'], source.index(' R ') + 2)

    def test_comment_removal_can_concatenate_token_without_fabricated_space(self):
        doc = scan('foo#< comment #>bar')
        token = doc['lines'][0]['tokens'][0]
        self.assertEqual(token['value'], 'foobar')
        self.assertEqual(len(token['sourceSegments']), 2)
        self.assertEqual(token['raw'], 'foo#< comment #>bar')

    def test_parenthesized_arguments_and_adjacent_name_are_separate(self):
        self.assertEqual(self.values('create Make("a b" nested(x,y))'),
                         ['create', 'Make', '"a b" nested(x,y)'])

    def test_quotes_protect_comment_but_single_quote_is_not_argument_group(self):
        self.assertEqual(self.values('output "a#b" \'c d\' # ignored'), ['output', 'a#b', "'c", "d'"])

    def test_backslash_does_not_make_shell_style_escaped_double_quote(self):
        doc = scan(r'output "a\"b"')
        self.assertIn('AS002', [d['code'] for d in doc['diagnostics']])

    def test_repeated_options_negative_values_and_quoted_option(self):
        doc = scan('options -or A -or B -amount -3 "-or"')
        options = doc['lines'][0]['arguments']['options']
        self.assertEqual([o['name'] for o in options], ['or', 'or', 'amount'])
        self.assertEqual([t['value'] for t in options[2]['arguments']], ['-3', '-or'])

    def test_explicit_lexical_errors_have_source_location(self):
        for text, code in [('x )', 'AS003'), ('x (a', 'AS004'), ('x "a', 'AS002'),
                           ('x -', 'AS005'), ('#>', 'AS001'), ('#< missing', 'AS006')]:
            with self.subTest(text=text):
                errors = scan(text, 'bad.er2')['diagnostics']
                self.assertTrue(any(e['code'] == code for e in errors))
                self.assertTrue(all(e['file'] == 'bad.er2' and e['line'] == 1 and e['column'] >= 1 for e in errors))

    def test_vertical_tab_is_whitespace_not_a_new_physical_line(self):
        doc = scan('local\vR out 1\rnext')
        self.assertEqual(len(doc['lines']), 2)
        self.assertEqual([t['value'] for t in doc['lines'][0]['tokens']], ['local', 'R', 'out', '1'])


class ExpandedContract(unittest.TestCase):
    def test_cli_rejects_unknown_command_and_writes_reviewable_diagnostics(self):
        with tempfile.TemporaryDirectory(prefix='openscp-frontend-test-') as directory:
            source = Path(directory) / 'expanded.json'
            output = Path(directory) / 'diagnostics.json'
            source.write_text(json.dumps(rows('unitRule A\nunknown x\nend')), encoding='utf-8')
            result = subprocess.run([sys.executable, str(Path(__file__).with_name('unit_rule_frontend.py')),
                                     str(source), '--expanded-json', '--out', str(output)],
                                    capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 1)
            report = json.loads(output.read_text(encoding='utf-8'))
            self.assertEqual(report['diagnostics'][0]['code'], 'UR008')
            self.assertEqual(report['diagnostics'][0]['origin']['line'], 2)
            self.assertFalse(report['packageCompilationAllowed'])

    def test_dynamic_capacity_external_variables_and_chain_are_typed(self):
        result = parse_expanded(rows('unitRule A\nlocal R out !Space@local\nglobal Points out ${External}\nchain B\nend'))
        self.assertTrue(result['success'])
        body = result['rules'][0]['body']
        self.assertEqual(body[0]['quantity']['kind'], 'binRead')
        self.assertTrue(body[0]['quantity']['remainingCapacity'])
        self.assertEqual(result['unresolvedVariables'], ['${External}'])
        self.assertEqual([e['branch'] for e in result['rules'][0]['edges']], ['success', 'fail'])
        self.assertTrue(all(e['resolution'] == 'external-unresolved' for e in result['rules'][0]['edges']))
        self.assertFalse(result['packageCompilationAllowed'])

    def test_external_variables_in_preserved_timing_commands_are_not_lost(self):
        result = parse_expanded(rows('unitRule A\nrate ${TenGameMinutes}\ntimeTrigger Day $Hour8\nend'))
        self.assertEqual(result['unresolvedVariables'], ['$Hour8', '${TenGameMinutes}'])

    def test_native_option_only_success_action_and_vector_group_are_retained(self):
        result = parse_expanded(rows('unitRule A\nonSuccess -createUnit PanicMarker (0, 3, 0)\nend'))
        self.assertTrue(result['success'])
        action = result['rules'][0]['body'][0]['syntax']['arguments']['options'][0]
        self.assertEqual(action['name'], 'createUnit')
        self.assertEqual([t['value'] for t in action['arguments']], ['PanicMarker', '0, 3, 0'])

    def test_invalid_and_unsupported_streams_are_not_silently_accepted(self):
        examples = [('end', 'UR006'), ('unitRule A\nunknown x\nend', 'UR008'),
                    ('unitRule A\nlocal R bad 1\nend', 'UR009'),
                    ('unitRule A\nlocal R out !R@invented\nend', 'UR010'),
                    ('unitRule A\nunitRule B\nend', 'UR002'),
                    ('unitRule A', 'UR013'), ('if(x)', 'UR007'),
                    ('unitRule A\nend\nunitRule a\nend', 'UR004')]
        for text, code in examples:
            with self.subTest(text=text):
                result = parse_expanded(rows(text))
                self.assertFalse(result['success'])
                self.assertIn(code, [d['code'] for d in result['diagnostics']])

    def test_rule_types_have_separate_symbol_namespaces_and_generated_origin(self):
        source = rows('unitRule A\nend\nglobalRule A\nend')
        source[0]['calls'] = [dict(file='caller.er2', line=20, macro='Make')]
        result = parse_expanded(source)
        self.assertTrue(result['success'])
        self.assertEqual(result['rules'][0]['origin']['calls'][0]['line'], 20)
        self.assertEqual(quantity('-1')['value'], -1)

    def test_real_raw_and_expanded_corpus_preserves_identities_and_edge_count(self):
        directory = ROOT / 'tmp/aec-extract'
        paths = list(directory.glob('HeroesAndVillains-Scripts_257365692_*.aec'))
        if not paths:
            self.skipTest('explicit research corpus absent')
        self.assertEqual(len(paths), 23)
        for path in paths:
            doc = scan(path.read_text(encoding='utf-8-sig'), str(path))
            self.assertFalse(doc['diagnostics'], path)
        expander = Expander(directory)
        for root in ['8F06F716', 'F6ED959D']:
            expander.file(root)
        expected = rules_of(expander.output)
        actual = parse_expanded(expander.output)
        self.assertEqual(actual['diagnostics'], [])
        self.assertEqual([(r['kind'], r['name'], r['ruleIdHex']) for r in actual['rules']],
                         [(r['kind'], r['name'], r['ruleIdHex']) for r in expected])
        self.assertEqual(len(actual['rules']), 334)
        for old, new in zip(expected, actual['rules']):
            self.assertEqual([n['text'] for n in new['body']], [n['text'] for n in old['lines']])
            self.assertEqual(len(new['edges']), sum(2 if e['kind'] == 'chain' else 1 for e in old['edges']))
        generated_text = '\n'.join(row['text'] for row in expander.output) + '\n'
        for rule in actual['rules']:
            for node in [rule['header']] + rule['body'] + [rule['end']]:
                for token in node['syntax']['tokens']:
                    span = token['span']
                    self.assertEqual(span['line'], node['generatedLine'])
                    self.assertEqual(generated_text[span['start']:span['end']], token['text'])
        data = (ROOT / 'tmp/rosetta/hv_277156632.aeb').read_bytes()
        baseline = compare_typed(actual, data)
        self.assertEqual((baseline['checks'], baseline['equal'], len(baseline['differences'])), (3732, 3730, 2))
        changed = copy.deepcopy(actual)
        rule = next(r for r in changed['rules'] if r['name'] == 'VillainBase_SendHenchmen')
        operation = next(n for n in rule['body'] if n.get('resource') == 'CriminalHome')
        operation['quantity']['scope'] = 'global'
        mismatch = compare_typed(changed, data)
        self.assertTrue(any(d['rule'] == 'VillainBase_SendHenchmen' for d in mismatch['differences']))


if __name__ == '__main__':
    unittest.main()
