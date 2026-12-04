#!/usr/bin/env python3
"""Merge and verify the rule lab's production-engine validation reports."""

import argparse
from collections import Counter, defaultdict
from datetime import date
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'tests' / 'fixtures' / 'rule_validation'
MODES = ('context', 'http', 'crawl', 'browser')
INTENTS = ('healthy', 'defect', 'boundary', 'not-applicable', 'unavailable')
MEASURED_SCORES = {'pass': 100, 'warn': 50, 'fail': 0}
STATUSES = {*MEASURED_SCORES, 'not-measured'}
OUTCOMES = ('passed', 'failed', 'skipped')
CONTROL_STATES = {'baseline', 'mutated', 'restored'}
REPORT_NAMES = {'summary.json', 'summary.txt'}
MISSING = object()
TLS_ASSETS = ('tls/root.der', 'tls/leaf.der', 'tls/leaf-key.der',
              'tls/leaf-utc.der', 'tls/leaf-other-ip.der')
OUTCOME_CONTRACT_PATH = ROOT / 'tests' / 'fixtures' / 'scoring-outcome-policy-11.1.json'


class InvalidReport(ValueError):
    """The supplied records cannot represent one consistent lab execution."""


class JsonNumber(str):
    """Retain a declared number without rounding it through binary floating point."""


def ensure(condition, message):
    if not condition:
        raise InvalidReport(message)


def nonblank(value):
    return isinstance(value, str) and bool(value.strip())


def record(value, fields, label):
    ensure(isinstance(value, dict) and fields <= value.keys(),
           f'{label}: expected an object with {", ".join(sorted(fields))}')
    return value


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        ensure(key not in result, f'duplicate JSON field {key!r}')
        result[key] = value
    return result


def reject_nonfinite(value):
    raise InvalidReport(f'non-finite JSON number {value}')


def parse_json(raw, *, exact_numbers=False):
    numbers = {'parse_float': JsonNumber, 'parse_int': JsonNumber} if exact_numbers else {}
    return json.loads(raw, object_pairs_hook=unique_object, parse_constant=reject_nonfinite, **numbers)


def read_json(path, *, exact_numbers=False):
    try:
        return parse_json(path.read_text(encoding='utf-8'), exact_numbers=exact_numbers)
    except (OSError, ValueError) as exc:
        raise InvalidReport(f'{path.name}: {exc}') from exc


def by_id(rows, field, label):
    ensure(isinstance(rows, list), f'{label}: expected an array')
    indexed = {}
    for row in rows:
        record(row, {field}, label)
        key = row[field]
        ensure(nonblank(key), f'{label}: invalid {field}')
        ensure(key not in indexed, f'{label}: duplicate {field} {key}')
        indexed[key] = row
    return indexed


def enum_list(values, choices, label, *, empty=False):
    ensure(isinstance(values, list) and (values or empty)
           and all(isinstance(value, str) and value in choices for value in values)
           and len(set(values)) == len(values), f'{label}: invalid or duplicate values')
    return values


def review_date(value, label):
    ensure(nonblank(value) and re.fullmatch(r'\d{4}-\d{2}-\d{2}', value),
           f'{label}: expected a review date in YYYY-MM-DD format')
    try:
        date.fromisoformat(value)
    except ValueError as exc:
        raise InvalidReport(f'{label}: invalid review date {value}') from exc


def verify_metadata(metadata):
    label = 'inventory metadata'
    record(metadata, {'suite_version', 'fixture_version', 'commit_sha', 'fixture_digest',
                      'build_fingerprint', 'run_id', 'runtime'}, label)
    for key in ('suite_version', 'fixture_version'):
        ensure(type(metadata[key]) is int and metadata[key] == 1,
               f'{label}: unsupported {key} {metadata[key]!r}')
    for key, pattern in (('commit_sha', r'[0-9a-f]{40}|[0-9a-f]{64}'),
                         ('fixture_digest', r'[0-9a-f]{64}'),
                         ('build_fingerprint', r'[0-9a-f]{64}'),
                         ('run_id', r'[0-9a-f]{32}')):
        ensure(isinstance(metadata[key], str) and re.fullmatch(pattern, metadata[key]),
               f'{label}: invalid {key}')
    runtime = record(metadata['runtime'], {'arch', 'os', 'rustc', 'sonjoo'}, 'runtime')
    ensure(all(nonblank(value) for value in runtime.values()), 'runtime: missing version or platform')
    try:
        sha = subprocess.run(['git', 'rev-parse', 'HEAD'], cwd=ROOT, capture_output=True,
                             text=True, check=True, timeout=5).stdout.strip()
    except (OSError, subprocess.SubprocessError) as exc:
        raise InvalidReport(f'cannot identify the current checkout: {exc}') from exc
    ensure(metadata['commit_sha'] == sha,
           f'stale reports for commit {metadata["commit_sha"]}; checkout is {sha}')


