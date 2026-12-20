#!/usr/bin/env python3
"""Install deterministic architecture fixtures in an isolated dashboard test store."""

import gzip
import json
import sqlite3
import sys
from urllib.parse import urlsplit


def seed(database, origin):
    audit_id = '2026-01-01-archscale'
    recorded_at = '2026-01-01T10:00:00Z'
    count = 10_000
    fanout = 500
    urls = [f'{origin}/scale-{index % 8}/page-{index:05d}' for index in range(count)]
    rows = [
        {
            'url': url, 'title': 'Scale final marker' if index == count - 1 else f'Page {index}',
            'status': 200, 'finalStatus': 200, 'indexability': 'indexable',
            'measurement': 'measured', 'depth': 0 if index == 0 else (1 if index <= fanout else 2 + index % 8),
            'inlinkCount': 2 if 1 < index <= fanout else 1,
            'internalOutlinkCount': fanout if index == 0 else 1,
            'sources': ['entry' if index == 0 else 'link'], 'orphanCandidate': False,
        }
        for index, url in enumerate(urls)
    ]
    edges = [
        {'sourceUrl': url, 'targetUrl': urls[(index + 1) % count], 'linkType': 'follow'}
        for index, url in enumerate(urls)
    ]
    edges += [
        {'sourceUrl': urls[0], 'targetUrl': urls[index], 'linkType': 'follow'}
        for index in range(2, fanout + 1)
    ]
    scope = {'entry': urls[0], 'mode': 'linked', 'seeds': []}
    coverage = {'attempted': count, 'measured': count, 'notFetched': 0}
    run = {'crawl': True, 'maxPages': count}
    inventory = {'scope': scope, 'coverage': coverage, 'rows': rows, 'links': edges}
    extras = {'crawlIndex': inventory, 'linkScores': {url: 50 for url in urls}}
    report = {
        'url': urls[0], 'timestamp': recorded_at, 'overallScore': 95, 'crawledPages': count,
        'categoryResults': [], 'completionState': 'completed', 'run': run, 'coverage': coverage,
        'extras': extras,
    }
    compact = {'run': run, 'coverage': coverage, 'extras': extras}
    payload = gzip.compress(json.dumps(report, separators=(',', ':')).encode())
    domain = urlsplit(origin).hostname
    legacy_id = '2026-01-01-archlegacy'
    legacy_coverage = {'attempted': 1, 'measured': 1, 'notFetched': 0}
    legacy = {**report, 'crawledPages': 1, 'coverage': legacy_coverage, 'extras': {'crawlIndex': {
        'scope': scope, 'coverage': legacy_coverage, 'rows': [rows[0]],
    }}}

    def insert(db, key, header, pages):
        db.execute('INSERT INTO native_audits(audit_id,domain,source,result) VALUES (?,?,?,?)',
                   (key, domain, 'cli', json.dumps(header)))
        db.execute('''INSERT INTO audits(audit_id,domain,start_url,overall_score,pages_audited,
                      completed_at,status,source,run_json) VALUES (?,?,?,?,?,?,?,?,?)''',
                   (key, domain, urls[0], 95, pages, recorded_at, 'completed', 'cli', json.dumps(run)))

    with sqlite3.connect(database) as db:
        insert(db, audit_id, compact, count)
        db.execute('INSERT INTO native_audit_archives(audit_id,bytes) VALUES (?,?)', (audit_id, len(payload)))
        size = 1024 * 1024
        for ordinal, start in enumerate(range(0, len(payload), size)):
            db.execute('INSERT INTO native_audit_chunks(audit_id,ordinal,data) VALUES (?,?,?)',
                       (audit_id, ordinal, payload[start:start + size]))
        insert(db, legacy_id, legacy, 1)
    return {'auditId': audit_id, 'legacyId': legacy_id, 'entry': urls[0], 'last': urls[-1],
            'count': count, 'fanout': fanout}


if __name__ == '__main__':
    print(json.dumps(seed(*sys.argv[1:])))
