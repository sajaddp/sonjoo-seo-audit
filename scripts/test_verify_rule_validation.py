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
        self.modes = {
            mode: {'metadata': copy.deepcopy(self.metadata), 'mode': mode,
                   'browser_version': None, 'results': []} for mode in gate.MODES
        }
        self.modes['context']['results'] = [result for _, result in self.scenarios]

    @staticmethod
    def scenario(intent, status, found):
        case_id = f'{RULE}.{intent}'
        case = {
            'case_id': case_id, 'rule_id': RULE, 'intent': intent, 'mode': 'context',
            'scenario': 'Add or remove the title.', 'prerequisites': 'Parse the HTML.',
            'expected': {'status': status, 'advisory': False, 'evidence': {
                '/details/found': found, '/details/pageUrl': '{{url}}',
            }},
        }
        result = {
            'case_id': case_id, 'rule_id': RULE, 'outcome': 'passed', 'diagnostics': [],
            'actual': {'ruleId': RULE, 'status': status, 'details': {'found': found, 'pageUrl': URL}},
            'observation': {'target_url': URL, 'entry_url': URL, 'origin': 'https://example.test',
                            'loopback_alias': None, 'requests': {}, 'report_evidence': {}},
        }
        return case, result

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
        status, report = self.verify('--require-complete')
        self.assertEqual(status, 1)
        self.assertEqual(report['status'], 'incomplete')
        self.assertEqual(report['rules'][RULE]['missing_requirements'],
                         ['independent contract and scenario review', 'defect [fail]'])
        self.assertEqual(self.verify('--allow-incomplete')[0], 0)

    def test_missing_result_is_invalid_even_during_incremental_coverage(self):
        self.modes['context']['results'].pop()
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertIn('missing result records', report['error'])

    def test_missing_outcome_for_reviewed_rule_blocks_incremental_coverage(self):
        self.inventory['cases'].pop()
        self.modes['context']['results'].pop()
        self.contract['review']['case_ids'].remove(f'{RULE}.defect')
        status, report = self.verify('--allow-incomplete')
        self.assertEqual(status, 1)
        self.assertEqual(report['rules'][RULE]['missing_requirements'], ['defect [fail]'])

    def test_removing_a_reviewed_scenario_fails_even_if_its_outcome_remains(self):
        self.contract['review']['case_ids'].append(f'{RULE}.another-defect')
        status, report = self.verify()
        self.assertEqual(status, 1)
        self.assertIn('reviewed scenario list differs', report['error'])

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