def fixture_documents(directory):
    for path in sorted(directory.glob('*.json')):
        raw = path.read_bytes()
        yield path, raw, parse_json(raw, exact_numbers=True)


def input_assets(fixture):
    for field in ('routes', 'www_routes'):
        yield from (route['body_file'] for route in fixture.get(field, {}).values()
                    if route.get('body_file') is not None)
    if fixture.get('tls') is not None:
        yield from TLS_ASSETS


def fixture_asset(directory, relative):
    base = (directory / 'sites').resolve()
    asset = (base / relative).resolve()
    ensure(asset.is_relative_to(base) and asset.is_file(), f'invalid fixture asset {relative}')
    return asset.read_bytes()


def fixture_digest(directory, documents=None):
    digest = hashlib.sha256()
    assets = set()

    def add(name, content):
        digest.update(name.encode('utf-8'))
        digest.update(len(content).to_bytes(8, 'little'))
        digest.update(content)

    if documents is None:
        documents = fixture_documents(directory)
    for path, raw, payload in documents:
        add(path.stem, raw)
        inputs = list(payload.get('fixtures', {}).values())
        inputs.extend(case['input'] for case in payload['cases'] if case.get('input') is not None)
        for fixture in inputs:
            assets.update(input_assets(fixture))
    for relative in sorted(assets):
        add(relative, fixture_asset(directory, relative))
    return digest.hexdigest()


def canonical_json(value):
    if isinstance(value, JsonNumber):
        return value
    if isinstance(value, dict):
        return '{' + ','.join(f'{canonical_json(key)}:{canonical_json(value[key])}'
                              for key in sorted(value)) + '}'
    if isinstance(value, list):
        return '[' + ','.join(map(canonical_json, value)) + ']'
    return json.dumps(value, ensure_ascii=False, allow_nan=False)


def review_content_digest(directory, category, contract, cases):
    """Return the v1 SHA-256 of one rule's reviewable declarations and assets."""
    named = {}
    assets = set()
    for case in cases:
        name, inline = case.get('fixture'), case.get('input')
        ensure((name is None) != (inline is None),
               f'{case["case_id"]}: specify exactly one fixture name or inline input')
        if name is not None:
            named[name] = category.get('fixtures', {})[name]
            inline = named[name]
        assets.update(input_assets(inline))
    contents = {
        'format': 'sonjoo-rule-review-v1',
        'fixture_version': category['version'],
        'category': category['category'],
        'contract': {key: value for key, value in contract.items() if key != 'review'},
        'cases': cases,
        'fixtures': named,
        'assets': {path: hashlib.sha256(fixture_asset(directory, path)).hexdigest()
                   for path in sorted(assets)},
    }
    return hashlib.sha256(canonical_json(contents).encode('utf-8')).hexdigest()


def verify_fixture_reviews(documents, contracts, cases):
    """Bind both the approval and the artifact declarations to the current files."""
    source_contracts = {}
    source_cases = {}
    source_case_files = {}
    for path, _, category in documents:
        grouped_cases = defaultdict(list)
        for case in category['cases']:
            grouped_cases[case['rule_id']].append(case)
            case_id = case['case_id']
            ensure(case_id not in source_cases, f'duplicate source case ID {case_id}')
            source_cases[case_id] = case
            source_case_files[case_id] = path.name
        for contract in category['contracts']:
            rule_id = contract['rule_id']
            ensure(rule_id not in source_contracts, f'duplicate source contract {rule_id}')
            source_contracts[rule_id] = contract
            if review := contract.get('review'):
                digest = review_content_digest(FIXTURES, category, contract, grouped_cases[rule_id])
                ensure(review['content_digest'] == digest,
                       f'{rule_id}: reviewed contract or fixture content differs from approval')
    ensure(source_contracts.keys() == contracts.keys(),
           'inventory contract IDs differ from fixture declarations')
    ensure(source_cases.keys() == cases.keys(), 'inventory case IDs differ from fixture declarations')
    for label, source, reported in (('contract', source_contracts, contracts),
                                    ('case', source_cases, cases)):
        for key in source:
            ensure(canonical_json(source[key]) == canonical_json(reported[key]),
                   f'{key}: inventory {label} differs from fixture declarations')
    return source_case_files


