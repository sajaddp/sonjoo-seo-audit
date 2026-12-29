#!/usr/bin/env python3
"""Run the stock HTTP fixture against the production CLI and verify exact coverage."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import threading
from urllib.parse import urlsplit

import ijson


def findings(path, prefix=''):
    digest = hashlib.sha256()
    count = 0
    rules = set()
    missing_title = False
    entry_title = False
    not_measured = 0
    near = {'measuredPages': 0, 'unmeasuredPages': 0}
    with gzip.open(path, 'rb') as stream:
        for row in ijson.items(stream, prefix + 'categoryResults.item.results.item', use_float=True):
            count += 1
            rule = row['ruleId']
            rules.add(rule)
            not_measured += row['status'] == 'not-measured'
            if rule == 'content-duplicate-near':
                measured = row['status'] in {'pass', 'warn', 'fail'}
                near['measuredPages' if measured else 'unmeasuredPages'] += 1
                details = row.get('details') or {}
                for key in ('evaluatedPairs', 'complete', 'unevaluatedPairsAtLeast', 'unretainedMatches'):
                    if key in details:
                        assert near.setdefault(key, details[key]) == details[key]
            if rule == 'core-title-present':
                page = urlsplit(row.get('pageUrl') or row.get('details', {}).get('pageUrl', '')).path
                entry_title |= page == '/' and row['status'] == 'pass'
                missing_title |= page == '/category/00001' and row['status'] in {'fail', 'warn'}
            digest.update(json.dumps(row, sort_keys=True, ensure_ascii=False).encode())
            digest.update(b'\n')
    return {'rows': count, 'rules': len(rules), 'sha256': digest.hexdigest(), 'seededTitleFinding': missing_title,
            'entryTitlePresent': entry_title, 'notMeasuredRows': not_measured, 'nearDuplicates': near}


def values(path, prefix):
    with gzip.open(path, 'rb') as stream:
        return list(ijson.items(stream, prefix, use_float=True))


def report_digest(path, wrapped=False):
    digest = hashlib.sha256()
    with gzip.open(path, 'rb') as stream:
        for prefix, event, value in ijson.parse(stream, use_float=True):
            if wrapped and prefix != 'result' and not prefix.startswith('result.'):
                continue
            key = prefix.removeprefix('result').removeprefix('.') if wrapped else prefix
            digest.update(repr((key, event, value)).encode())
            digest.update(b'\n')
    return digest.hexdigest()


def run(args):
    sys.path.insert(0, str(args.repo / 'tests/fixtures/crawl_benchmark'))
    from generator import Fixture, Site, node
    from runner import observed_process, worker_env

    site = Site('rendered' if args.mode == 'render' else 'healthy', args.pages)
    expected = {node(i) for i in range(args.pages)}
    args.work.mkdir(parents=True, exist_ok=False)
    config = args.work / 'sonjoo.toml'
    crawler_config = '[crawler]\nconcurrency=20\nper_host_concurrency=5\ndelay_ms=0\nper_host_delay_ms=0\n'
    if args.worker_budget_bytes is not None:
        crawler_config += f'memory_budget_bytes={args.worker_budget_bytes}\n'
    config.write_text(crawler_config + '[external_links]\nenabled=false\n')
    env = worker_env(args.work)
    with Fixture(site) as fixture:
        thread = threading.Thread(target=fixture.serve_forever, daemon=True)
        thread.start()
        base = [str(args.binary), 'crawl' if args.mode == 'collection' else 'audit', fixture.origin + '/']
        base.extend(['--max-pages', str(args.pages), '--no-discover-sitemaps'])
        if args.mode != 'render':
            base.append('--no-render')
        if args.mode == 'collection':
            base.extend(['--output', str(args.work)])
        else:
            base.extend(['--crawl', '--save', '--format', 'json.gz', '--output', 'audit.json.gz',
                         '--config', str(config), '--fail-under', '0'])
            if args.mode == 'render':
                base.extend(['--categories', 'js'])
        try:
            budget = {'seconds': args.timeout_seconds, 'rssMiB': 8192, 'diskMiB': args.disk_mib}
            metrics = observed_process(base, args.work, budget,
                                       args.work / 'process.log', env=env)
        finally:
            fixture.shutdown()
            thread.join()
        receipt = {'pages': args.pages, 'mode': args.mode, 'measurements': metrics,
                   'pagesPerSecond': args.pages / metrics['wallSeconds'], 'command': base,
                   'requests': sum(fixture.counts.values()), 'verified': False}
    output = args.work / 'receipt.json'
    output.write_text(json.dumps(receipt, indent=2) + '\n')
    verify(args, receipt, expected, output)


def verify(args, receipt, expected, output):
    from runner import worker_env
    receipt['verified'] = False
    metrics = receipt['measurements']
    env = worker_env(args.work)
    assert metrics['exitCode'] == 0 and metrics['limitReason'] is None, receipt
    if args.mode == 'collection':
        journal, = (args.work / '.sonjoo/crawls').glob('*.sqlite')
        with sqlite3.connect(f'file:{journal}?mode=ro', uri=True) as db:
            count, = db.execute('select count(*) from completed where page is not null').fetchone()
            urls = {urlsplit(row[0]).path for row in db.execute('select url from completed where page is not null')}
            assert count == len(urls) == args.pages and urls == expected
            assert db.execute('pragma quick_check').fetchone() == ('ok',)
        receipt['journalBytes'] = journal.stat().st_size
    else:
        report = args.work / 'audit.json.gz'
        pages = values(report, 'coverage.pages.item')
        assert len(pages) == args.pages and {urlsplit(url).path for url in pages} == expected
        assert values(report, 'coverage.measured') == [args.pages]
        assert values(report, 'completionState') == ['completed']
        receipt['exportBytes'] = report.stat().st_size
        database = args.work / 'home/audits.db'
        with sqlite3.connect(f'file:{database}?mode=ro', uri=True) as db:
            audit_id, count, status = db.execute('select audit_id, pages_audited, status from audits').fetchone()
            assert count == args.pages and status == 'completed', (count, status)
            assert db.execute('pragma quick_check').fetchone() == ('ok',)
            stored_rows, = db.execute('select count(*) from audit_results').fetchone()
        receipt['sqliteBytes'] = database.stat().st_size
        archive = args.work / 'saved.json.gz'
        with archive.open('wb') as stream:
            subprocess.run([str(args.binary), 'report', audit_id, '--format', 'json.gz'], cwd=args.work, env=env,
                           check=True, stdout=stream)
        result = findings(report)
        assert result == findings(archive, 'result.')
        payload_digest = report_digest(report)
        assert payload_digest == report_digest(archive, wrapped=True)
        assert result['rows'] == stored_rows > 0
        if args.mode != 'render':
            assert result['entryTitlePresent']
            assert result['seededTitleFinding'] == (args.pages > 1)
        else:
            render = values(report, 'coverage.discovery.javascript')
            assert render and render[0]['pagesRendered'] == args.pages, render
        receipt['findings'] = result
        if args.mode == 'audit' and args.pages == 50_000:
            output.write_text(json.dumps(receipt, indent=2) + '\n')
            near = result['nearDuplicates']
            assert near['measuredPages'] == args.pages and near['unmeasuredPages'] == 0, near
            assert near.get('complete') is True and near.get('evaluatedPairs', 0) > 5_000_000, near
        receipt['reportEventSha256'] = payload_digest
    receipt['verified'] = True
    output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(output.read_text(), flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repo', default=Path(__file__).resolve().parents[3], type=Path)
    p.add_argument('--binary', required=True, type=Path)
    p.add_argument('--work', required=True, type=Path)
    p.add_argument('--pages', required=True, type=int)
    p.add_argument('--mode', choices=['audit', 'collection', 'render'], default='audit')
    p.add_argument('--worker-budget-bytes', type=int)
    p.add_argument('--disk-mib', type=int, default=10000, help='Workspace disk limit in MiB (default: 10000)')
    p.add_argument('--timeout-seconds', type=int, default=1500, help='CLI time limit in seconds (default: 1500)')
    p.add_argument('--verify-only', action='store_true')
    args = p.parse_args()
    args.repo = args.repo.resolve(strict=True)
    args.binary = args.binary.resolve(strict=True)
    args.work = args.work.resolve()
    if not 1 <= args.pages <= sys.maxsize:
        p.error('Page count must be positive and fit a Python collection size.')
    if args.disk_mib < 1 or args.timeout_seconds < 1:
        p.error('Disk and time limits must be positive.')
    if args.verify_only:
        sys.path.insert(0, str(args.repo / 'tests/fixtures/crawl_benchmark'))
        from generator import node
        output = args.work / 'receipt.json'
        verify(args, json.loads(output.read_text()), {node(i) for i in range(args.pages)}, output)
    else:
        run(args)
