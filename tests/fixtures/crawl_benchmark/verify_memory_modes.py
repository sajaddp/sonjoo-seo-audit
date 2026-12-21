#!/usr/bin/env python3
"""Compare six memory policies on one 64-page healthy loopback capture."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import time
from urllib.parse import urlsplit

from generator import node
from runner import disk_bytes, require, wait_child, worker_env


GIB = 1 << 30
MODES = [
    # Per-run bytes, process bytes. None leaves the corresponding choice automatic.
    ('automatic', None, None),
    ('reference', None, 2 * GIB),
    ('reduced', None, GIB // 2),
    ('custom-min', 5 * GIB // 2, None),
    ('custom', 17 * GIB // 4, None),
    ('constrained-custom', 17 * GIB // 4, GIB // 2),
]


def fingerprint(value):
    encoded = json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False)
    return hashlib.sha256(encoded.encode()).hexdigest()


def verify(work, env, binary, run_limit):
    with sqlite3.connect(f'{(work / "home/audits.db").as_uri()}?mode=ro', uri=True) as db:
        require(db.execute('PRAGMA quick_check').fetchall() == [('ok',)], 'SQLite integrity')
        require(not db.execute('PRAGMA foreign_key_check').fetchall(), 'foreign keys')
        (audit_id, pages, state, config), = db.execute(
            'SELECT audit_id, pages_audited, status, config_json FROM audits')
        require(json.loads(config)['crawler'].get('memory_budget_bytes') == run_limit, 'wrong saved limit')
        require((pages, state) == (64, 'completed'), 'incomplete audit')
        count, = db.execute('SELECT count(*) FROM audit_results').fetchone()

    archive = work / 'report.json.gz'
    with archive.open('wb') as out:
        subprocess.run([binary, 'report', audit_id, '--format', 'json.gz'],
                       cwd=work, env=env, stdout=out, check=True, timeout=180)
    # This independent oracle deliberately decodes only the small fixed fixture.
    with gzip.open(archive) as stream:
        saved = json.load(stream)
    result = saved['result']
    require(result['completionState'] == 'completed' and saved['audit']['auditId'] == audit_id,
            'wrong saved audit')
    # Analyze emits a compact view. Compare every field it promises, then
    # compare the full saved envelope (including inventory and links) across modes.
    direct = json.loads((work / 'analysis.json').read_bytes())
    projected = {k: v for k, v in result.items() if k not in ('run', 'completionState')}
    projected['extras'] = {'crawlIndex': result['extras']['crawlIndex']}
    for field in ('scoringVersion', 'scoringRulesSelected'):
        projected[field] = result['run'][field]
    require(fingerprint(direct) == fingerprint(projected), 'analysis and saved report differ')

    urls = result['coverage']['pages']
    require(len(urls) == result['coverage']['measured'] == 64 and
            {urlsplit(u).path for u in urls} == {node(i) for i in range(64)}, 'wrong coverage')
    rows = [r for c in result['categoryResults'] for r in c['results']]
    pairs = {(r['ruleId'], r['details']['pageUrl']) for r in rows}
    require(len(pairs) == len(rows) == count == 64 * 402 and
            len({rule for rule, _ in pairs}) == 402 and {url for _, url in pairs} == set(urls),
            'missing or duplicated finding')
    missing = [urlsplit(r['details']['pageUrl']).path for r in rows
               if r['ruleId'] == 'core-title-present' and r['status'] == 'fail']
    require(missing == ['/category/00001'], 'seeded title defect')

    for field in ('startedAt', 'completedAt', 'auditId'):
        del saved['audit'][field]
    del result['timestamp']
    for row in rows:
        if row['ruleId'] == 'technical-404-page':
            details = row['details']
            prefix, n = re.subn(r'(/seo-audit-test-nonexistent-page-)[0-9a-f]{16}\Z', r'\1', details['testUrl'])
            require(n == 1, 'unexpected 404 probe URL')
            details['testUrl'] = prefix
    return {'sha256': fingerprint(saved), 'findings': count,
            'links': len(result['extras']['crawlIndex']['links']), 'score': result['overallScoreExact']}


def replay(binary, snapshot, work, run_limit, process_limit):
    crawls = work / '.sonjoo/crawls'
    crawls.mkdir(parents=True)
    (crawls / '2026-01-01-replay.json').write_bytes(snapshot)
    config = '[crawler]\n'
    if run_limit:
        config += f'memory_budget_bytes={run_limit}\n'
    (work / 'sonjoo.toml').write_text(config + '[external_links]\nenabled=false\n')
    env = worker_env(work)
    env.pop('SONJOO_PROCESS_MEMORY_BYTES', None)
    if process_limit:
        env['SONJOO_PROCESS_MEMORY_BYTES'] = str(process_limit)
    command = [binary, 'analyze', '--latest', '--config', 'sonjoo.toml', '--json', '--save', '--fail-under', '0']
    start = time.monotonic()
    with (work / 'analysis.json').open('wb') as out:
        with subprocess.Popen(command, cwd=work, env=env, stdout=out) as child:
            try:
                usage = wait_child(child, 300)
            except TimeoutError:
                child.kill()
                raise
            require(child.returncode == 0, f'{work.name} exited {child.returncode}')
    elapsed = time.monotonic() - start
    report = verify(work, env, binary, run_limit)
    return dict(report, runBytes=run_limit, processBytes=process_limit, analysisSeconds=elapsed,
                cpuSeconds=usage.ru_utime + usage.ru_stime, pagesPerSecond=64 / elapsed,
                analysisMaxRssBytes=usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024),
                finalDiskBytes=disk_bytes(work))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--snapshot', required=True, type=Path)
    parser.add_argument('--work', required=True, type=Path)
    args = parser.parse_args()
    binary, snapshot, work = args.binary.resolve(strict=True), args.snapshot.resolve(strict=True), args.work.resolve()
    require(snapshot.suffix == '.json' and snapshot.stat().st_size <= 2 ** 20,
            'use the 64-page healthy JSON snapshot')
    work.mkdir(parents=True)
    captured = snapshot.read_bytes()
    receipt = {'snapshotSha256': hashlib.sha256(captured).hexdigest(), 'modes': {}, 'verified': False}
    for name, run_limit, process_limit in MODES:
        metrics = replay(binary, captured, work / name, run_limit, process_limit)
        receipt['modes'][name] = metrics
        print(name, metrics, flush=True)
        require(metrics['sha256'] == receipt['modes']['automatic']['sha256'], f'{name} differs from Automatic')
    receipt['verified'] = True
    (work / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