def load_inventory(path):
    raw = path.read_bytes()
    payload = record(parse_json(raw), {'metadata', 'registry', 'contracts', 'cases'}, path.name)
    verify_metadata(payload['metadata'])
    documents = list(fixture_documents(FIXTURES))
    ensure(payload['metadata']['fixture_digest'] == fixture_digest(FIXTURES, documents),
           'stale artifacts: fixture digest differs from the current checkout')
    registry = by_id(payload['registry'], 'id', 'registry')
    ensure(registry, 'registry: empty rule inventory')
    for rule_id, rule in registry.items():
        ensure(nonblank(rule.get('category')), f'{rule_id}: missing registry category')
        for field in ('advisory', 'requiresRender'):
            ensure(type(rule.get(field, False)) is bool, f'{rule_id}: invalid registry {field}')
    contracts = by_id(payload['contracts'], 'rule_id', 'contracts')
    cases = by_id(payload['cases'], 'case_id', 'cases')
    for rule_id, contract in contracts.items():
        ensure(rule_id in registry, f'unknown contract rule ID {rule_id}')
        verify_contract(rule_id, contract)
    groups = defaultdict(dict)
    declared_cases = defaultdict(set)
    for case_id, case in cases.items():
        verify_case(case_id, case, contracts)
        declared_cases[case['rule_id']].add(case_id)
        if control := case.get('control'):
            group_id = (case['rule_id'], control['group'])
            variant = control['variant']
            ensure(variant not in groups[group_id], f'{case_id}: duplicate control variant {variant}')
            groups[group_id][variant] = case
    for rule_id, contract in contracts.items():
        if review := contract.get('review'):
            approved = set(review['case_ids'])
            declared = declared_cases[rule_id]
            ensure(approved == declared,
                   f'{rule_id}: reviewed scenario list differs from fixture declarations '
                   f'(missing: {sorted(approved - declared)}; unreviewed: {sorted(declared - approved)})')
    for group, variants in groups.items():
        ensure(variants.keys() == CONTROL_STATES, f'{group}: incomplete mutation control')
        baseline, mutated, restored = (variants[state] for state in ('baseline', 'mutated', 'restored'))
        ensure(baseline['intent'] == restored['intent'] == 'healthy'
               and mutated['intent'] == 'defect'
               and baseline['expected'] == restored['expected']
               and baseline['expected']['status'] != mutated['expected']['status'],
               f'{group}: mutation control must distinguish healthy and defective behavior')
    declarations = parse_json(raw, exact_numbers=True)
    case_files = verify_fixture_reviews(documents, by_id(declarations['contracts'], 'rule_id', 'contracts'),
                                        by_id(declarations['cases'], 'case_id', 'cases'))
    for case_id, case in cases.items():
        case['fixture_file'] = case_files[case_id]
    return payload['metadata'], registry, contracts, cases


def verify_contract(rule_id, contract):
    for field in ('behavior', 'page_types', 'prerequisites', 'evidence'):
        ensure(nonblank(contract.get(field)), f'{rule_id}: missing contract {field}')
    enum_list(contract.get('kinds'), {'objective', 'heuristic', 'advisory', 'conditional'},
              f'{rule_id} kinds')
    enum_list(contract.get('required_modes'), MODES, f'{rule_id} required_modes')
    enum_list(contract.get('binary_defect_statuses', []), {'warn', 'fail'},
              f'{rule_id} binary_defect_statuses', empty=True)
    gaps = contract.get('known_gaps', [])
    ensure(isinstance(gaps, list) and all(nonblank(gap) for gap in gaps),
           f'{rule_id}: invalid known gaps')
    sources = contract.get('sources', [])
    ensure(isinstance(sources, list) and (sources or nonblank(contract.get('policy'))),
           f'{rule_id}: missing both source and policy')
    if 'heuristic' in contract['kinds']:
        ensure(nonblank(contract.get('policy')), f'{rule_id}: missing heuristic policy')
    for source in sources:
        record(source, {'url', 'section', 'reviewed', 'basis'}, f'{rule_id} source')
        ensure(all(nonblank(source[key]) for key in ('url', 'section', 'basis')),
               f'{rule_id}: incomplete source')
        parsed = urlsplit(source['url'])
        ensure(parsed.scheme in ('https', 'http') and bool(parsed.netloc),
               f'{rule_id}: invalid source URL')
        ensure(source['basis'] in ('requirement', 'recommendation', 'observation'),
               f'{rule_id}: invalid source basis')
        review_date(source['reviewed'], f'{rule_id} source')
    if (review := contract.get('review')) is not None:
        record(review, {'reviewer', 'date', 'note', 'case_ids', 'content_digest'},
               f'{rule_id} contract review')
        ensure(nonblank(review['reviewer']) and nonblank(review['note']),
               f'{rule_id}: incomplete contract review')
        review_date(review['date'], f'{rule_id} contract')
        ensure(isinstance(review['content_digest'], str)
               and re.fullmatch(r'[0-9a-f]{64}', review['content_digest']),
               f'{rule_id}: invalid review content digest')
        ids = review['case_ids']
        ensure(isinstance(ids, list) and ids and all(nonblank(value) for value in ids)
               and len(set(ids)) == len(ids), f'{rule_id}: invalid reviewed case IDs')
    intents = record(contract.get('intents'), set(INTENTS), f'{rule_id} intents')
    ensure(intents.keys() == set(INTENTS), f'{rule_id}: unexpected intent')
    for intent, requirement in intents.items():
        label = f'{rule_id} {intent}'
        if isinstance(requirement, dict) and requirement.keys() == {'exemption'}:
            ensure(nonblank(requirement['exemption']), f'{label}: missing exemption rationale')
        else:
            record(requirement, {'outcomes'}, label)
            ensure(requirement.keys() == {'outcomes'}, f'{label}: expected outcomes or exemption')
            enum_list(requirement['outcomes'], STATUSES, label)


