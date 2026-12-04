#!/usr/bin/env python3
"""Check whether response order changes the released CLI's click-depth result."""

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


def run_case(binary, output, slow):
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
            env = {key: value for key, value in os.environ.items() if not key.lower().endswith('_proxy')}
            env['SONJOO_HOME'] = str((output / 'home').resolve())
            with (output / 'audit.json').open('wb') as stdout, (output / 'stderr.log').open('wb') as stderr:
                subprocess.run(argv, env=env, cwd=output, stdout=stdout, stderr=stderr, timeout=20, check=True)
        finally:
            listener.shutdown()
            thread.join(timeout=3)
    audit = json.loads((output / 'audit.json').read_text())
    assert audit['completionState'] == 'completed' and audit['crawledPages'] == len(GRAPH), audit['coverage']
    expected_paths = sorted(origin + path for path in GRAPH)
    assert sorted(audit['coverage']['pages']) == expected_paths
    rows = [row for category in audit['categoryResults'] for row in category['results']
            if row['ruleId'] == 'links-depth' and row['details']['pageUrl'] == origin + '/target']
    target, = rows
    receipt = {'command': argv, 'slowResponse': slow, 'delaySeconds': 0.35, 'graph': GRAPH,
               'fixtureRequests': requests, 'target': target, 'scoringVersion': audit['run']['scoringVersion']}
    (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    healthy = Counter(path for path, code, _ in requests if path in GRAPH and code == 200)
    assert healthy.keys() == GRAPH.keys() and all(code == 200 for path, code, _ in requests if path in GRAPH), requests
    return (target['details']['depth'], target['status']), healthy


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    cases = {slow: run_case(args.binary.resolve(), args.output / slow[1:], slow)
             for slow in ('/long-1', '/short-1')}
    print(json.dumps(cases, indent=2))
    assert cases['/long-1'][1] == cases['/short-1'][1], cases
    assert {slow: case[0] for slow, case in cases.items()} == {'/long-1': (4, 'warn'), '/short-1': (6, 'fail')}, cases


if __name__ == '__main__':
    main()
