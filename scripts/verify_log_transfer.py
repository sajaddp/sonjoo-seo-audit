#!/usr/bin/env python3
"""Exercise log project transfers over loopback in an isolated dashboard."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import tempfile
import time
import urllib.error
import urllib.request


@contextmanager
def dashboard(binary, home):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    base = f'http://127.0.0.1:{port}'
    proc = subprocess.Popen([binary, 'serve', '--port', str(port), '--no-open'],
                            env=dict(os.environ, SONJOO_HOME=str(home), BROWSER='none'))
    try:
        for _ in range(200):
            assert proc.poll() is None
            try:
                with urllib.request.urlopen(base, timeout=1):
                    break
            except OSError:
                time.sleep(.05)
        token = json.loads((home / 'serve.json').read_text())['token']
        headers = {'X-Sonjoo-Token': token, 'Content-Type': 'application/json', 'Origin': base}

        def request(action, project='shop', failure=False, cancel=False, **kwargs):
            body = dict(action=action, **kwargs)
            if action != 'list':
                body['project'] = project
            end = time.monotonic() + 60
            while True:
                assert time.monotonic() < end, (action, project)
                req = urllib.request.Request(base + '/api/logs', data=json.dumps(body).encode(), headers=headers)
                try:
                    with urllib.request.urlopen(req, timeout=30) as resp:
                        result = json.load(resp)
                except urllib.error.HTTPError as error:
                    data = json.load(error)
                    assert failure and error.code == 400, (action, project, error.code, data)
                    return data['error']['message']
                if result.get('state') != 'running':
                    assert not failure, (action, project, str(result)[:300])
                    return result
                if not cancel:
                    time.sleep(.02)
                body = dict(project=project, action='cancel' if cancel else 'status')
                cancel = False

        yield request, token
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def verify(req, home, token):
    inbox = home / 'log-input'
    inbox.mkdir()
    def event(time, path, status):
        return json.dumps(dict(time=time, host='shop.test', target=path, ip='10.1.1.1',
                               forwarded='8.8.8.8', agent='Googlebot', status=status, bytes=125, micros=25)) + '\n'

    first = event('2026-11-01T01:30:00.123456-04:00', '/one?q=SENSITIVE_QUERY', 200)
    middle = event('2026-11-01T01:30:00.234567-05:00', '/two', 404)
    last = event('2026-11-01T02:05:00.345678-05:00', '/three', 302)
    (inbox / 'a.log').write_text(first + middle)
    (inbox / 'b.log').write_text(middle + last)
    (inbox / 'pages.txt').write_text('https://shop.test/two\nhttps://shop.test/missing\n')
    (inbox / 'titles.csv').write_text('url,title\nhttps://shop.test/two,ÉCOLE\nhttps://shop.test/three,Title\n', encoding='utf-8')
    data = req('import', files=['a.log', 'b.log'], options={'trustedProxies': ['10.0.0.0/8'], 'ignoreQueryKeys': ['q']})
    assert data['events'] == 4 and data['sources'] == 2, data
    assert req('overlap', source=2, confirm=True, exclude=True)['counting']['adjusted'] == 3
    for name, file in [('urls','pages.txt'), ('titles','titles.csv')]:
        req('dataset', dataset=dict(name=name, file=file, date='2026-12-01', csv=file.endswith('.csv')))
    prefs = dict(zone='America/New_York', charts=['bytes','duration'])
    assert req('preferences', preferences=prefs)['preferences'] == prefs

    def snapshot(name):
        stats = req('status', name)
        stats.pop('storageBytes')
        activity = req('crawlers', name, query=dict(group='event', reveal=True, series='hour'))
        coverage = req('coverage', name, coverage=dict(dataset='urls', compare='titles', reveal=True))
        assert stats['preferences'] == prefs and len(stats['datasets']) == 2
        assert [event['offset'] for event in activity['rows']] == ['-04:00', '-05:00', '-05:00']
        assert len(activity['series']['buckets']) == 3
        assert activity['matched'] == 3 and coverage['matched'] == 4
        for result in (activity, coverage):
            assert result['provenance'].pop('project') == name
            result['provenance'].pop('generatedAt')
            result.get('verification', {}).pop('checkedAt', None)
        return stats, activity, coverage

    original = snapshot('shop')
    print('Initial HTTP fixture and evidence OK', flush=True)
    file = inbox / 'shop.sonjoo'
    files = [file.name]
    req('backup', files=files, failure=True)
    req('backup', files=['../shop.sonjoo'], confirm=True, failure=True)
    assert req('backup', files=files, confirm=True)['state'] == 'backedUp'
    saved = file.read_bytes()
    assert token.encode() not in saved and b'SENSITIVE_QUERY' not in saved
    req('backup', files=files, confirm=True, failure=True)
    assert file.read_bytes() == saved
    preview = req('restorePreview', 'new', files=files)
    assert preview['version'] == 1 and preview['project'] == 'shop'
    assert preview['size'] == len(saved) and not preview['conflict']
    assert req('restorePreview', 'shop', files=files)['conflict']
    options = dict(files=files, checksum=preview['checksum'], confirm=True)
    req('restore', 'shop', failure=True, **options)
    req('restore', 'new', failure=True, **dict(options, confirm=False))
    req('restore', 'new', failure=True, **dict(options, checksum='0' * 64))
    assert req('list')['projects'] == ['shop']
    # Original inputs are unavailable on a fresh machine.
    for path in inbox.iterdir():
        if path != file:
            path.unlink()
    assert req('restore', 'new', **options)['state'] == 'restored'
    assert snapshot('new') == original
    req('restore', 'new', failure=True, **options)
    assert snapshot('new') == snapshot('shop') == original
    print('Project/coverage/activity/timestamps round-trip and conflicts OK', flush=True)
    for damaged in (saved[:-1], saved + b'extra', saved[:len(saved)//2] + b'!' + saved[len(saved)//2+1:], b'UnknownVersion'):
        file.write_bytes(damaged)
        req('restore', 'broken', failure=True, **options)
        assert req('list')['projects'] == ['new','shop']
    req('restorePreview', 'broken', failure=True, files=files)
    # Incompatible version and unexpected entries must fail even with a valid digest.
    payload = saved.split(b'\n', 1)[1]
    incompatible = payload.replace(b'SONJOO-LOG 1 ', b'SONJOO-LOG 2 ', 1)
    assert incompatible != payload
    file.write_bytes(hashlib.sha256(incompatible).hexdigest().encode() + b'\n' + incompatible)
    req('restorePreview', 'broken', failure=True, files=files)
    before, events = payload.split(b'\nevents\n', 1)
    # The first timestamp occurs in both source metadata and an event.
    first_us = b'1793511000123456'
    invalid_us = b'9000000000000000000'
    for malformed in (
        payload.replace(b'\nevents\n', b'\n../events\n', 1),
        payload.replace(b'duration', b'invalid-chart', 1),
        payload.replace(b'\ndatasets\n', b'\ndatasets\n' + b'["' + b'x' * 8193 + b'","large"]\n', 1),
        before + b'\nevents\n' + events.replace(first_us, invalid_us, 1),
        before.replace(first_us, invalid_us, 1) + b'\nevents\n' + events,
    ):
        assert malformed != payload
        checksum = hashlib.sha256(malformed).hexdigest()
        file.write_bytes(checksum.encode() + b'\n' + malformed)
        req('restore', 'broken', files=files, checksum=checksum, confirm=True, failure=True)
        assert req('list')['projects'] == ['new','shop']
    file.write_bytes(saved)
    req('restorePreview', 'broken', files=['../shop.sonjoo'], failure=True)
    if os.name == 'posix':
        (inbox/'symbolic.sonjoo').symlink_to(file)
        req('restorePreview', 'broken', files=['symbolic.sonjoo'], failure=True)
    print('Corrupt, truncated, unsupported and unsafe archives rejected', flush=True)

    large = inbox / 'large.log'
    large.write_text(event('2026-11-01T00:00:00Z', '/' + 'large' * 90, 200) * 6500)
    assert req('import', 'large', files=[large.name])['storageBytes'] > (1 << 20)
    big = ['large.sonjoo']
    assert 'cancel' in req('backup', 'large', files=big, confirm=True, cancel=True, failure=True).lower()
    assert not (inbox / big[0]).exists()
    assert 'limit' in req('backup', 'large', files=big, confirm=True, options=dict(storageMib=1), failure=True).lower()
    assert not (inbox / big[0]).exists()
    req('backup', 'large', files=big, confirm=True)
    checksum = req('restorePreview', 'tiny', files=big)['checksum']
    restore = dict(files=big, confirm=True, checksum=checksum)
    error = req('restore', 'tiny', failure=True, options=dict(storageMib=1), **restore)
    assert 'full' in error.lower(), error
    assert 'budget' in req('restore', 'tiny', failure=True, options=dict(inputMib=1), **restore).lower()
    assert 'cancel' in req('restore', 'stopped', failure=True, cancel=True, **restore).lower()
    assert req('list')['projects'] == ['large','new','shop']
    assert snapshot('shop') == snapshot('new') == original
    for db in (home / 'logs').glob('project-*.db'):
        with sqlite3.connect(db) as con:
            assert con.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
    print('Storage exhaustion and cancellation preserved existing databases', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/sonjoo'))
    with tempfile.TemporaryDirectory() as root:
        with dashboard(parser.parse_args().binary.resolve(), Path(root)) as (req, token):
            verify(req, Path(root), token)