def verify_case(case_id, case, contracts):
    rule_id = case.get('rule_id')
    ensure(nonblank(rule_id) and rule_id in contracts, f'{case_id}: unknown contract {rule_id!r}')
    ensure(case_id.startswith(f'{rule_id}.'), f'{case_id}: ID must start with {rule_id}.')
    mode = case.get('mode')
    ensure(mode in MODES, f'{case_id}: invalid mode {mode!r}')
    intent = case.get('intent')
    ensure(intent in INTENTS, f'{case_id}: unknown intent {intent!r}')
    for field in ('scenario', 'prerequisites'):
        ensure(nonblank(case.get(field)), f'{case_id}: missing {field}')
    expected = record(case.get('expected'), {'status', 'advisory'}, f'{case_id} expected')
    status = expected['status']
    allowed = contracts[rule_id]['intents'][intent].get('outcomes', [])
    ensure(status in allowed, f'{case_id}: unexpected status {status!r} for intent {intent}')
    ensure(type(expected['advisory']) is bool, f'{case_id}: invalid advisory expectation')
    evidence, numeric = expected.get('evidence', {}), expected.get('numeric_evidence', {})
    ensure(isinstance(evidence, dict) and isinstance(numeric, dict) and (evidence or numeric),
           f'{case_id}: missing structured evidence assertions')
    for pointer in evidence.keys() | numeric.keys():
        ensure(pointer.startswith('/') and not re.search(r'~(?![01])', pointer),
               f'{case_id}: invalid JSON pointer {pointer!r}')
    for pointer, bounds in numeric.items():
        ensure(isinstance(bounds, dict) and bounds.keys() <= {'min', 'max'},
               f'{case_id}: invalid bounds at {pointer}')
        low, high = bounds.get('min'), bounds.get('max')
        ensure((low is not None or high is not None)
               and (low is None or type(low) in (int, float))
               and (high is None or type(high) in (int, float))
               and (low is None or high is None or low <= high),
               f'{case_id}: invalid numeric bounds at {pointer}')
    reason = expected.get('reason')
    if status == 'not-measured':
        ensure(nonblank(reason) and reason != 'unsupported',
               f'{case_id}: missing or unsupported unmeasured reason')
    else:
        ensure(reason is None, f'{case_id}: measured expectations cannot include a reason')
    if (control := case.get('control')) is not None:
        record(control, {'group', 'variant'}, f'{case_id} control')
        ensure(nonblank(control['group']) and nonblank(control['variant'])
               and control['variant'] in CONTROL_STATES,
               f'{case_id}: invalid controlled mutation')


def load_results(input_dir, metadata, cases):
    known = {'inventory.json', 'cargo.log', *(f'{mode}.json' for mode in MODES), *REPORT_NAMES}
    unexpected = sorted(file.name for file in input_dir.iterdir() if file.name not in known)
    ensure(not unexpected, f'unexpected validation artifacts: {", ".join(unexpected)}')
    all_rows = {}
    missing_modes = []
    browser_version = None
    for mode in MODES:
        path = input_dir / f'{mode}.json'
        if not path.exists():
            missing_modes.append(mode)
            continue
        report = record(read_json(path), {'metadata', 'mode', 'browser_version', 'results'}, path.name)
        ensure(report['metadata'] == metadata, f'{path.name}: mixed or stale run metadata')
        ensure(report['mode'] == mode, f'{path.name}: wrong execution mode {report["mode"]!r}')
        browser = report['browser_version']
        if mode == 'browser':
            ensure(browser is None or nonblank(browser), f'{path.name}: invalid Chromium version')
            browser_version = browser
        else:
            ensure(browser is None, f'{path.name}: non-browser mode reported a Chromium version')
        results = by_id(report['results'], 'case_id', path.name)
        required = {case_id for case_id, case in cases.items() if case['mode'] == mode}
        extras = results.keys() - required
        missing = required - results.keys()
        ensure(not extras, f'{path.name}: unexpected cases {", ".join(sorted(extras))}')
        ensure(not missing, f'{path.name}: missing result records for {", ".join(sorted(missing))}')
        for case_id, row in results.items():
            verify_result(case_id, row, cases[case_id], browser)
        all_rows.update(results)
    return all_rows, missing_modes, browser_version


