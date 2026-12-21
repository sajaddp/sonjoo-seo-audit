#!/usr/bin/env python3
"""Exercise log project transfers over loopback in an isolated dashboard."""
import argparse
import csv
import io
import xml.etree.ElementTree as ET
import zipfile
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
import urllib.parse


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
                        if resp.headers.get('Content-Disposition'):
                            assert not failure
                            return resp.read()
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

    # Export an entire ranked selection even when the user is on a later page.
    (inbox / 'many.log').write_text(''.join(
        event('2026-11-01T00:00:00Z', f'/سلام/{i}?token=SENSITIVE', 200 if i < 106 else 404) * (1+i%3)
        for i in range(110)), encoding='utf-8')
    req('import', 'many', files=['many.log'])
    query = dict(group='url', sort='most', reveal=True, status=200, after='50', search='سلام', field='path')
    def export(fmt, **kwargs):
        return req('export', 'many', view='crawlers', query=query, format=fmt, **kwargs)
    raw = export('csv').decode()
    rows = list(csv.DictReader(io.StringIO(raw)))
    assert len(rows) == len({row['key'] for row in rows}) == 106
    assert [int(r['events']) for r in rows] == sorted([1+i%3 for i in range(106)], reverse=True)
    assert json.loads(rows[0]['filters'])['observedFirst'] == '2026-11-01T00:00:00Z'
    assert rows[0]['rowCount'] == '106' and json.loads(rows[0]['filters'])['status'] == 200
    assert not any(v in raw for v in ['سلام','SENSITIVE','10.1.1.1','shop.test','many.log'])
    def workbook(blob, tab='URLs'):
        with zipfile.ZipFile(io.BytesIO(blob)) as book:
            manifest = ET.fromstring(book.read('xl/workbook.xml'))
            assert [s.get('name') for s in manifest.findall('.//{*}sheet')] == ['Summary', tab, 'Report settings']
            pages = []
            for n in range(1, 4):
                sheet = ET.fromstring(book.read(f'xl/worksheets/sheet{n}.xml'))
                assert sheet.find('.//{*}f') is None
                assert sheet.find('.//{*}pane').get('state') == 'frozen'
                if n == 2:
                    assert sheet.find('.//{*}autoFilter') is not None
                    assert any(c.get('min') == '9' and c.get('hidden') == '1' for c in sheet.findall('.//{*}col'))
                def value(cell):
                    raw = ''.join(cell.itertext())
                    if not raw:
                        return None
                    if cell.get('t', 'n') == 'n':
                        return float(raw)
                    if cell.get('t') == 'b':
                        return raw == '1'
                    assert not raw.startswith(('{', '[')), raw
                    return raw
                pages.append([[value(cell) for cell in row] for row in sheet.findall('.//{*}row')])
        return dict(pages[0][1:]), pages[1], dict(pages[2][1:])

    summary, table, settings = workbook(export('xlsx'))
    assert len(table) == 107 and table[0][:2] == ['URL ID', 'Requests']
    assert [r[:2] for r in table[1:]] == [[r['key'], int(r['events'])] for r in rows]
    assert summary['Requests'] == summary['HTTP 200'] == sum(int(r['events']) for r in rows)
    assert settings['Page addresses'] == 'Hidden' and settings['HTTP status'] == 200
    assert settings['First observed (UTC)'] == '2026-11-01T00:00:00Z'
    assert all(v not in str((summary,table,settings)) for v in ['سلام','SENSITIVE','10.1.1.1','shop.test','many.log'])
    _, addresses, settings = workbook(export('xlsx', includePaths=True))
    assert settings['Page addresses'] == 'Host and path only'
    assert addresses[0][0] == 'Host and path'
    assert {r[0] for r in addresses[1:]} == {f'shop.test/سلام/{i}' for i in range(106)}
    assert all(v not in str(addresses) for v in ['SENSITIVE','10.1.1.1','many.log','?token'])
    assert 'shop.test' not in export('csv', includePaths=True).decode()
    assert export('status') == dict(connected=False, pending=False)
    title = 'گزارش' * 24
    assert '120 characters' in export('preview', title=title + 'x', failure=True)
    preview = export('preview', title=title)
    assert preview['title'] == title
    assert preview['rows'] == 106 and len(preview['sample']) == 3 and 'سلام' not in str(preview)
    req('export', 'many', format='upload', id='wrong', confirm=True, failure=True)
    req('export', 'many', format='upload', id=preview['id'], confirm=False, failure=True)
    assert 'Connect' in req('export', 'many', format='upload', id=preview['id'], confirm=True, failure=True)
    assert not export('status')['connected']
    assert 'Connect' in req('export', 'many', format='upload', id=preview['id'], confirm=True, failure=True)
    (inbox / 'many.csv').write_text('url,title\n' + ''.join(
        f'https://shop.test/extra/{i},"=PRIVATE, نمودار\ntext"\n' for i in range(62)),encoding='utf-8')
    req('dataset', 'many', dataset=dict(name='pages',file='many.csv',date='2026-11-01',csv=True))
    raw = req('export', 'many', view='coverage', format='csv',
              query=dict(dataset='pages',filter='unobserved',reveal=True)).decode()
    assert len(list(csv.DictReader(io.StringIO(raw)))) == 62
    assert 'PRIVATE' not in raw and 'shop.test' not in raw
    coverage = req('export', 'many', view='coverage', format='preview', includePaths=True,
                   title='Pages', query=dict(dataset='pages',filter='unobserved'))
    assert coverage['sample'][0][0].startswith('shop.test/extra/')
    assert 'PRIVATE' not in str(coverage)
    auth = req('export','many',format='connect', installed={'client_id':'local.apps.googleusercontent.com','client_secret':'PRIVATE'})
    assert 'PRIVATE' not in auth['authorizationUrl']
    assert urllib.parse.parse_qs(urllib.parse.urlparse(auth['authorizationUrl']).query)['scope'] == ['https://www.googleapis.com/auth/drive.file']
    assert export('status') == dict(connected=False, pending=True)
    assert req('export','many',format='disconnect')['connected'] is False
    assert export('status') == dict(connected=False, pending=False)
    assert 'Preview' in req('export', 'many', format='upload', id=preview['id'], confirm=True, failure=True)
    assert req('sample', 'sample-logs')['events'] == 100
    assert 'already exists' in req('sample', 'sample-logs', failure=True)
    example = req('export', 'sample-logs', view='crawlers', query={'group':'variant'},
                  format='preview', title='Sample')
    assert example['rows'] == 100 and not example['includePaths'] and 'example.test' not in str(example)
    assert dict(example['summary']) == {'Requests':100, 'Matching rows':100, 'HTTP 200':91,
                                       'HTTP 301':3, 'HTTP 404':5, 'HTTP 503':1}
    _, sample, _ = workbook(req('export', 'sample-logs', view='crawlers', query={'group':'variant'},
                                format='xlsx', includePaths=True))
    assert len(sample) == 101 and sample[0][:3] == ['Host and path', 'Requests', 'Latest HTTP status']
    assert {row[0] for row in sample[1:]} == {f'example.test/page-{i}' for i in range(1,101)}
    for row in sample[1:]:
        assert row[2] in {200,301,404,503}
        assert row[sample[0].index('Multiple HTTP statuses')] is False
        assert row[sample[0].index('Mean duration (µs)')] == int(row[0].split('-')[-1]) * 10000
    _, groups, _ = workbook(req('export', 'sample-logs', view='crawlers', query={'group':'day'},
                                format='xlsx', includePaths=True), 'Activity')
    assert 'example.test' not in str(groups) and groups[1][1] == 100
    req('delete', 'sample-logs', confirm=True)
    req('delete','many', confirm=True)
    print('Complete redacted CSV, XLSX, Sheets preview and coverage exports OK', flush=True)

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
