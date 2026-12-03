#!/usr/bin/env python3
"""Exercise coverage gate failures independently of the Rust runner."""

import copy
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import verify_rule_validation as gate


RULE = 'example-rule'
URL = 'https://example.test/'


class GateTests(unittest.TestCase):
    def setUp(self):
        temporary = self.enterContext(tempfile.TemporaryDirectory())
        base = Path(temporary)
        self.reports = base / 'reports'
        self.reports.mkdir()
        fixtures = base / 'fixtures'
        fixtures.mkdir()
        self.enterContext(patch.object(gate, 'FIXTURES', fixtures))
        sha = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=gate.ROOT, text=True).strip()
        self.metadata = {
            'suite_version': 1, 'fixture_version': 1, 'commit_sha': sha,
            'fixture_digest': gate.fixture_digest(fixtures), 'build_fingerprint': 'b' * 64,
            'run_id': 'a' * 32, 'runtime': {
                'os': 'linux', 'arch': 'x86_64', 'rustc': 'rustc 1.90.0', 'sonjoo': '0.1.0',
            },
        }
        self.contract = {
            'rule_id': RULE, 'behavior': 'Require a document title.', 'page_types': 'HTML',
            'prerequisites': 'The HTML document was parsed.', 'kinds': ['objective'],
            'sources': [{
                'url': 'https://html.spec.whatwg.org/multipage/semantics.html#the-title-element',
                'section': 'The title element', 'basis': 'requirement', 'reviewed': '2026-11-26',
            }],
            'evidence': 'Nonempty title present', 'required_modes': ['context'],
            'intents': {
                'healthy': {'outcomes': ['pass']}, 'defect': {'outcomes': ['fail']},
                'boundary': {'exemption': 'The signal is binary.'},
                'not-applicable': {'exemption': 'Applies to all HTML documents.'},
                'unavailable': {'exemption': 'The contract applies to parsed documents.'},
            },
            'binary_defect_statuses': ['fail'],
            'review': {'reviewer': 'fixture reviewer', 'date': '2026-11-26',
                       'note': 'Reviewed source and independent labels.',
                       'case_ids': [f'{RULE}.healthy', f'{RULE}.defect']},
        }
        self.scenarios = [self.scenario('healthy', 'pass', True), self.scenario('defect', 'fail', False)]
        self.inventory = {
            'metadata': self.metadata, 'registry': [{'id': RULE, 'category': 'core'}],
            'contracts': [self.contract], 'cases': [case for case, _ in self.scenarios],
        }
        self.category = {'version': 1, 'category': 'core', 'fixtures': {}}
        self.modes = {
            mode: {'metadata': copy.deepcopy(self.metadata), 'mode': mode,
                   'browser_version': None, 'results': []} for mode in gate.MODES
        }
        self.modes['context']['results'] = [result for _, result in self.scenarios]
        self.record_approval()

    @staticmethod
    def scenario(intent, status, found):
        case_id = f'{RULE}.{intent}'
        case = {
            'case_id': case_id, 'rule_id': RULE, 'intent': intent, 'mode': 'context',
            'scenario': 'Add or remove the title.', 'prerequisites': 'Parse the HTML.',
            'input': {
                'html': '<title>Example</title>' if found else '<h1>Example</h1>',
            },
            'expected': {'status': status, 'advisory': False, 'evidence': {
                '/details/found': found, '/details/pageUrl': '{{url}}',
            }},
        }
        result = {
            'case_id': case_id, 'rule_id': RULE, 'outcome': 'passed', 'diagnostics': [],
            'actual': {
                'ruleId': RULE, 'status': status,
                'score': {'pass': 100, 'fail': 0, 'not-measured': None}[status],
                'weight': 0 if status == 'not-measured' else 7,
                'scoringRole': 'unmeasured' if status == 'not-measured' else 'measured',
                'details': {'found': found, 'pageUrl': URL},
            },
            'observation': {'target_url': URL, 'entry_url': URL, 'origin': 'https://example.test',
                            'loopback_alias': None, 'requests': {}, 'report_evidence': {}},
        }
        return case, result

    def write_fixtures(self):
        self.category['contracts'] = self.inventory['contracts']
        self.category['cases'] = self.inventory['cases']
        (gate.FIXTURES / 'core.json').write_text(json.dumps(self.category), encoding='utf-8')
        self.metadata['fixture_digest'] = gate.fixture_digest(gate.FIXTURES)
        for mode in self.modes.values():
            mode['metadata']['fixture_digest'] = self.metadata['fixture_digest']

    def record_approval(self):
        # These tests author a synthetic review separately from the merged results.
        self.write_fixtures()
        self.contract['review']['content_digest'] = gate.review_content_digest(
            gate.FIXTURES, self.category, self.contract, self.category['cases'])
        self.write_fixtures()

    def write(self):
        documents = {'inventory': self.inventory} | self.modes
        for name, data in documents.items():
            (self.reports / f'{name}.json').write_text(json.dumps(data), encoding='utf-8')

    def verify(self, *flags):
        self.write()
        with patch('sys.argv', ['verify_rule_validation.py', '--input', str(self.reports), *flags]):
            with redirect_stdout(io.StringIO()):
                status = gate.main()
        summary = json.loads((self.reports / 'summary.json').read_text())
        self.assertTrue((self.reports / 'summary.txt').is_file())
        return status, summary

    def test_complete_catalog_and_binary_metrics(self):
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 0)
        self.assertEqual(report['coverage']['numerator'], 1)
        metrics = report['binary_metrics']
        self.assertEqual((metrics['true_positive'], metrics['true_negative']), (1, 1))
        self.assertEqual(metrics['precision']['value'], 1)
        self.assertEqual(metrics['recall']['value'], 1)

    def test_missing_required_outcome_and_review_are_incomplete(self):
        del self.contract['review']
        self.inventory['cases'].pop()
        self.modes['context']['results'].pop()
        self.write_fixtures()
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 1)
        self.assertEqual(report['status'], 'incomplete')
        self.assertEqual(report['rules'][RULE]['missing_requirements'],
                         ['independent contract and scenario review', 'defect [fail]'])
        self.assertEqual(self.verify('--allow-incomplete')[0], 0)
        self.assertEqual(report['binary_metrics']['sample_size'], 0)

    def test_cases_with_no_binary_labels_do_not_enter_binary_metrics(self):
        del self.contract['binary_defect_statuses']
        self.record_approval()
        status, report = self.verify()
        self.assertEqual(status, 0)
        self.assertEqual(report['binary_metrics']['sample_size'], 0)

    def test_missing_result_is_invalid_even_during_incremental_coverage(self):
        self.modes['context']['results'].pop()
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertIn('missing result records', report['error'])

    def test_missing_outcome_for_reviewed_rule_blocks_incremental_coverage(self):
        self.inventory['cases'].pop()
        self.modes['context']['results'].pop()
        self.contract['review']['case_ids'].remove(f'{RULE}.defect')
        self.record_approval()
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertEqual(report['rules'][RULE]['missing_requirements'], ['defect [fail]'])

    def test_removing_a_reviewed_scenario_fails_even_if_its_outcome_remains(self):
        self.contract['review']['case_ids'].append(f'{RULE}.another-defect')
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('reviewed scenario list differs', report['error'])

    def test_same_ids_cannot_preserve_approval_after_content_changes(self):
        changes = (
            ('contract behavior', self.contract, 'behavior', 'Allow missing document titles.'),
            ('source section', self.contract['sources'][0], 'section', 'A different section'),
            ('exemption', self.contract['intents']['boundary'], 'exemption', 'Other rationale.'),
            ('scenario text', self.scenarios[0][0], 'scenario', 'Use a synthetic healthy result.'),
            ('inline input', self.scenarios[0][0]['input'], 'html', '<title>Another title</title>'),
            ('assertion', self.scenarios[0][0]['expected']['evidence'], '/details/found', False),
        )
        for label, fields, key, changed in changes:
            with self.subTest(label=label):
                original = fields[key]
                fields[key] = changed
                self.write_fixtures()
                status, report = self.verify('--allow-incomplete')
                self.assertEqual(status, 1)
                self.assertIn('reviewed contract or fixture content differs', report['error'])
                fields[key] = original
        self.write_fixtures()
        self.assertEqual(self.verify()[0], 0)

    def test_named_fixture_edit_requires_review(self):
        case = self.scenarios[0][0]
        self.category['fixtures']['healthy'] = case.pop('input')
        case['fixture'] = 'healthy'
        self.record_approval()
        self.assertEqual(self.verify()[0], 0)
        self.category['fixtures']['healthy']['html'] = '<title>Changed</title>'
        self.write_fixtures()
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 1)
        self.assertIn('reviewed contract or fixture content differs', report['error'])

    def test_referenced_asset_edit_requires_review(self):
        assets = gate.FIXTURES / 'sites'
        assets.mkdir()
        asset = assets / 'entry.txt'
        asset.write_bytes(b'original')
        case, result = self.scenarios[0]
        case.update(mode='http', input={'route': '/entry',
                                         'routes': {'/entry': {'body': '<title>Example</title>'}},
                                         'www_routes': {'/entry': {'body_file': 'entry.txt'}}})
        self.modes['context']['results'].remove(result)
        self.modes['http']['results'].append(result)
        self.record_approval()
        self.assertEqual(self.verify()[0], 0)
        asset.write_bytes(b'modified')
        self.write_fixtures()
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 1)
        self.assertIn('reviewed contract or fixture content differs', report['error'])

    def test_inventory_cannot_substitute_a_source_assertion(self):
        expected = self.scenarios[0][0]['expected']
        del expected['evidence']['/details/pageUrl']
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('inventory case differs from fixture declarations', report['error'])

    def test_review_digest_preserves_exact_numeric_literals(self):
        self.scenarios[0][0]['input']['response_time_ms'] = 1.0
        self.record_approval()
        fixture = gate.FIXTURES / 'core.json'
        raw = fixture.read_text(encoding='utf-8')
        precise = raw.replace('"response_time_ms": 1.0', '"response_time_ms": 1.0000000000000000001')
        self.assertEqual(gate.parse_json(raw), gate.parse_json(precise))
        category = gate.parse_json(precise, exact_numbers=True)
        digest = gate.review_content_digest(gate.FIXTURES, category, category['contracts'][0],
                                           category['cases'])
        self.assertNotEqual(digest, self.contract['review']['content_digest'])

    def test_unknown_rule_id_is_invalid(self):
        self.contract['rule_id'] = 'other-rule'
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('unknown contract rule ID', report['error'])

    def test_new_registered_rule_requires_independent_validation(self):
        self.inventory['registry'].append({'id': 'new-rule', 'category': 'core'})
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 1)
        self.assertEqual(report['rules']['new-rule']['status'], 'incomplete')
        self.assertIn('independent contract', report['rules']['new-rule']['missing_requirements'])

    def test_duplicate_case_id_is_invalid(self):
        self.inventory['cases'].append(copy.deepcopy(self.inventory['cases'][0]))
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('duplicate case_id', report['error'])

    def test_duplicate_json_keys_are_invalid(self):
        self.write()
        (self.reports / 'http.json').write_text('{"mode":"http","mode":"crawl"}', encoding='utf-8')
        with self.assertRaisesRegex(gate.InvalidReport, 'duplicate JSON field'):
            gate.aggregate(self.reports)

    def test_unjustified_exemption_is_invalid(self):
        self.contract['intents']['boundary']['exemption'] = ' '
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('missing exemption rationale', report['error'])

    def test_stale_mixed_run_is_invalid(self):
        self.modes['context']['metadata']['run_id'] = 'c' * 32
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('mixed or stale run metadata', report['error'])

    def test_stale_fixture_digest_is_invalid(self):
        (gate.FIXTURES / 'core.json').write_text('{"cases": []}', encoding='utf-8')
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('fixture digest differs', report['error'])

    def test_www_routes_asset_is_included_in_digest(self):
        assets = gate.FIXTURES / 'sites'
        assets.mkdir()
        asset = assets / 'entry.txt'
        asset.write_text('original', encoding='utf-8')
        (gate.FIXTURES / 'core.json').write_text(json.dumps({
            'fixtures': {'site': {'www_routes': {'/entry': {'body_file': 'entry.txt'}}}},
            'cases': [],
        }), encoding='utf-8')
        original = gate.fixture_digest(gate.FIXTURES)
        asset.write_text('modified', encoding='utf-8')
        self.assertNotEqual(gate.fixture_digest(gate.FIXTURES), original)

    def test_www_origin_is_substituted_in_evidence(self):
        case, result = self.scenarios[0]
        case['expected']['evidence']['/details/alternate'] = '{{www_origin}}/entry'
        result['actual']['details']['alternate'] = 'http://www.localhost:9797/entry'
        result['observation']['www_origin'] = 'http://www.localhost:9797'
        self.record_approval()
        self.assertEqual(self.verify('--require-complete')[0], 0)

    def test_unsupported_result_cannot_pass(self):
        result = self.scenarios[1][1]
        result['actual'].update(status='not-measured', reason='unsupported')
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('unsupported cannot satisfy validation', report['error'])

    def test_mismatched_evidence_cannot_pass(self):
        self.scenarios[1][1]['actual']['details']['found'] = True
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('disagrees with expected evidence /details/found', report['error'])

    def test_passing_measured_result_requires_the_correct_score_and_positive_weight(self):
        actual = self.scenarios[1][1]['actual']
        for field, value in [('score', 100), ('score', False), ('weight', 0), ('weight', True)]:
            with self.subTest(field=field, value=value), patch.dict(actual, {field: value}):
                status, report = self.verify()
                self.assertEqual(status, 1)
                self.assertIn(field, report['error'])

    def test_passing_unmeasured_result_requires_zero_weight(self):
        case, result = self.scenario('unavailable', 'not-measured', False)
        case['expected']['reason'] = result['actual']['reason'] = 'probe-failed'
        self.contract['intents']['unavailable'] = {'outcomes': ['not-measured']}
        self.contract['review']['case_ids'].append(case['case_id'])
        self.inventory['cases'].append(case)
        self.modes['context']['results'].append(result)
        self.record_approval()
        self.assertEqual(self.verify()[0], 0)
        result['actual']['weight'] = 7
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('weight', report['error'])

    def test_unexpected_unmeasured_defect_counts_as_false_negative(self):
        result = self.scenarios[1][1]
        result['actual'].update(status='not-measured', reason='probe-failed')
        result['outcome'] = 'failed'
        result['diagnostics'] = ['expected fail; observed not-measured']
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertEqual(report['rules'][RULE]['status'], 'failed')
        metrics = report['binary_metrics']
        self.assertEqual(metrics['false_negative'], 1)
        self.assertEqual(metrics['recall']['value'], 0)
        self.assertIsNone(metrics['precision']['value'])

    def test_render_required_rule_cannot_qualify_through_context_only(self):
        self.inventory['registry'][0]['requiresRender'] = True
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertEqual(report['rules'][RULE]['missing_requirements'], ['browser execution'])

    def test_passing_browser_result_requires_chromium_version(self):
        case, result = self.scenarios[0]
        case['mode'] = 'browser'
        self.modes['context']['results'].remove(result)
        self.modes['browser']['results'] = [result]
        self.record_approval()
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('has no Chromium version', report['error'])

    def test_missing_mode_artifact_fails_complete_gate(self):
        del self.modes['browser']
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertEqual(report['missing_modes'], ['browser'])

    def test_integrity_failure_preserves_rust_diagnostics(self):
        artifact = self.reports / 'integrity-error.json'
        artifact.write_text(json.dumps({'error': 'wrong fixture category'}), encoding='utf-8')
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('wrong fixture category', report['error'])


if __name__ == '__main__':
    unittest.main()