def scoring_outcome(actual, contract):
    status = actual['status']
    if status not in MEASURED_SCORES:
        return None
    rule, evidence = actual['ruleId'], actual.get('details', {})
    if rule in contract['labBounds']:
        value = evidence.get('value')
        if type(value) not in (int, float) or not math.isfinite(value) or value < 0 or evidence.get('synthetic') is True:
            return None
        good, poor = contract['labBounds'][rule]
        if value <= poor:
            score = 100 - 50 * max(0, (value - good) / (poor - good))
        else:
            score = max(0, 100 - 50 * value / poor)
        return math.floor(score * 100 + 0.5) / 100

    if rule in ('a11y-color-contrast', 'a11y-touch-targets', 'a11y-link-text') or rule.startswith('a11y-axe-'):
        return {'pass': 100, 'fail': 0}.get(evidence.get('renderedEvidence'))
    if rule == 'a11y-video-captions':
        return {'pass': 100, 'fail': 0}.get(evidence.get('observedCaptionAvailability'))
    if rule == 'a11y-aria-labels':
        missing = evidence.get('unnamedAdditionalControls')
        return (0 if missing else 100) if type(missing) is int else None
    if rule == 'a11y-landmark-regions':
        count = evidence.get('landmarks', {}).get('main', {}).get('count')
        return (100 if count == 1 else 90) if type(count) is int else None
    if rule == 'content-date-agreement':
        sources = evidence.get('sources', [])
        published = next((entry['year'] for entry in sources if entry['name'] == 'schema datePublished'), None)
        dates = [entry['year'] for entry in sources if entry['name'] == 'time datetime']
        return (100 if published in dates else 90) if published is not None and dates else None
    if rule == 'content-mime-type':
        if 'header' in evidence and evidence['header'] is None:
            return 50
        return (0 if status == 'fail' else 100) if isinstance(evidence.get('mimeType'), str) else None
    if rule == 'crawl-sitemap-lastmod':
        return 90 if evidence.get('invalidDates') or evidence.get('futureDates') else 100
    if rule == 'security-csp-xss':
        return 0 if evidence.get('critical') else 100
    if rule in ('legal-cookie-consent', 'mobile-horizontal-scroll'):
        value = evidence.get('choiceControl' if rule == 'legal-cookie-consent' else 'renderedOverflow')
        return (100 if value == (rule == 'legal-cookie-consent') else 0) if type(value) is bool else None
    if rule == 'technical-404-page':
        code = evidence.get('statusCode')
        return 90 if type(code) is int and 300 <= code <= 399 else {200: 0, 404: 100, 410: 100}.get(code)
    if rule == 'perf-render-blocking':
        scripts = evidence.get('blockingScripts')
        return (90 if scripts else 100) if isinstance(scripts, list) else None
    if rule == 'links-orphan-pages' and evidence.get('inboundLinkCount') == 1:
        return 100
    if rule == 'links-whitespace-href' and status == 'warn':
        return 0 if (evidence.get('whitespaceOnlyCount') or 0) > 0 else 90
    if rule == 'images-picture-element' and status == 'warn':
        return 100
    if rule == 'htmlval-missing-charset' and isinstance(evidence.get('headerValue'), str):
        return 100
    if rule in ('redirect-http-refresh', 'redirect-meta-refresh') and type(evidence.get('delay')) in (int, float):
        return 90
    if status == 'warn':
        if rule in contract['binaryWarnings']:
            return 0
        if rule in contract['minorWarnings']:
            return 90
    return MEASURED_SCORES[status]


