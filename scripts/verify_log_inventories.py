#!/usr/bin/env python3
"""Check offline sitemap and Excel imports against independently generated input."""
import argparse
import json
import os
from pathlib import Path
import select
import signal
import sqlite3
import subprocess
import tempfile
import zipfile


URL = 'https://shop.test/one?a=SECRET&b=2'
XML_URL = URL.replace('&', '&amp;')
NS = 'http://www.sitemaps.org/schemas/sitemap/0.9'
SHEET = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
PKG = 'http://schemas.openxmlformats.org/package/2006/relationships'


def workbook(path, *, external=False, formula=False):
    """Two worksheets with a shared URL, sparse cells and one conflicting estimate."""
    with zipfile.ZipFile(path, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr('[Content_Types].xml',
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            + ''.join(f'<Override PartName="/xl/{name}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.{kind}+xml"/>'
                      for name, kind in [('workbook', 'sheet.main'), ('sharedStrings', 'sharedStrings'),
                                         ('worksheets/sheet1', 'worksheet'), ('worksheets/sheet2', 'worksheet')])
            + '</Types>')
        archive.writestr('_rels/.rels', f'<Relationships xmlns="{PKG}"><Relationship Id="r1" '
                         f'Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        archive.writestr('xl/workbook.xml', f'<workbook xmlns="{SHEET}" xmlns:r="{REL}"><sheets>'
                         '<sheet name="A" sheetId="1" r:id="r1"/><sheet name="B" sheetId="2" r:id="r2"/>'
                         '</sheets></workbook>')
        link = (f'<Relationship Id="r4" Type="{REL}/externalLink" TargetMode="External" '
                'Target="https://example.invalid/other.xlsx"/>') if external else ''
        archive.writestr('xl/_rels/workbook.xml.rels', f'<Relationships xmlns="{PKG}">'
                         f'<Relationship Id="r1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/>'
                         f'<Relationship Id="r2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/>'
                         f'<Relationship Id="r3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/>'
                         f'{link}</Relationships>')
        archive.writestr('xl/sharedStrings.xml', f'<sst xmlns="{SHEET}"><si><t>Address</t></si>'
                         '<si><t>Clicks</t></si><si><t>Label</t></si></sst>')
        for n in (1, 2):
            rows = f'<worksheet xmlns="{SHEET}"><sheetData><row r="1">' + ''.join(
                f'<c r="{col}1" t="s"><v>{i}</v></c>' for col, i in zip('ABC', (1, 0, 2))) + '</row>'
            for i, (url, clicks) in enumerate([(XML_URL, 4), ('https://shop.test/two', n),
                                               (f'https://shop.test/other{n}', 0)], 2):
                calc = '<f>2+2</f>' if formula and i == 2 else ''
                rows += (f'<row r="{i}"><c r="A{i}">{calc}<v>{clicks}</v></c>'
                         f'<c r="B{i}" t="inlineStr"><is><t>{url}</t></is></c></row>')
            archive.writestr(f'xl/worksheets/sheet{n}.xml', rows + '</sheetData></worksheet>')


def verify(binary, home):
    command = [binary, 'logs']
    env = dict(os.environ, SONJOO_HOME=str(home))

    def run(action, *args, failure=False):
        result = subprocess.run([*command, action, 'shop', *args], env=env, text=True,
                                capture_output=True, timeout=60)
        if failure:
            assert result.returncode in (1, 2) and 'panicked' not in result.stderr, result
            return
        assert result.returncode == 0, (args, result.stderr, result.stdout[:500])
        return json.loads(result.stdout)

    def dataset(name, path, *args, failure=False):
        result = run('dataset', name, '--date', '2026-03-09', '--file', path, *args, failure=failure)
        if not failure:
            assert result['dataset']['observed'] == '2026-03-09'
            return result['dataset']

    logs = home / 'access.log'
    logs.write_text('2026-03-09T12:31:00Z /one?a=SECRET&b=2 200\n2026-03-09T12:32:00Z /two 404\n')
    assert run('import', logs, '--host', 'shop.test', '--fields', 'time,target,status')['events'] == 2
    audit = home / 'audits.db'
    with sqlite3.connect(audit) as db:
        db.execute('CREATE TABLE audits(audit_id TEXT PRIMARY KEY, report TEXT)')
        db.execute("INSERT INTO audits VALUES('existing', '{}')")
    db.close()
    snapshot = audit.read_bytes()

    first, second = home / 'one.xml', home / 'two.xml'
    first.write_text(f'<urlset xmlns="{NS}"><url><loc>{XML_URL}</loc><lastmod>2026-03-07</lastmod></url>'
                     '<url><loc>relative</loc></url><url><loc>https:shop.test/broken</loc></url></urlset>')
    second.write_text('<urlset><url><loc>https://shop.test/two</loc></url>'
                      '<url><loc>https://shop.test/missing</loc></url></urlset>')
    index = home / 'index.xml'
    index.write_text(f'<sitemapindex xmlns="{NS}"><sitemap><loc>https://shop.test/maps/one.xml</loc></sitemap>'
                     '<sitemap><loc>https://shop.test/maps/two.xml</loc></sitemap></sitemapindex>')
    dataset('missing', index, '--member', first, failure=True)
    members = ['--member', second, '--member', first]
    dataset('limited', index, *members, '--max-rows', '4', failure=True)
    meta = dataset('maps', index, *members)
    assert (meta['urls'], meta['invalid']) == (3, 2), meta
    maps = run('coverage', 'maps')
    assert maps['counts'] == {'observed': 2, 'unobserved': 1}, maps
    assert all(value not in json.dumps(maps) for value in ('shop.test', 'SECRET', 'one.xml'))
    assert any(r['detail']['primary'].get('lastmod') == '2026-03-07'
               for r in run('coverage', 'maps', '--reveal')['rows'])

    book = home / 'inventory.xlsx'
    workbook(book)
    columns = ['--url-column', 'Address']
    dataset('wrong', book, *columns, '--sheet', 'C', failure=True)
    dataset('wrong', book, '--url-column', 'Missing', failure=True)
    dataset('default', book, *columns)
    only, = run('coverage', 'default', '--filter', 'unobserved', '--reveal')['rows']
    assert only['detail']['path'] == 'shop.test/other1'
    assert dataset('single', book, *columns, '--sheet', 'B')['urls'] == 3
    single = run('coverage', 'single', '--reveal')
    paths = {r['detail']['path']: r for r in single['rows']}
    assert set(paths) == {'shop.test/one', 'shop.test/two', 'shop.test/other2'}, single
    assert str(paths['shop.test/one']['detail']['primary']['Clicks']) == '4'
    assert 'auditUrl' not in paths['shop.test/one']['detail']
    assert paths['shop.test/two']['detail']['auditUrl'] == 'https://shop.test/two'
    assert paths['shop.test/other2']['detail']['auditUrl'] == 'https://shop.test/other2'
    meta = dataset('both', book, *columns, '--sheet', 'A', '--sheet', 'B')
    assert (meta['urls'], meta['duplicates'], meta['ambiguous']) == (4, 2, 1), meta
    both = run('coverage', 'both')
    assert both['counts'] == {'observed': 1, 'ambiguous': 1, 'unobserved': 2}
    assert all(value not in json.dumps(both) for value in ('shop.test', 'SECRET', 'Clicks'))
    conflict, = run('coverage', 'both', '--filter', 'ambiguous', '--reveal')['rows']
    assert 'auditUrl' not in conflict['detail']

    baseline = run('status')['datasets']
    for malformed in ('<urlset><url><loc>https://shop.test/one</loc></url>',
                      '<!DOCTYPE urlset SYSTEM "https://example.invalid/unused.dtd">'
                      '<urlset><url><loc>https://shop.test/one</loc></url></urlset>'):
        first.write_text(malformed)
        dataset('rejected', first, failure=True)
    for options in ({'external': True}, {'formula': True}):
        workbook(book, **options)
        dataset('rejected', book, *columns, failure=True)
    if os.name == 'posix':
        first.write_text('<urlset>' + ''.join(f'<url><loc>https://shop.test/{i}</loc></url>'
                                              for i in range(30000)) + '</urlset>')
        dataset('limited', first, '--input-mib', '1', failure=True)
        with subprocess.Popen([*command, 'dataset', 'shop', 'cancelled', '--file', first,
                               '--date', '2026-03-09'], env=env, stderr=subprocess.PIPE, text=True) as proc:
            try:
                assert select.select([proc.stderr], [], [], 20)[0], 'No dataset progress'
                assert 'rows processed' in proc.stderr.readline()
                proc.send_signal(signal.SIGINT)
                assert proc.wait(timeout=20) == 130
            finally:
                if proc.poll() is None:
                    proc.kill()
    assert run('status')['datasets'] == baseline
    assert run('crawlers')['matched'] == 2
    assert run('coverage', 'maps')['rows'] == maps['rows']
    assert audit.read_bytes() == snapshot
    assert b'SECRET' not in (home / 'logs/project-shop.db').read_bytes()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/sonjoo'))
    with tempfile.TemporaryDirectory(prefix='sonjoo-inventories-') as directory:
        verify(parser.parse_args().binary.resolve(), Path(directory))
    print('Verified local XML and Excel evidence, privacy, rejected inputs and cancellation.')
