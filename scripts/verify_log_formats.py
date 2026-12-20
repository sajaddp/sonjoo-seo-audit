#!/usr/bin/env python3
"""Check log format normalization, batch previews and ZIP imports in an isolated home."""
import argparse
from contextlib import closing
import gzip
import json
import os
from pathlib import Path
import signal
import sqlite3
import stat
import subprocess
import tempfile
import time
import zipfile


COMMON = '192.0.2.1 - - [05/Mar/2026:08:00:00 +0100] "GET /apache HTTP/1.1" 200 11\n'
W3C = """#Software: Microsoft Internet Information Services 10.0
#Version: 1.0
#Fields: date time c-ip cs-host cs-uri-stem cs-uri-query sc-status sc-bytes time-taken cs(User-Agent)
2026-03-05 07:00:00 192.0.2.2 site.test /iis token=SECRET 201 12 23 Googlebot/2.1
#Fields: time cs-uri-stem sc-status date c-ip cs-host
07:00:00 /missing - 2026-03-05 192.0.2.3 site.test
"""
ALB = (
    'https 2026-03-05T07:00:00.000000Z app/load/123 192.0.2.4:54321 10.0.0.8:443 '
    '0.001 0.125 0.002 502 200 17 42 "GET https://site.test/alb HTTP/1.1" '
    '"Mozilla/5.0 (compatible; bingbot/2.0)" AES128-SHA TLSv1.2 - "-" "site.test" "-" '
    '1 2026-03-05T06:59:59.872000Z "forward" "-" "-" "10.0.0.8:443" "200" "-" "-"\n'
)
CLASSIC = (
    '2026-03-05T07:00:00.000000Z load 192.0.2.5:54321 10.0.0.8:443 '
    '0.001 0.250 0.003 404 401 42 13 "GET https://site.test/elb HTTP/1.1" '
    '"Googlebot/2.1" - -\n'
)
HAPROXY = (
    'Mar  5 07:00:00 edge haproxy[123]: 192.0.2.6:41234 [05/Mar/2026:07:00:00.000] '
    'front back/server 0/0/1/5/12 302 14 - - ---- 1/1/0/0/0 0/0 "GET /haproxy HTTP/1.1"\n'
)
JSON_LINES = (
    '{"ip":"10.0.0.7","forwarded":"192.0.2.7, 10.0.0.1","host":"site.test",'
    '"agent":"Googlebot/2.1","time":"2026-03-05T10:30:00+03:30",'
    '"target":"/json?token=SECRET","status":200,"bytes":0,"micros":50}\n'
    '{"target":"/json-null","time":"2026-03-05T07:00:00Z","status":null,"bytes":null}\n'
)
CSV = (
    'status,time,ip,target,agent,bytes,seconds\r\n'
    '203,2026-03-05T02:00:00-05:00,192.0.2.8,"/csv,a","Googlebot/2.1 (a, ""quoted"")",16,1.125\r\n'
)
TSV = (
    'time\tbytes\tip\tagent\tstatus\ttarget\tmicros\n'
    '2026-03-05T07:00:00Z\t17\t192.0.2.9\t"bingbot/2.0"\t204\t"/tsv"\t1234\n'
    '2026-03-05T07:00:00Z\t\t-\t-\t404\t"/tsv-empty"\t\n'
)

# Every valid fixture denotes the same instant, in several source time zones.
# Expected client-facing HTTP code, transferred bytes, duration in microseconds.
EXPECTED = {
    '/apache': (200, 11, None),
    '/iis': (201, 12, 23000),
    '/missing': (None, None, None),
    '/alb': (502, 42, 125000),
    '/elb': (404, 13, 250000),
    '/haproxy': (302, 14, 12000),
    '/json': (200, 0, 50),
    '/json-null': (None, None, None),
    '/csv,a': (203, 16, 1125000),
    '/tsv': (204, 17, 1234),
    '/tsv-empty': (404, None, None),
}