def verify_result(case_id, row, case, browser):
    label = f'{case_id} result'
    record(row, {'rule_id', 'outcome', 'actual', 'diagnostics', 'observation'}, label)
    ensure(row['rule_id'] == case['rule_id'], f'{label}: wrong targeted rule')
    ensure(row['outcome'] in OUTCOMES, f'{label}: invalid outcome {row["outcome"]!r}')
    diagnostics = row['diagnostics']
    ensure(isinstance(diagnostics, list) and all(nonblank(item) for item in diagnostics),
           f'{label}: invalid diagnostics')
    actual = row['actual']
    if actual is not None:
        record(actual, {'ruleId', 'status'}, label)
        ensure(actual['ruleId'] == case['rule_id'] and nonblank(actual['status'])
               and actual['status'] in STATUSES,
               f'{label}: incorrect rule or status in production result')
    if row['outcome'] == 'passed':
        expected = case['expected']
        ensure(actual is not None and not diagnostics, f'{label}: passing assertion has no clean result')
        ensure(actual.get('reason') != 'unsupported', f'{label}: unsupported cannot satisfy validation')
        role = actual.get('scoringRole')
        observation = row['observation']
        ensure(isinstance(observation, dict), f'{label}: invalid observation metadata')
        revision = observation.get('scoring_policy_revision')
        ensure(revision in (None, '11.1'), f'{label}: unknown lab scoring policy')
        revised = revision == '11.1'
        original_flag = actual.get('advisory', False)
        if revised and role == 'measured' and actual.get('details', {}).get('originalAdvisory') is True:
            original_flag = True
        ensure(actual['status'] == expected['status'] and actual.get('reason') == expected.get('reason')
               and original_flag is expected['advisory'],
               f'{label}: passing assertion disagrees with its status, reason or advisory flag')
        weight = actual.get('weight')
        if not revised and case['rule_id'].startswith(('eeat-', 'geo-')):
            ensure(expected['advisory'] and type(weight) is int and weight == 0
                   and 'score' in actual and actual['score'] is None and role == 'advisory',
                   f'{label}: E-E-A-T and GEO evidence must be advisory with zero weight and no score')
        elif role == 'measured':
            score = actual.get('score')
            wanted = (scoring_outcome(actual, read_json(OUTCOME_CONTRACT_PATH)) if revised
                      else MEASURED_SCORES.get(actual['status']))
            display = min(99, math.floor(wanted + 0.5)) if wanted is not None and wanted < 100 else wanted
            ensure(type(score) is int and score == display,
                   f'{label}: measured result has an incorrect score')
            if display is not None and wanted % 1:
                ensure(actual['details'].get('scoreExact') == wanted,
                       f'{label}: measured result has an incorrect exact score')
            ensure(type(weight) in (int, float) and weight > 0,
                   f'{label}: measured result must have positive weight')
        else:
            ensure(role in ('diagnostic', 'advisory', 'not-applicable', 'unmeasured',
                            'unknown-applicability'),
                   f'{label}: missing or invalid scoring role {role!r}')
            ensure(type(weight) is int and weight == 0 and 'score' in actual and actual['score'] is None,
                   f'{label}: result outside the score must have zero weight and no score')
        ensure(case['mode'] != 'browser' or browser, f'{label}: passing browser case has no Chromium version')
        verify_evidence(label, expected, actual, row['observation'])
    else:
        ensure(diagnostics, f'{label}: failed or skipped assertion is missing diagnostics')


def pointer_value(value, pointer):
    for token in pointer.split('/')[1:]:
        key = token.replace('~1', '/').replace('~0', '~')
        if isinstance(value, dict):
            value = value.get(key, MISSING)
        elif isinstance(value, list) and re.fullmatch(r'0|[1-9][0-9]*', key):
            index = int(key)
            value = value[index] if index < len(value) else MISSING
        else:
            return MISSING
    return value


def verify_evidence(label, expected, actual, observation):
    record(observation, {'target_url', 'entry_url', 'origin', 'loopback_alias', 'requests',
                         'report_evidence'}, label)
    origin = observation['origin']
    target = observation['target_url']
    alias = observation['loopback_alias']
    ensure(all(nonblank(observation[key]) for key in ('origin', 'entry_url', 'target_url'))
           and (alias is None or nonblank(alias)), f'{label}: invalid observation URLs')
    ensure(pointer_value(actual, '/details/pageUrl') == target, f'{label}: wrong page scope')
    substitutions = {'{{url}}': observation['entry_url'], '{{origin}}': origin}
    if alias is not None:
        port = urlsplit(origin).port
        ensure(port is not None, f'{label}: missing fixture port')
        substitutions.update({'{{loopback_alias}}': alias, '{{port}}': str(port)})
    if (www_origin := observation.get('www_origin')) is not None:
        ensure(nonblank(www_origin), f'{label}: invalid www origin')
        substitutions['{{www_origin}}'] = www_origin

    def substitute(value):
        if isinstance(value, str):
            for token, replacement in substitutions.items():
                value = value.replace(token, replacement)
        elif isinstance(value, list):
            value = [substitute(item) for item in value]
        elif isinstance(value, dict):
            value = {substitute(key): substitute(item) for key, item in value.items()}
        return value

    def check_exact(observed, value, where):
        wanted = substitute(value)
        ensure(observed is not MISSING
               and json.dumps(observed, sort_keys=True) == json.dumps(wanted, sort_keys=True),
               f'{label}: passing assertion disagrees with expected {where}')

    def check_bound(observed, bounds, where):
        low, high = bounds.get('min'), bounds.get('max')
        ensure(type(observed) in (int, float) and (low is None or observed >= low)
               and (high is None or observed <= high),
               f'{label}: passing assertion disagrees with expected {where}')

    for pointer, value in expected.get('evidence', {}).items():
        check_exact(pointer_value(actual, pointer), value, f'evidence {pointer}')
    for pointer, bounds in expected.get('numeric_evidence', {}).items():
        check_bound(pointer_value(actual, pointer), bounds, f'numeric evidence {pointer}')
    for pointer, value in expected.get('report', {}).items():
        check_exact(observation['report_evidence'].get(pointer, MISSING), value, f'report {pointer}')
    for path, bounds in expected.get('requests', {}).items():
        observed = observation['requests'].get(path, MISSING)
        ensure(type(observed) is int and observed >= 0, f'{label}: invalid request count for {path}')
        check_bound(observed, bounds, f'requests for {path}')
    if fragment := expected.get('message_contains'):
        ensure(nonblank(actual.get('message')) and substitute(fragment) in actual['message'],
               f'{label}: passing assertion disagrees with expected message')


