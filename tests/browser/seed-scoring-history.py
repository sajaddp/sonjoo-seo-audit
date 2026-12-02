#!/usr/bin/env python3
"""Install a small version 8 report in an isolated dashboard test store."""

import json
import sqlite3
import sys
from urllib.parse import urlsplit


def seed(database, target):
    audit_id = '2020-01-01-v8score'
    recorded_at = '2020-01-01T10:00:00Z'
    domain = urlsplit(target).hostname
    run = {'crawl': False, 'categories': ['eeat', 'geo'], 'scoringVersion': 8}
    old_results = [
        ('eeat', 'E-E-A-T Signals', 81, 'eeat-ymyl-detection', 'pass', 'No YMYL content detected'),
        ('geo', 'AI Search Readiness (GEO)', 55, 'geo-semantic-html', 'fail', 'Only one semantic element found'),
    ]
    categories = [
        {
            'categoryId': category, 'categoryName': name, 'score': score,
            'passCount': int(status == 'pass'), 'failCount': int(status == 'fail'), 'warnCount': 0,
            'results': [{'ruleId': rule, 'status': status, 'message': message, 'weight': 1,
                         'score': 100 if status == 'pass' else 0, 'details': {'pageUrl': target}}],
        }
        for category, name, score, rule, status, message in old_results
    ]
    report = {
        'url': target, 'timestamp': recorded_at, 'overallScore': 71, 'crawledPages': 1,
        'completionState': 'completed', 'run': run, 'categoryResults': categories,
    }

    with sqlite3.connect(database) as db:
        db.execute('INSERT INTO native_audits(audit_id,domain,source,result) VALUES (?,?,?,?)',
                   (audit_id, domain, 'cli', json.dumps(report)))
        db.execute('''INSERT INTO audits(audit_id,domain,start_url,overall_score,pages_audited,passed_count,failed_count,
                      started_at,completed_at,status,source,engine_version,run_json)
                      VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)''',
                   (audit_id, domain, target, 71, 1, 1, 1, recorded_at, recorded_at,
                    'completed', 'cli', 'rust-1.2.0', json.dumps(run)))
    return audit_id


if __name__ == '__main__':
    print(seed(*sys.argv[1:]))
