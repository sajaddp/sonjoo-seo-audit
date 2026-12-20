#!/usr/bin/env python3
"""Check log report filters and series against synthetic requests in an isolated offline home."""
import argparse
from datetime import date, datetime, timedelta, timezone
import json
import os
from pathlib import Path
import subprocess
import tempfile


def verify(binary, home):
    def run(action, *args, project='reports', failure=False):
        result = subprocess.run([binary, 'logs', action, project, *args],
                                env=dict(os.environ, SONJOO_HOME=str(home)),
                                text=True, capture_output=True, timeout=30)
        if failure:
            assert result.returncode in (1, 2) and 'panicked' not in result.stderr, result
            return
        assert result.returncode == 0, (args, result.stderr)
        return json.loads(result.stdout)

    def ingest(rows, project, *options):
        log = home / f'{project}.json'
        log.write_text(''.join(json.dumps(dict(host='shop.test', **row)) + '\n' for row in rows))
        assert run('import', log, *options, project=project)['events'] == len(rows)

    def inventory(project, paths):
        urls = home / f'{project}.txt'
        urls.write_text(''.join('https://shop.test' + path + '\n' for path in paths))
        run('dataset', 'links', '--file', urls, '--date', '2026-03-01', project=project)

    def totals(report):
        return {row['key']: row['events'] for row in report['rows']}

    start = date(2026, 1, 1)
    records = [dict(target=f'/page-{i:02}', time=f'{start + timedelta(days=i)}T10:00:00Z',
                    status=200, agent='Googlebot', bytes=1, micros=25)
               for i in range(60) if i not in (24, 55)]
    # On day 56 the first path has three timings and the other only one.
    for path, code, size, duration in [
        ('/alpha', 200, 10, 10), ('/alpha', 200, 0, 20), ('/alpha', 302, 20, 30),
        ('/beta', 403, 70, 300), ('/beta', 503, None, None),
    ]:
        records.append(dict(target=path, status=code, bytes=size, micros=duration,
                            time='2026-02-25T10:15:00Z', agent='bingbot'))
    ingest(records, 'reports')
    inventory('reports', sorted({r['target'] for r in records} | {'/absent'}))

    # Keys depend on a random project salt. Pick a row known to be outside the first page.
    for command in [('crawlers', '--group', 'url'), ('coverage', 'links')]:
        first = run(*command, '--reveal')
        assert len(first['rows']) == 50 and first['next']
        assert first['matched'] == (63 if command[0] == 'crawlers' else 61)
        later = run(*command, '--reveal', '--after', first['next'])
        assert not {r['key'] for r in first['rows']} & {r['key'] for r in later['rows']}
        row = later['rows'][0]
        path = row['detail'] if command[0] == 'crawlers' else row['detail']['path']
        public = run(*command, '--field', 'key', '--search', row['key'])
        assert [r['key'] for r in public['rows']] == [row['key']]
        assert 'shop.test' not in json.dumps(public)
        private = run(*command, '--field', 'path', '--search', path, '--reveal')
        assert private['rows'] == [row]
        assert private['matched'] == (row['events'] if command[0] == 'crawlers' else 1)
        run(*command, '--field', 'path', '--search', path, failure=True)
    missing = run('coverage', 'links', '--search', 'unobserved', '--field', 'state')
    assert [r['state'] for r in missing['rows']] == ['unobserved']
    assert run('crawlers', '--search', 'bingbot', '--field', 'bot', '--outcome', 'server')['matched'] == 1
    assert run('crawlers', '--search', '403', '--field', 'status', '--bot', 'Googlebot')['matched'] == 0
    assert run('coverage', 'links', '--search', 'page-', '--field', 'path',
               '--reveal', '--filter', 'unobserved')['matched'] == 0
    data = home / 'titles.csv'
    data.write_text('url,title\nhttps://shop.test/alpha,ÉCOLE\n', encoding='utf-8')
    run('dataset', 'titles', '--date', '2026-03-01', '--file', data, '--csv')
    search = ['coverage', 'titles', '--field', 'data', '--search']
    run(*search, 'ÉCOLE', failure=True)
    for spelling in ('ÉCOLE', 'école'):
        assert run(*search, spelling, '--reveal')['matched'] == 1

    # Times straddle local midnight, the missing spring hour and both occurrences of 01:30 in fall.
    times = ['2026-03-08T04:59:59Z', '2026-03-08T05:00:00Z', '2026-03-08T06:59:59Z',
             '2026-03-08T07:00:00Z', '2026-11-01T01:30:00-04:00', '2026-11-01T01:30:00-05:00']
    ingest([dict(time=t, target='/clock', status=200) for t in times], 'clock')
    inventory('clock', ['/clock'])
    zone = ['--zone', 'America/New_York']
    spring = [*zone, '--from', '2026-03-08T00:00', '--until', '2026-03-09T00:00']
    fall = [*zone, '--from', '2026-11-01T01:00-04:00', '--until', '2026-11-01T02:00-05:00']
    days = run('crawlers', '--group', 'day', *zone, project='clock')
    assert totals(days) == {'2026-03-07': 1, '2026-03-08': 3, '2026-11-01': 2}
    local = run('crawlers', '--group', 'variant', *spring, project='clock')
    assert local['matched'] == 3 and local['overview']['daysWithoutObservations'] == 0
    assert local['rows'][0]['referenceDate'] == '2026-03-08'
    assert local['rows'][0]['daysSinceLastCrawl'] == 0
    assert run('coverage', 'links', *spring, project='clock')['rows'][0]['events'] == 3
    hours = run('crawlers', '--group', 'hour', *fall, project='clock')
    assert sorted(totals(hours).values()) == [1, 1]
    for key in totals(hours):
        drill = run('crawlers', '--group', 'hour', '--requests-for', key, *fall, project='clock')
        assert drill['matched'] == 1
    events = run('crawlers', '--group', 'event', *fall, project='clock')['rows']
    assert [r['offset'] for r in events] == ['-04:00', '-05:00']
    assert [r['first'] for r in events] == ['2026-11-01T05:30:00Z', '2026-11-01T06:30:00Z']
    assert events[0]['localFirst'] != events[1]['localFirst']
    assert all(r['localFirst'].startswith('2026-11-01T01:30') for r in events)
    for command in [('crawlers',), ('coverage', 'links')]:
        for invalid in ['2026-03-08T02:30', '2026-11-01T01:30']:
            run(*command, *zone, '--from', invalid, project='clock', failure=True)

    # The first hop is untrusted. Only the rightmost public address behind trusted peers counts.
    ips = [('10.0.0.5', '8.8.8.8, 1.1.1.1, 10.1.0.1'), ('8.8.8.8', '1.1.1.1'),
           ('192.168.0.5', ''), ('10.0.0.4', 'invalid'), ('2606:4700:4700::1111', '')]
    ingest([dict(time=times[0], target='/geo', ip=ip, forwarded=chain) for ip, chain in ips],
           'geo', '--trusted-proxy', '10.0.0.0/8')
    geo = ['crawlers', '--group', 'country']
    assert totals(run(*geo, project='geo')) == {'Unknown': 5}
    run(*geo, '--field', 'ip', '--search', '1.1.1.1', project='geo', failure=True)
    assert run(*geo, '--field', 'ip', '--search', '1.1.1.1', '--reveal', project='geo')['matched'] == 1
    today = datetime.now(timezone.utc).date()
    database = home / 'logs/countries.csv'
    for age in (400, 1):
        vintage = today - timedelta(days=age)
        database.write_text(f'# {vintage}\nnetwork,country\n1.1.1.0/24,AU\n8.8.8.0/24,US\n'
                            '192.168.0.0/16,GB\n2606:4700:4700::/48,AU\n')
        report = run(*geo, project='geo')
        if age == 400:
            assert totals(report) == {'Unknown': 5}
        else:
            assert totals(report) == {'AU': 2, 'US': 1, 'Unknown': 2}
            assert str(vintage) in json.dumps(report)
            assert run(*geo, '--field', 'country', '--search', 'AU', project='geo')['matched'] == 2
        assert all(ip not in json.dumps(report) for ip, _ in ips)

    daily = ['crawlers', '--group', 'day', '--series', 'day']
    result = run(*daily)
    buckets = result['series']['buckets']
    assert buckets == run(*daily, '--after', result['next'])['series']['buckets']
    assert buckets == run(*daily, '--sort', 'most')['series']['buckets']
    assert len(buckets) == 60 and sum(b['events'] for b in buckets) == len(records)
    assert buckets[24]['events'] == 0 and buckets[24]['durationUs']['samples'] == 0
    assert buckets[24]['durationUs']['average'] is None and buckets[24]['totalBytes'] is None
    spike = buckets[55]
    assert spike['events'] == 5 and spike['distinctUrls'] == 2 and spike['totalBytes'] == 100
    assert spike['byteSamples'] == 4 and spike['time'] == '2026-02-25'
    assert [spike['classes'][f'{n}xx'] for n in range(2, 6)] == [2, 1, 1, 1]
    assert spike['durationUs']['samples'] == 4 and spike['durationUs']['average'] == 90
    drill = run('crawlers', '--group', 'event', '--from', spike['from'], '--until', spike['until'])
    assert len(drill['rows']) == spike['events']
    over = run('crawlers', '--series', 'hour')
    assert over['matched'] == len(records) and over['series']['notice'] and not over['series']['buckets']
    paths = totals(run('crawlers', '--group', 'url', '--bot', 'bingbot'))
    assert sorted(paths.values()) == [2, 3]
    path = next(iter(paths))
    run(*daily, '--urls', f'{path},{path}', failure=True)
    run(*daily, '--separate', failure=True)
    compare = [*daily, '--urls', ','.join(paths)]
    combined = run(*compare)['series']['buckets']
    assert sum(b['events'] for b in combined) == 5
    assert [b['durationUs']['average'] for b in combined if b['events']] == [90]
    separate = run(*compare, '--separate')['series']['buckets']
    assert {b['url']: b['events'] for b in separate if b['events']} == paths
    assert sorted(b['durationUs']['average'] for b in separate if b['events']) == [20, 300]
    for b in separate:
        drill = run('crawlers', '--group', 'event', '--url', b['url'],
                    '--from', b['from'], '--until', b['until'])
        assert len(drill['rows']) == b['events']
    for bounds, expected in [(fall, 2), (spring, 23)]:
        hourly = run('crawlers', '--series', 'hour', *bounds, project='clock')['series']['buckets']
        assert len(hourly) == len({b['time'] for b in hourly}) == expected
        assert sum(b['events'] for b in hourly) == (2 if bounds == fall else 3)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/sonjoo'))
    with tempfile.TemporaryDirectory() as root:
        verify(parser.parse_args().binary.resolve(), Path(root))
    print('Verified report search, local time, country evidence, and full filtered series.')