def verify(binary, root):
    env = dict(os.environ, SONJOO_HOME=str(root))

    def run(action, project, *args, success=True):
        result = subprocess.run(
            [binary, 'logs', action, project, *args], env=env, timeout=60, text=True, capture_output=True,
        )
        if success:
            assert result.returncode == 0, (result.args, result.stdout, result.stderr)
            return json.loads(result.stdout)
        assert result.returncode in (1, 2), (result.args, result.stdout, result.stderr)
        assert 'panicked' not in result.stderr, result.stderr

    batch = root / 'batch'
    batch.mkdir()
    # Creation order differs from lexical order in both containers.
    (batch / 'z.log.gz').write_bytes(gzip.compress(COMMON.encode()))
    (batch / 'b.ndjson').write_bytes(('bad\n  ' + JSON_LINES).encode())
    (batch / 'a.log').write_bytes((W3C + 'bad\n').encode())
    with zipfile.ZipFile(batch / 'm.zip', 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name, row in [('z.tsv', TSV), ('d.csv', CSV), ('c.log', HAPROXY),
                          ('nested/b.log', CLASSIC), ('nested/a.log', ALB)]:
            invalid = '200,2026-03-05T07:00:00Z,-,/bad,-,4,"5\n' if name == 'd.csv' else 'bad\n'
            archive.writestr(name, row + invalid)
        archive.writestr('__MACOSX/sidecar', COMMON)

    project = root / 'logs/project-mixed.db'
    options = [batch, '--host', 'site.test', '--trusted-proxy', '10.0.0.0/8']
    preview = run('preview', 'mixed', *options)
    assert not project.exists()
    files = preview['files']
    assert [f['name'] for f in files] == [
        'batch/a.log', 'batch/b.ndjson', 'batch/m.zip/__MACOSX/sidecar', 'batch/m.zip/c.log',
        'batch/m.zip/d.csv', 'batch/m.zip/nested/a.log', 'batch/m.zip/nested/b.log',
        'batch/m.zip/z.tsv', 'batch/z.log.gz',
    ]
    assert files[2]['state'] == 'skipped'
    parsed = [f for f in files if f['state'] == 'preview']
    assert [f['format'] for f in parsed] == ['w3c', 'json', 'haproxy', 'csv', 'elb', 'elb', 'tsv', 'common']
    assert all(f['mapping'] and f['sample']['target'] == '[masked]' for f in parsed)
    assert files[0]['sample']['timeField'] == 'millis' and files[0]['zone'] == 'UTC'
    assert files[1]['firstRejectedLine'] == 1 and files[1]['sample']['offset'] == '+03:30'
    for private in ('site.test', '192.0.2.', '/json', '/csv,a', 'SECRET', 'Mozilla/5.0'):
        assert private not in json.dumps(preview), private
    assert sum(item['kept'] for item in parsed) == len(EXPECTED), preview
    assert sum(item['rejected'] for item in parsed) == 7, preview
    imported = run('import', 'mixed', *options)
    assert imported['state'] == 'complete' and imported['events'] == len(EXPECTED), imported
    assert imported['sources'] == 8 and imported['malformed'] == 7, imported
    assert imported['files'][2]['state'] == 'skipped'
    for before, after in zip(files, imported['files'], strict=True):
        if before['state'] != 'skipped':
            assert (after['state'], after['kept'], after['rejected']) == (
                'imported', before['kept'], before['rejected'],
            )
    assert imported['first'] == imported['last'] == '2026-03-05T07:00:00Z', imported
    with closing(sqlite3.connect(project)) as db:
        events = db.execute('SELECT target,status,bytes,duration_us,host FROM events').fetchall()
        assert {k: (s, n, d) for k, s, n, d, _ in events} == EXPECTED, events
        assert all(host == 'site.test' for *_, host in events), events
        assert db.execute('SELECT ip,client FROM events JOIN proxy_clients USING(source,line)').fetchall() == [
            ('10.0.0.7', '192.0.2.7'),
        ]
        assert db.execute('SELECT target,upstream_status FROM events WHERE upstream_status IS NOT NULL '
                          'ORDER BY target').fetchall() == [('/alb', 200), ('/elb', 401)]
        assert db.execute("SELECT agent FROM events WHERE target='/csv,a'").fetchone() == (
            'Googlebot/2.1 (a, "quoted")',
        )
    activity = run('crawlers', 'mixed', '--group', 'event', '--reveal')
    by_path = {row['detail']: row for row in activity['rows']}
    assert by_path['site.test/alb']['upstreamStatus'] == 200
    assert by_path['site.test/elb']['status'] == 404
    assert by_path['site.test/json']['offset'] == '+03:30'
    assert by_path['site.test/iis']['line'] == 4 and by_path['site.test/missing']['line'] == 6
    assert by_path['site.test/iis']['timeField'] == 'millis'
    assert b'SECRET' not in project.read_bytes()
    retry = run('import', 'mixed', *options)
    assert retry['events'] == len(EXPECTED) and retry['duplicateFiles'] == 8, retry
    independent = run('import', 'mixed', *options, '--stream', 'other')
    assert independent['events'] == 2 * len(EXPECTED) and independent['duplicateFiles'] == 0, independent

    ambiguous = root / 'ambiguous.csv'
    ambiguous.write_text('url,code,stamp\n/foo,200,2026-03-05T07:00:00Z\n')
    assert run('preview', 'mapping', ambiguous)['files'][0]['state'] == 'check mapping'
    fixed = [ambiguous, '--format', 'csv', '--fields', 'target,status,time', '--header']
    assert run('preview', 'mapping', *fixed)['files'][0]['kept'] == 1
    run('preview', 'mapping', ambiguous, '--format', 'json', '--fields', 'time,target', success=False)
    assert not (root / 'logs/project-mapping.db').exists()
    assert run('import', 'mapping', *fixed)['events'] == 1

    haproxy = root / 'haproxy.log'
    haproxy.write_text(HAPROXY)
    shifted = run('import', 'offset', haproxy, '--timezone', '+03:30')
    assert shifted['first'] == '2026-03-05T03:30:00Z', shifted

    # Archive members must not escape the inbox or be treated as filesystem links.
    for name in ('../escape', '/absolute', 'C:/drive', 'link'):
        path = root / 'invalid.zip'
        with zipfile.ZipFile(path, 'w') as archive:
            entry = zipfile.ZipInfo(name)
            if name == 'link':
                entry.create_system = 3
                entry.external_attr = (stat.S_IFLNK | 0o777) << 16
            archive.writestr(entry, COMMON)
        for action in ('preview', 'import'):
            run(action, 'unsafe', path, success=False)
    assert not (root / 'escape').exists()

    oversized = root / 'oversized.zip'
    with zipfile.ZipFile(oversized, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for i in range(2):
            archive.writestr(f'{i}.log', COMMON.replace('/apache', f'/{i}') * 9000)
    assert oversized.stat().st_size < 1 << 20
    assert [f['kept'] for f in run('preview', 'limits', oversized)['files']] == [128, 128]
    run('preview', 'limits', oversized, '--input-mib', '1', success=False)
    run('import', 'limits', oversized, '--input-mib', '1', success=False)
    run('import', 'storage', oversized, '--storage-mib', '1', success=False)
    many = root / 'many.zip'
    with zipfile.ZipFile(many, 'w') as archive:
        for i in range(257):
            archive.writestr(f'{i}.log', COMMON)
    run('preview', 'files', many, success=False)

    if os.name == 'posix':
        (batch / 'unsafe').symlink_to(ambiguous)
        run('preview', 'symlink', batch, success=False)
        # Wait for the worker's first progress update, then cancel the running file.
        with tempfile.TemporaryFile() as output, subprocess.Popen(
            [binary, 'logs', 'import', 'interrupted', oversized], env=env,
            stdout=subprocess.PIPE, stderr=output,
        ) as child:
            deadline = time.monotonic() + 10
            while not output.tell() and child.poll() is None:
                if time.monotonic() > deadline:
                    child.kill()
                    raise TimeoutError('No progress received')
                time.sleep(.005)
            assert child.poll() is None
            child.send_signal(signal.SIGINT)
            try:
                child.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                raise
            assert child.returncode == 130, child.returncode
        assert run('import', 'interrupted', oversized)['events'] == 18_000
        assert run('import', 'interrupted', oversized)['duplicateFiles'] == 2


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/sonjoo'))
    with tempfile.TemporaryDirectory(prefix='sonjoo-formats-') as home:
        verify(parser.parse_args().binary.resolve(), Path(home))
    print('Mixed access logs, normalization, masked previews and ZIP safety verified.')