def fraction(numerator, denominator):
    return {'numerator': numerator, 'denominator': denominator,
            'value': numerator / denominator if denominator else None}


def counts(cases):
    outcomes = Counter(case['outcome'] for case in cases)
    result = {outcome: outcomes[outcome] for outcome in OUTCOMES}
    result['executed'] = result['passed'] + result['failed']
    result['defined'] = len(cases)
    result['pass_rate'] = fraction(result['passed'], result['executed'])
    return result


def binary_case(case, statuses):
    if not statuses or case['outcome'] == 'skipped' or case.get('expected') is None:
        return None
    intent = case['intent']
    expected = case['expected']['status']
    if (case['expected']['advisory'] or expected == 'not-measured'
            or intent not in ('healthy', 'defect') or (expected in statuses) != (intent == 'defect')):
        return None
    actual = (case['actual'] or {}).get('status')
    if intent == 'defect':
        return 'true_positive' if actual in statuses else 'false_negative'
    if actual not in {'pass', 'warn', 'fail'}:
        return 'unmeasured_healthy'
    return 'false_positive' if actual in statuses else 'true_negative'


def binary_metrics(counter):
    tp, fp, tn, fn, unmeasured = (counter[key] for key in (
        'true_positive', 'false_positive', 'true_negative', 'false_negative', 'unmeasured_healthy',
    ))
    return {
        'sample_size': tp + fp + tn + fn + unmeasured,
        'expected_defect': tp + fn,
        'expected_healthy': fp + tn + unmeasured,
        'true_positive': tp,
        'false_positive': fp,
        'true_negative': tn,
        'false_negative': fn,
        'unmeasured_healthy': unmeasured,
        'precision': fraction(tp, tp + fp),
        'recall': fraction(tp, tp + fn),
    }


def summarize_rule(rule, contract, cases):
    missing = []
    failed = [case['case_id'] for case in cases if case['outcome'] == 'failed']
    known_gaps = contract.get('known_gaps', []) if contract else []
    passed = [case for case in cases if case['outcome'] == 'passed']
    if not contract:
        missing.append('independent contract')
    else:
        if not contract.get('review'):
            missing.append('independent contract and scenario review')
        modes = set(contract['required_modes'])
        if rule.get('requiresRender'):
            modes.add('browser')
        missing.extend(f'{mode} execution' for mode in sorted(modes - {case['mode'] for case in passed}))
        passed_intents = {(case['intent'], case['expected']['status']) for case in passed}
        for intent, requirement in contract['intents'].items():
            missing.extend(f'{intent} [{status}]' for status in requirement.get('outcomes', [])
                           if (intent, status) not in passed_intents)
    if not cases:
        missing.append('executable cases')
    skipped = [case['case_id'] for case in cases if case['outcome'] == 'skipped']
    outcome = 'failed' if failed or known_gaps else ('incomplete' if missing or skipped else 'validated')
    defect_statuses = contract.get('binary_defect_statuses', []) if contract and contract.get('review') else []
    binary = Counter(label for case in cases if (label := binary_case(case, defect_statuses)))
    summary = {
        'category': rule['category'],
        'status': outcome,
        'contract': contract,
        'missing_requirements': missing,
        'failing_cases': failed,
        'known_gaps': known_gaps,
        'case_counts': counts(cases),
        'cases': cases,
        'binary_defect_statuses': defect_statuses,
        'binary_metrics': binary_metrics(binary),
    }
    return summary, binary


def aggregate(input_dir):
    failure = input_dir / 'integrity-error.json'
    if failure.is_file():
        raise InvalidReport(f'Rust fixture integrity check failed: {read_json(failure)}')
    metadata, registry, contracts, cases = load_inventory(input_dir / 'inventory.json')
    actual, missing_modes, browser = load_results(input_dir, metadata, cases)
    by_rule = defaultdict(list)
    for case_id, case in sorted(cases.items()):
        row = actual.get(case_id, {'outcome': 'skipped', 'actual': None,
                                   'diagnostics': [f'{case["mode"]} result artifact is missing']})
        result = {key: row.get(key) for key in ('outcome', 'actual', 'diagnostics', 'observation')}
        by_rule[case['rule_id']].append(case | result)
    rules = {}
    totals = Counter()
    categories = defaultdict(Counter)
    binary = Counter()
    for rule_id, rule in sorted(registry.items()):
        summary, rule_binary = summarize_rule(rule, contracts.get(rule_id), by_rule[rule_id])
        rules[rule_id] = summary
        status = summary['status']
        totals[status] += 1
        categories[rule['category']][status] += 1
        binary.update(rule_binary)
    coverage = fraction(totals['validated'], len(registry))
    status = 'failed' if totals['failed'] else (
        'incomplete' if totals['incomplete'] or missing_modes else 'validated'
    )
    category_reports = {}
    for category, values in sorted(categories.items()):
        category_reports[category] = {
            'validated': values['validated'],
            'incomplete': values['incomplete'],
            'failed': values['failed'],
            'total': values.total(),
        }
    return {
        'status': status,
        'metadata': metadata,
        'runtime': metadata['runtime'] | {'chromium': browser, 'python': sys.version.split()[0]},
        'catalog': {'rules': len(registry), 'categories': len(categories)},
        'coverage': coverage,
        'rule_counts': {state: totals[state] for state in ('validated', 'incomplete', 'failed')},
        'case_counts': counts(list(case for rows in by_rule.values() for case in rows)),
        'missing_modes': missing_modes,
        'binary_metrics': binary_metrics(binary),
        'rules': rules,
        'categories': category_reports,
    }


