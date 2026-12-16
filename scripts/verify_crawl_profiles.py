"""Loopback-only CLI checks for scoped HTTP, Chromium and local robots policies."""
import json
import os
import socket
import socketserver
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


BINARY = Path(os.environ.get('SONJOO_BIN', 'target/debug/sonjoo')).resolve()


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.requests.append((self.path, self.headers))
        if self.path == '/redirect':
            self.send_response(302)
            self.send_header('Location', self.server.origin + '/outside')
            self.end_headers()
            return
        robots = self.path == '/robots.txt'
        self.send_response(200)
        self.send_header('Content-type', 'text/plain' if robots else 'text/html')
        self.end_headers()
        self.wfile.write(b'User-agent: *\nDisallow: /hidden' if robots else b'''<!doctype html>
            <title>Demo</title><div style="height:3000px">
            <h1 onmouseover="this.textContent='shown';fetch('/effect')">init</h1></div>
            <a href="/hidden">Hidden</a><a href="/visible">Visible</a>''')


class Socks(socketserver.StreamRequestHandler):
    """Terminate a SOCKS5 handshake and serve only the test site, never relay."""
    def handle(self):
        self.connection.settimeout(5)
        read = self.rfile.read
        write = self.wfile.write
        assert read(1) == b'\x05' and 2 in read(read(1)[0])
        write(b'\x05\x02')
        assert read(1) == b'\x01'
        assert read(read(1)[0]) == b'fixture'
        assert read(read(1)[0]) == b'local-password'
        write(b'\x01\x00')
        assert read(4) == b'\x05\x01\x00\x01'
        assert read(4) == socket.inet_aton('127.0.0.1')
        assert int.from_bytes(read(2), 'big') == self.server.target_port
        write(b'\x05\x00\x00\x01\x7f\x00\x00\x01\x00\x00')
        Site(self.connection, self.client_address, self.server)


def audit(target, settings, *flags, profile=None, failure=None):
    with tempfile.TemporaryDirectory() as home:
        config = Path(home) / 'sonjoo.toml'
        config.write_text('[rules]\nenable=["core-title-present"]\n[external_links]\nenabled=false\n' + settings)
        env = dict(os.environ, SONJOO_HOME=home, SONJOO_NETWORK_PROFILE=json.dumps(profile))
        run = subprocess.run([BINARY, 'audit', target,
                              '--no-save', '--format', 'json', '--config', config, *flags],
                             env=env, capture_output=True, timeout=60)
        for secret in [b'local-password', b'fixture-cookie', b'fixture-bearer']:
            assert secret not in run.stdout + run.stderr
        if failure:
            assert run.returncode == 2 and failure in run.stdout + run.stderr
            return
        assert run.returncode in (0, 1), run.stderr
        return json.loads(run.stdout)


def check_replay(site, origin, policy):
    with tempfile.TemporaryDirectory() as home:
        config = Path(home) / 'sonjoo.toml'
        config.write_text('[crawler]\nnetwork_profile="review"\n' + policy)
        profile = dict(name='review', origin=origin, headers={'Cookie': 'sid=fixture-cookie'})
        env = dict(os.environ, SONJOO_HOME=home, SONJOO_NETWORK_PROFILE=json.dumps(profile))
        subprocess.run([BINARY, 'crawl', origin, '--max-pages', '2', '--no-render'],
                       cwd=home, env=env, check=True, capture_output=True, timeout=60)
        assert not any(b'fixture-cookie' in path.read_bytes() for path in Path(home).rglob('*') if path.is_file())
        del env['SONJOO_NETWORK_PROFILE']
        config.write_text('[rules]\nenable=["core-title-present","links-broken-internal"]\n')
        site.requests.clear()
        report = subprocess.run([BINARY, 'analyze', '--latest', '--no-save', '--json'],
                                cwd=home, env=env, capture_output=True, timeout=60)
        assert report.returncode in (0, 1) and not site.requests
        run = json.loads(report.stdout)['run']
        assert run['networkProfile']['authenticated'] and run['robotsSimulation']
        assert 'Offline' in run['evidenceScope']


def main():
    with ThreadingHTTPServer(('127.0.0.1', 0), Site) as site, \
            socketserver.ThreadingTCPServer(('127.0.0.1', 0), Socks) as proxy:
        origin = f'http://127.0.0.1:{site.server_port}'
        proxy.target_port = site.server_port
        for server in (site, proxy):
            server.requests = []
            server.origin = origin
            threading.Thread(target=server.serve_forever, daemon=True).start()
        profile = dict(name='demo', origin=origin,
                       proxy=f'socks5://fixture:local-password@127.0.0.1:{proxy.server_address[1]}',
                       headers={'Authorization': 'Bearer fixture-bearer',
                                'Cookie': 'sid=fixture-cookie', 'Accept-Language': 'fa'})
        settings = '[crawler]\nnetwork_profile="demo"\n'
        result = audit(origin, settings + '''
[crawler.rendering]
authorize_interactions=true
interactions=[{scroll=120},{mouseover="h1"}]
[[custom.extract]]
source="rendered"
method="javascript"
expression="return html.includes('>shown<') ? 'pass' : 'fail'"
name="check"
''', '--render', profile=profile)
        assert result['page']['customExtraction'][0]['values'] == ['pass']
        assert result['run']['networkProfile']['route'] == 'socks5'
        assert result['run']['renderingProfile']['comparableLabMetrics'] is False
        assert sum(path == '/' for path, _ in proxy.requests) >= 2
        for path, headers in proxy.requests:
            assert path != '/effect' and 'Proxy-Authorization' not in headers
            assert all(headers[key] == value for key, value in profile['headers'].items())
        proxy.origin = f'http://127.0.0.1:{proxy.server_address[1]}'
        audit(origin + '/redirect', settings, profile=profile, failure=b'cross-origin')
        proxy.shutdown()
        proxy.server_close()
        audit(origin, settings, profile=profile, failure=b'SOCKS5')
        assert not site.requests, 'Direct connection bypassed the proxy'
        policy = f'''[crawler.robots_simulation]
origin="{origin}"
authorized=true
text="""User-agent: *
Disallow: /visible
Allow: /hidden
"""
'''
        result = audit(origin, policy, '--crawl', '--max-pages', '4', '--no-render')
        comparison = result['extras']['crawl']['robotsSimulation']
        assert comparison['newlyAllowed'] == comparison['newlyBlocked'] == 1
        visited = [path for path, _ in site.requests]
        assert '/hidden' in visited and '/visible' not in visited
        check_replay(site, origin, policy)
        print('Scoped proxy, credentials, isolated script, browser actions and robots comparison verified.')


if __name__ == '__main__':
    main()
