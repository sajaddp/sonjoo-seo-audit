#!/usr/bin/env python3
"""Verify that CLI click depth does not depend on response completion order."""

import argparse
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import threading
import time

GRAPH = {
    '/': ['/short-1', '/long-1'],
    '/short-1': ['/short-2'],
    '/short-2': ['/short-3'],
    '/short-3': ['/target'],
    '/long-1': ['/long-2'],
    '/long-2': ['/long-3'],
    '/long-3': ['/long-4'],
    '/long-4': ['/long-5'],
    '/long-5': ['/target'],
    '/target': [],
}
CONFIG = '''[crawler]
max_pages = 10
concurrency = 4
per_host_concurrency = 4
delay_ms = 0
per_host_delay_ms = 0
timeout_ms = 5000
[external_links]
enabled = false
[rules]
enable = ["links-depth"]
'''


def run_case(binary, output, slow, cap=None, check_resume=False):
    output.mkdir()
    requests = []
    started = time.monotonic()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if self.path == slow:
                time.sleep(0.35)
            if self.path in GRAPH:
                links = ''.join(f'<a href="{item}">{item}</a>' for item in GRAPH[self.path])
                content = f'<!doctype html><html lang="en"><title>{self.path}</title><body>{links}</body></html>'
                status, mime = 200, 'text/html'
            elif self.path == '/robots.txt':
                content, status, mime = 'User-agent: *\nAllow: /\n', 200, 'text/plain'
            else:
                content, status, mime = 'No fixture resource', 404, 'text/plain'
            data = content.encode()
            self.send_response(status)
            self.send_header('Content-Type', mime)
            self.send_header('Content-Length', str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            requests.append((self.path, status, time.monotonic() - started))

    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as listener:
        origin = f'http://127.0.0.1:{listener.server_port}'
        thread = threading.Thread(target=listener.serve_forever, daemon=True)
        thread.start()
        try:
            config = output / 'config.toml'
            config.write_text(CONFIG)
            argv = [str(binary), 'audit', origin + '/', '--crawl', '--no-save', '--format', 'json',
                    '--fail-under', '0', '--config', str(config.resolve())]
            if cap is not None:
                argv.extend(['--max-depth', str(cap)])
            env = {key: value for key, value in os.environ.items() if not key.lower().endswith('_proxy')}
            env['SONJOO_HOME'] = str((output / 'home').resolve())
            with (output / 'audit.json').open('wb') as stdout, (output / 'stderr.log').open('wb') as stderr:
                subprocess.run(argv, env=env, cwd=output, stdout=stdout, stderr=stderr, timeout=20, check=True)
            audit_requests = requests.copy()
            if check_resume:
                verify_resume(binary, output, origin, env, requests)
        finally:
            listener.shutdown()
            thread.join(timeout=3)
    audit = json.loads((output / 'audit.json').read_text())
    paths = set(GRAPH) if cap is None else set(GRAPH) - {'/long-5'}
    assert audit['completionState'] == 'completed' and audit['crawledPages'] == len(paths), audit['coverage']
    expected_paths = sorted(origin + path for path in paths)
    assert sorted(audit['coverage']['pages']) == expected_paths
    rows = [row for category in audit['categoryResults'] for row in category['results']
            if row['ruleId'] == 'links-depth' and row['details']['pageUrl'] == origin + '/target']
    target, = rows
    inventory = {row['url']: row for row in audit['extras']['crawlIndex']['rows']}
    target_inventory = inventory[origin + '/target']
    assert target_inventory['linkDistance'] == target['details']['depth'] == 4, target_inventory
    if cap is not None:
        assert audit['run']['maxDepth'] == cap
        assert target_inventory['crawlDepth'] == cap, target_inventory
        assert audit['coverage']['discovery']['depthLimited'] == 1, audit['coverage']
        assert inventory[origin + '/long-5']['measurement'] == 'depth-limit'
    receipt = {'command': argv, 'slowResponse': slow, 'delaySeconds': 0.35, 'graph': GRAPH,
               'fixtureRequests': audit_requests, 'target': target, 'scoringVersion': audit['run']['scoringVersion']}
    (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    healthy = Counter(path for path, code, _ in audit_requests if path in GRAPH and code == 200)
    assert healthy.keys() == paths and all(code == 200 for path, code, _ in audit_requests if path in GRAPH), audit_requests
    return (target['details']['depth'], target['status']), healthy


def verify_resume(binary, output, origin, env, requests):
    (output / 'sonjoo.toml').write_text(CONFIG)

    def cli(*args):
        return subprocess.run([str(binary), *args], env=env, cwd=output, check=True,
                              capture_output=True, timeout=20).stdout

    cli('crawl', origin + '/', '--max-pages', '3', '--max-depth', '4')
    snapshot, = (output / '.sonjoo' / 'crawls').glob('*.json')
    partial = json.loads(snapshot.read_text())
    assert partial['maxDepth'] == 4 and len(partial['pages']) == 3, partial['stats']
    first = len(requests)
    completed = {page['url'].removeprefix(origin) for page in partial['pages']}

    cli('crawl', '--resume', snapshot.stem, '--max-pages', '10')
    resumed = json.loads(snapshot.read_text())
    assert resumed['maxDepth'] == 4
    assert {page['url'].removeprefix(origin) for page in resumed['pages']} == set(GRAPH) - {'/long-5'}
    assert not any(path in completed for path, _, _ in requests[first:]), requests[first:]

    supplied = output / 'analysis.toml'
    supplied.write_text(CONFIG.replace('max_pages = 10', 'max_pages = 10\nmax_depth = 1'))
    report = json.loads(cli('analyze', '--latest', '--json', '--config', str(supplied),
                            '--no-save', '--fail-under', '0'))
    assert report['extras']['crawlIndex']['scope']['maxDepth'] == 4
    assert report['coverage']['discovery']['depthLimited'] == 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    for cap in (None, 4):
        cases = {slow: run_case(args.binary.resolve(), args.output / f'{cap}-{slow[1:]}', slow, cap,
                                check_resume=cap == 4 and slow == '/short-1')
                 for slow in ('/long-1', '/short-1')}
        print(json.dumps({'maxDepth': cap, 'cases': cases}, indent=2))
        assert cases['/long-1'][1] == cases['/short-1'][1], cases
        assert {case[0] for case in cases.values()} == {(4, 'warn')}, cases


if __name__ == '__main__':
    main()