def summary_text(report):
    rules, cases, binary = (report[key] for key in ('rule_counts', 'case_counts', 'binary_metrics'))
    lines = [
        f'Sonjoo rule validation: {report["status"]}',
        f'Commit {report["metadata"]["commit_sha"]}',
        f'Validated rules {rules["validated"]}/{report["catalog"]["rules"]} '
        f'({rules["incomplete"]} incomplete, {rules["failed"]} failed)',
        f'Cases {cases["passed"]}/{cases["executed"]} passed, '
        f'{cases["failed"]} failed, {cases["skipped"]} skipped',
        f'Binary fixture sample {binary["sample_size"]} '
        f'(TP {binary["true_positive"]}, FP {binary["false_positive"]}, '
        f'TN {binary["true_negative"]}, FN {binary["false_negative"]}, '
        f'unmeasured healthy {binary["unmeasured_healthy"]})',
    ]
    for key in ('precision', 'recall'):
        metric = binary[key]
        value = 'undefined' if metric['value'] is None else f'{metric["value"]:.1%}'
        lines.append(f'Fixture {key} {value} ({metric["numerator"]}/{metric["denominator"]})')
    if report['missing_modes']:
        lines.append('Missing mode artifacts: ' + ', '.join(report['missing_modes']))
    for category, row in report['categories'].items():
        lines.append(f'{category}: {row["validated"]}/{row["total"]} validated, '
                     f'{row["incomplete"]} incomplete, {row["failed"]} failed')
    failed_cases = [case for rule in report['rules'].values() for case in rule['cases']
                    if case['outcome'] == 'failed']
    for case in failed_cases[:20]:
        lines.append(f'{case["case_id"]}: {"; ".join(case["diagnostics"])}')
    if len(failed_cases) > 20:
        lines.append(f'{len(failed_cases) - 20} more failed cases in summary.json')
    lines.append('Metrics describe independently labeled local fixtures.')
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    command = parser.add_mutually_exclusive_group(required=True)
    command.add_argument('--input', type=Path, help='fresh lab output directory')
    command.add_argument('--review-digest', metavar='RULE_ID',
                         help='print a single rule’s content digest for independent review')
    parser.add_argument('--output', type=Path, help='summary directory (defaults to --input)')
    gates = parser.add_mutually_exclusive_group()
    gates.add_argument('--require-complete', action='store_true', help='enforce full validation (default)')
    gates.add_argument('--allow-incomplete', action='store_true', help='report incremental coverage')
    args = parser.parse_args()
    if args.review_digest is not None:
        try:
            for _, _, category in fixture_documents(FIXTURES):
                for contract in category['contracts']:
                    if contract['rule_id'] == args.review_digest:
                        cases = [case for case in category['cases'] if case['rule_id'] == args.review_digest]
                        print(review_content_digest(FIXTURES, category, contract, cases))
                        return 0
            raise InvalidReport(f'unknown rule {args.review_digest}')
        except (OSError, ValueError, KeyError, TypeError) as exc:
            parser.error(str(exc))
    output = args.output or args.input
    try:
        report = aggregate(args.input)
        summary = summary_text(report)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        report = {'status': 'invalid', 'error': str(exc)}
        summary = f'Sonjoo rule validation: invalid artifacts\n{exc}\n'
    try:
        output.mkdir(parents=True, exist_ok=True)
        (output / 'summary.json').write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n',
                                             encoding='utf-8')
        (output / 'summary.txt').write_text(summary, encoding='utf-8')
    except OSError as exc:
        print(f'Unable to write validation summary: {exc}', file=sys.stderr)
        return 1
    print(summary, end='')
    incremental = (args.allow_incomplete and report['status'] == 'incomplete'
                   and not report['missing_modes'] and report['case_counts']['skipped'] == 0
                   and not any(rule['status'] == 'incomplete' and rule['contract']
                               and rule['contract'].get('review') for rule in report['rules'].values()))
    return 0 if report['status'] == 'validated' or incremental else 1


if __name__ == '__main__':
    sys.exit(main())
