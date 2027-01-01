#!/usr/bin/env python3
"""API/security and optional Playwright workflows. All servers share one process namespace."""
import argparse,contextlib,json,os,pathlib,socket,subprocess,sys,tempfile,time,urllib.error,urllib.request
ROOT=pathlib.Path(__file__).resolve().parents[1]
def port():
    with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]
def wait(url,process):
    for _ in range(200):
        if process.poll() is not None:raise RuntimeError(f'Server exited {process.returncode}')
        try:urllib.request.urlopen(url,timeout=1);return
        except OSError:time.sleep(.05)
    raise RuntimeError(f'Server did not start: {url}')


def verify_audit_brief(cli, workdir, target):
    help_text = ' '.join(cli(['audit', '--help']).stdout.split())
    assert 'only the starting page' in help_text and '50 is configurable' in help_text
    config = workdir / 'brief.toml'
    config.write_text('[rules]\nenable = ["core-title-present"]\n', encoding='utf-8')

    def brief(url, *args, code=0):
        run = cli(['audit', url, '--no-render', '--config', str(config), '--no-save', *args], code)
        assert len(run.stdout.splitlines()) <= 40, run.stdout
        assert '--verbose' in run.stdout and 'Saved report:' not in run.stdout
        if code:
            assert 'CI gate failed' in run.stdout and run.stderr.startswith('Exit 1:'), run.stderr
        else:
            assert not run.stderr, run.stderr
        return run.stdout

    clean = brief(target)
    assert 'Audit health: Insufficient data · Coverage: Partial' in clean and 'No priority repairs recorded' in clean
    assert '/ 100' not in clean and 'Audit score' not in clean
    assert 'Page budget' not in clean and '--max-pages' not in clean
    brief(target + '?remove-title=1', '--fail-under', '100', code=1)
    verbose = cli(['audit', target, '--config', str(config), '--no-render', '--no-save', '--verbose'])
    assert 'SONJOO SEO AUDIT REPORT' in verbose.stdout and 'Auditing one page' in verbose.stderr

    config.write_text('[crawler]\nmax_pages = 36\ndelay_ms = 0\nper_host_delay_ms = 0\n', encoding='utf-8')
    root = target.rsplit('/', 1)[0] + '/cli-audit/'
    crawl = ['--crawl', '--no-discover-sitemaps']
    noisy = brief(root, *crawl, '--categories', 'core,technical,security')
    assert 'Pages checked: 36' in noisy and 'Page budget 36 · Stop reason page-limit' in noisy
    assert '--max-pages 500' in noisy and '36 affected URLs' in noisy
    assert '\n5. ' in noisy and '\n6. ' not in noisy and 'more repairs' in noisy
    small = brief(root + '0', *crawl, '--categories', 'core')
    assert '1 attempted · Page budget 36 · Stop reason frontier-exhausted' in small
    exact = brief(root, *crawl, '--categories', 'core', '--max-pages', '51')
    assert '51 attempted · Page budget 51 · Stop reason frontier-exhausted' in exact
    assert '--max-pages' not in small + exact
    timed = brief(root + 'slow', *crawl, '--categories', 'core', '--max-duration', '1')
    assert 'Stop reason deadline' in timed and '--max-pages' not in timed


def verify_rule_reporting(cli, workdir, target, catalog_size):
    title = 'core-title-present'
    unique = 'core-title-unique'
    advisory = 'geo-llms-txt'
    browser_only = 'js-rendered-canonical'
    audited = target.replace('127.0.0.1', 'localhost', 1)
    defect = f'{audited}?remove-title=1'
    config = workdir / 'rule-reporting.toml'
    counter = target.rsplit('/', 1)[0] + '/_fixture/llms-requests'

    def requests():
        with urllib.request.urlopen(counter, timeout=5) as response:
            return int(response.read())

    def run(url, enable, disable=(), fmt='json'):
        config.write_text(
            f'[rules]\nenable = {json.dumps(list(enable))}\n'
            f'disable = {json.dumps(list(disable))}\n', encoding='utf-8',
        )
        output = cli([
            'audit', url, '--no-render', '--config', str(config), '--no-save', '--timeout', '5000', '--fail-under', '0',
            '--format', fmt,
        ]).stdout
        return json.loads(output) if fmt == 'json' else output

    def findings(report):
        rows = [row for category in report['categoryResults'] for row in category['results']]
        by_id = {row['ruleId']: row for row in rows}
        assert len(by_id) == len(rows)
        return by_id

    before = requests()
    healthy = run(audited, [title, advisory], disable=[advisory])
    assert requests() == before, 'Disabling geo-llms-txt must suppress its HTTP probe'
    assert set(findings(healthy)) == {title}
    assert healthy['overallScore'] == 100
    assert healthy['run']['scoringVersion'] == 11
    assert healthy['scoreReliability']['state'] == 'incomplete'
    assert healthy['scoreHeadlineAvailable'] is False
    assert findings(healthy)[title]['status'] == 'pass'

    blocked = run(defect, [title, browser_only])
    row = findings(blocked)[title]
    assert blocked['overallScore'] == 0
    assert blocked['coverage']['pages'] == [defect]
    assert row['status'] == 'fail' and row['details']['found'] is False
    assert row['details']['pageUrl'] == defect
    fix, = blocked['reportSummary']['fixQueue']
    assert fix['ruleId'] == title and fix['affectedUrls'] == 1
    assert 'title' in fix['recommendation'].lower()
    assert fix['estimatedPoints'] is None, 'A restricted audit cannot quantify overall score impact'

    restored = run(audited, [title, unique, advisory, browser_only])
    assert requests() > before, 'The enabled llms.txt rule must make its HTTP probe'
    rows = findings(restored)
    assert set(rows) == {title, unique, advisory, browser_only}
    assert rows[title] == findings(healthy)[title]
    assert rows[unique]['status'] == 'not-measured' and rows[unique]['reason'] == 'needs-crawl'
    assert rows[browser_only]['status'] == 'not-measured'
    assert rows[browser_only]['reason'] == 'needs-render'
    assert rows[unique]['scoringRole'] == rows[browser_only]['scoringRole'] == 'not-applicable'
    assert rows[advisory]['status'] == 'not-measured' and rows[advisory]['advisory'] is True
    assert rows[advisory]['reason'] == 'not-applicable' and rows[advisory]['weight'] == 0
    assert rows[advisory]['scoringRole'] == 'not-applicable'
    assert rows[advisory]['details']['direct']['state'] == 'html-fallback'
    assert restored['overallScore'] == healthy['overallScore']
    assert restored['reportSummary']['fixQueue'] == []
    assert restored['ruleCoverage'] == {
        'catalogSize': catalog_size, 'selectedRules': 4, 'measuredResults': 1,
        'advisoryResults': 0, 'notMeasuredResults': 0, 'inferred': False,
        'unmeasuredReasons': {},
        'diagnosticResults': 0, 'notApplicableResults': 3, 'unknownApplicabilityResults': 0,
    }, restored['ruleCoverage']

    html = run(defect, [title, browser_only], fmt='html')
    assert f'data-rule-id="{title}" data-page-url="{defect}"' in html
    assert '<strong class="tag fail">Failed</strong>' in html
    assert 'How to fix it' in html and fix['recommendation'] in html
    assert f'{catalog_size} catalog rules · 2 selected · 1 measured results' in html

    cli(['crawl', defect, '--max-pages', '1', '--no-render', '--no-discover-sitemaps'])
    audit = ['audit', defect, '--crawl', '--no-render', '--no-discover-sitemaps', '--max-pages', '1', '--format', 'json']
    analyze = ['analyze', '--latest', '--json']

    def report(command, *flags, code=0):
        result = cli([*command, '--config', str(config), '--no-save', *flags], code)
        data = json.loads(result.stdout)
        gate = data['gate']
        assert gate['exitCode'] == code and gate['scoreGateApplied'] is False
        assert gate['score'] is None
        if code:
            assert gate['reason'] in result.stderr
        return data

    live, replayed = report(audit), report(analyze)
    for result in (live, replayed):
        assert result['scoreReliability']['state'] == 'incomplete'
        assert result['gate']['failUnder'] == 0
    assert 'run' not in replayed, 'Keep the stored analysis JSON shape'
    assert replayed['extras']['crawl']['diagnostics']['maxPages'] == 1
    assert replayed['extras']['crawl']['diagnostics']['stopReason'] == live['extras']['crawl']['diagnostics']['stopReason']
    assert replayed['scoringVersion'] == live['run']['scoringVersion']
    assert replayed['overallScore'] == live['overallScore'] == 0
    assert replayed['ruleCoverage'] == live['ruleCoverage']
    assert findings(replayed) == findings(live)
    assert replayed['reportSummary'] == live['reportSummary']
    assert replayed['reportSummary']['fixQueue'][0]['estimatedPoints'] is None

    for command in (audit, analyze):
        config.write_text('[rules]\nenable = ["js-rendered-title"]\n', encoding='utf-8')
        assert report(command)['scoreReliability']['state'] == 'unavailable'
        with config.open('a', encoding='utf-8') as file:
            file.write('[ci]\nfail_under = 70\n')
        assert report(command, code=1)['gate']['failUnder'] == 70
        assert report(command, '--fail-under', '0')['gate']['failUnder'] == 0
        config.write_text(
            '[rules]\nenable = ["core-title-present"]\n[rules.override]\ncore-title-present = { fail_ci = true }\n'
            '[[custom.search]]\nname = "Required text"\ntext = "missing fixture phrase"\nexpect = "present"\nfail_ci = true\n',
            encoding='utf-8',
        )
        gate = report(command, code=1)['gate']
        assert gate['failedCiRules'][0]['ruleId'] == title
        assert gate['failedCustomSearches'][0]['name'] == 'Required text'
        assert 'fail-under' not in gate['reason']


def verify_discovery_cli(cli, workdir, target):
    profile = workdir / 'discovery.toml'
    profile.write_text(
        '[crawler]\ndiscover_sitemaps = true\ndelay_ms = 0\nper_host_delay_ms = 0\n'
        '[external_links]\nenabled = false\n',
        encoding='utf-8',
    )
    run = cli([
        'audit', target, '--crawl', '--no-render', '--categories', 'core', '--config', str(profile),
        '--no-save', '--fail-under', '0', '--format', 'json',
    ])
    configured = json.loads(run.stdout)
    discovery = configured['coverage']['discovery']
    assert discovery['sitemap']['enabled'] is True
    assert discovery['javascript']['enabled'] is False
    assert discovery['bySource']['sitemap'] == {'eligible': 3, 'measured': 3, 'unmeasured': 0}
    assert configured['run']['discoverSitemaps'] is True
    assert configured['coverage']['measured'] == 4
    assert not any(url.endswith('/discovery/javascript') for url in configured['coverage']['pages'])

    limited = cli(['crawl', target, '--discover-sitemaps', '--render', '--max-pages', '1'])
    assert 'More URLs remain. Continue with: sonjoo crawl --resume' in limited.stdout and '--max-pages 500' in limited.stdout
    result = json.loads(cli([
        'analyze', '--latest', '--json', '--categories', 'core', '--no-save', '--fail-under', '0',
    ]).stdout)
    discovery = result['coverage']['discovery']
    assert discovery['sitemap']['enabled'] and discovery['javascript']['enabled']
    assert discovery['bySource']['sitemap'] == {'eligible': 3, 'measured': 0, 'unmeasured': 3}
    assert discovery['bySource']['javascript'] == {'eligible': 2, 'measured': 0, 'unmeasured': 2}
    rows = {row['url']: row for row in result['extras']['crawlIndex']['rows']}
    assert rows[target + '/shared']['sources'] == ['javascript', 'sitemap']
    assert rows[target + '/javascript']['indexability'] == 'not-fetched'
    assert any(edge['sourceUrl'] == target and edge['targetUrl'] == target + '/javascript'
               and edge.get('source') == 'javascript' for edge in result['extras']['crawlIndex']['links'])


# Independently pinned destinations. Keep these separate from the renderer.
WALLETS = {
    'Ethereum': ('USDT (ERC-20)', 'ETH', '0xe933564191F41129993582d52E932b4d14FD60E1'),
    'Bitcoin': ('BTC', 'BTC', 'bc1q3c5zzarjthpd48zplnn552eaykflepjgfw90eg'),
    'Solana': ('SOL · USDT (SPL) · USDC (native)', 'SOL', '88jc7TpCRBx4ZexHfx97xFmFF41ZD313uow9Gyh2vSwd'),
}
TOKEN_IDS = {
    'Ethereum': {'USDT contract': '0xdAC17F958D2ee523a2206206994597C13D831ec7'},
    'Solana': {'USDT mint': 'Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB',
               'USDC mint': 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v'},
}


def verify_donation_docs():
    guide = (ROOT / 'SUPPORT.md').read_text(encoding='utf-8')
    readme = (ROOT / 'README.md').read_text(encoding='utf-8')
    assert '(SUPPORT.md)' in readme and 'sonjoo donate' not in readme
    assert 'equivalent of **$5**. **Even $1 matters.**' in guide
    assert guide.count('## ') == len(WALLETS)
    for name, (assets, fee, recipient) in WALLETS.items():
        section = guide.split(f'## {name} Mainnet\n')[1].split('\n## ')[0]
        assert recipient not in readme and guide.count(recipient) == 1
        assert f'**{assets}** · Network fee in **{fee}**' in section
        assert f'```text\n{recipient}\n```' in section
        assert f'](docs/site/public/donations/{name.lower()}.svg)' in section
        for token in TOKEN_IDS.get(name, {}).values():
            assert token not in guide


def verify_donation_instructions(cli, request, target):
    verify_donation_docs()
    terminal = cli(['donate']).stdout
    page = request('/donate')[0].decode('utf-8')
    assert 'equivalent of $5' in terminal and 'Even $1 matters' in terminal
    shared_intro, wallets = page.split('<div class="donation-methods">', 1)
    assert shared_intro.index('<strong>Even $1 matters.</strong>') < shared_intro.index('equivalent of <strong>$5</strong>.')
    assert 'Donations are optional.' in shared_intro and 'fee may exceed a small donation' in shared_intro
    assert 'Donations are optional' in terminal and '{{' not in wallets
    assert 'Network fee in ETH\nChain ID 1\n' in terminal
    assert wallets.count('<section ') == len(WALLETS)
    for name, (assets, fee, recipient) in WALLETS.items():
        key = name.lower()
        card = wallets.split(f'aria-labelledby="wallet-{key}"')[1].split('</section>')[0]
        assert f'{name} Mainnet · {assets}\nRecipient wallet\n{recipient}\nNetwork fee in {fee}' in terminal
        assert terminal.count(recipient) == wallets.count(recipient) == 1
        assert f'>{name} Mainnet</h2><p>{assets}</p>' in card and f'Network fee in <strong>{fee}</strong>' in card
        assert f'id="{key}-recipient" dir="ltr">{recipient}</code>' in card
        assert f'data-copy-address="{key}-recipient"' in card
        assert f'src="/workbench/{key}.svg"' in card
        assert request(f'/workbench/{key}.svg')[0] == (ROOT / f'docs/site/public/donations/{key}.svg').read_bytes()
        for label, token in TOKEN_IDS.get(name, {}).items():
            assert token not in terminal and wallets.count(token) == 1
            assert f'{label}<code dir="ltr">{token}</code>' in card.split('<details>')[1].split('</details>')[0]
    assert request('/license?format=text')[0] == (ROOT / 'LICENSE').read_bytes()
    license_page = request('/license', headers={'Accept': 'text/html'})[0].decode('utf-8')
    assert '<h1>MIT License</h1>' in license_page
    for html in (license_page, page, request('/run')[0].decode('utf-8')):
        assert 'href="/third-party-notices"' not in html
    request('/third-party-notices', status=404, headers={'Accept': 'text/html'})
    request('/third-party-notices?format=text', status=404)
    audit = ['audit', target, '--categories', 'core', '--no-save', '--fail-under', '0']
    piped = cli(audit + ['--format', 'console'])
    assert 'sonjoo donate' not in piped.stdout + piped.stderr
    structured = cli(audit + ['--format', 'json'])
    assert json.loads(structured.stdout)['url'] == target
    assert 'sonjoo donate' not in structured.stdout + structured.stderr


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--playwright', action='store_true')
    parser.add_argument('--output', type=pathlib.Path, default=ROOT / 'parity-artifacts')
    parser.add_argument('--browser-group', choices=('dashboard', 'reports'), help='Run one Playwright group (default: both)')
    args = parser.parse_args()
    if args.browser_group and not args.playwright:
        parser.error('--browser-group requires --playwright')
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='seo-workflow-') as tmp:
        target_port=port();api_port=port();base=f'http://127.0.0.1:{api_port}';target=f'http://127.0.0.1:{target_port}/healthy';env=dict(os.environ,SONJOO_HOME=tmp,BROWSER='none');processes=[];logs=[]
        if args.playwright and env.get('CHROMIUM_PATH'):
            env.setdefault('SONJOO_CHROMIUM', env['CHROMIUM_PATH'])
        try:
            for name,command,cwd in [('fixtures',[sys.executable,str(ROOT/'tests/fixtures/sites.py'),'--port',str(target_port)],ROOT),('rust',[str(ROOT/'target/debug/sonjoo'),'serve','--port',str(api_port),'--no-open'],ROOT)]:
                log=open(args.output/f'{name}-server.log','w');logs.append(log);processes.append(subprocess.Popen(command,cwd=cwd,env=env,stdout=log,stderr=log))
            wait(target,processes[0]);wait(base,processes[1]);checks=[]
            binary = str(ROOT / 'target/debug/sonjoo')
            # Report suites create their own audits. Run the shared API and CLI checks once.
            if args.browser_group != 'reports':
                token = json.loads((pathlib.Path(tmp) / 'serve.json').read_text())['token']
                def request(path,method='GET',body=None,status=200,headers=None,auth=True):
                    h={'X-Sonjoo-Token':token} if auth else {}
                    if body is not None:h['Content-Type']='application/json';body=json.dumps(body).encode()
                    h.update(headers or {});req=urllib.request.Request(base+path,data=body,headers=h,method=method)
                    try:r=urllib.request.urlopen(req,timeout=120);data=r.read();actual=r.status;rh=r.headers
                    except urllib.error.HTTPError as e:data=e.read();actual=e.code;rh=e.headers
                    assert actual==status,(path,actual,status,data[:500]);return (json.loads(data) if 'application/json' in rh.get('Content-Type','') else data),rh
                inbox = pathlib.Path(tmp) / 'log-input'
                inbox.mkdir()
                (inbox / 'access.log').write_text('8.8.8.8 - - [10/Oct/2000:13:55:36 -0700] "GET /private-entry?token=SECRET HTTP/1.1" 200 12 "-" "Googlebot/2.1"\n')
                (inbox / 'links.csv').write_text('URL,links,note\nhttps://site.test/private-entry?token=SECRET,7,PRIVATE\nhttps://site.test/absent,0,-\n')
                request('/api/sheets', 'POST', {'action':'status'}, status=401, auth=False)
                request('/api/logs', 'POST', {'action':'list'}, status=401, auth=False)
                assert request('/api/logs', 'POST', {'action':'list'})[0] == {'projects': []}
                request('/api/logs', 'POST', {'project':'fixture','action':'coverage'}, status=401, auth=False)
                request('/api/logs', 'POST', {'project':'fixture','action':'dataset','dataset':{'name':'bad','file':'../serve.json'}}, status=400)
                request('/api/logs', 'POST', {'project':'fixture','action':'status'}, status=401, auth=False)
                request('/api/logs', 'POST', {'project':'fixture','action':'import','files':['../serve.json']}, status=400)
                request('/api/logs', 'POST', {'project':'fixture','action':'delete'}, status=400)
                checks.append('Log imports require authentication, inbox filenames and explicit deletion confirmation')
                # Finish an HTTP import, then change the project before the first HTTP poll.
                request('/api/logs', 'POST', {'project':'shared','action':'import','files':['access.log']})
                log_cli = [ROOT / 'target/debug/sonjoo', 'logs']
                deadline = time.monotonic() + 10
                while True:
                    result = subprocess.run([*log_cli, 'status', 'shared'], env=env, capture_output=True, timeout=10)
                    if result.returncode == 0:
                        assert json.loads(result.stdout)['events'] == 1
                        break
                    assert time.monotonic() < deadline, result.stderr
                    time.sleep(.05)
                subprocess.run([*log_cli, 'delete', 'shared', '--confirm'], env=env, check=True, capture_output=True, timeout=10)
                error,_ = request('/api/logs', 'POST', {'project':'shared','action':'status'}, status=400)
                assert 'Unknown log project' in error['error']['message'], error
                checks.append('HTTP status reflects CLI deletion after a completed import')
                request('/api/info',status=401,auth=False);checks.append('API rejects missing token')
                request('/api/info',headers={'X-Sonjoo-Token':'wrong'},status=401);checks.append('API rejects wrong token')
                request('/api/info',headers={'Origin':'https://attacker.example'},status=403);request('/api/info',headers={'Host':'attacker.example'},status=403);request('/',headers={'Sec-Fetch-Dest':'iframe'},status=403);checks.append('Origin, Host and frame guards reject cross-origin requests')
                info,_=request('/api/info');assert info['name']=='Sonjoo' and info['ruleCount']==402 and info['categoryCount']==20;assert isinstance(info['capabilities']['browserRender'],bool);checks.append('Product name, 402-rule registry, 20 categories and honest capabilities')
                request('/api/audits?limit=0',status=400);request('/api/runs','POST',{'url':'file:///etc/passwd'},status=400);request('/api/runs','POST',{'url':target,'maxpages':5},status=400);request('/api/runs','POST',{'url':target,'timeout':1},status=400);checks.append('Invalid URLs, unknown options and out-of-range limits reject')
                for categories in [['unknown-category'], ['core', 'unknown-category']]:
                    error,_=request('/api/runs','POST',{'url':target,'categories':categories},status=400)
                    assert 'unknown-category' in error['error']['message']
                    assert request('/api/runs/current')[0]['run'] is None
                checks.append('Unknown category IDs reject the request without starting an audit')
                for path, expected in [('/missing-audit-entry', 'http-error'), ('/robots.txt', 'non-html')]:
                    started,_=request('/api/runs','POST',{'url':f'http://127.0.0.1:{target_port}{path}','crawl':True,'maxPages':1,'save':True,'timeout':1000},status=202)
                    deadline=time.monotonic()+20
                    while time.monotonic()<deadline:
                        state,_=request(f'/api/runs/{started["runId"]}')
                        if state['status']!='running':break
                        time.sleep(.05)
                    assert state['status']=='error' and state['error']['code']==expected, state
                    assert state['auditId'] is None
                checks.append('Crawl audits refuse HTTP error and non-HTML entry pages before scoring or saving')
                ids=[]
                for save in [True,True,False]:
                    started,_=request('/api/runs','POST',{'url':target,'save':save,'timeout':1000,**({'categories':['core']} if not save else {})},status=202);run_id=started['runId']
                    deadline=time.monotonic()+180
                    while time.monotonic()<deadline:
                        state,_=request(f'/api/runs/{run_id}')
                        if state['status']!='running':break
                        time.sleep(.05)
                    assert state['status']=='complete',state
                    result,_=request(f'/api/runs/{run_id}/result')
                    categories=result['result']['categoryResults']
                    if save:assert sum(len(c['results']) for c in categories)==402
                    else:
                        assert result['result']['run']['scoringVersion'] == 11
                        assert [c['categoryId'] for c in categories] == ['core', 'mobile']
                        core, mobile = categories
                        assert len(core['results']) == 27 and not mobile['results']
                        assert mobile['score'] is not None, 'The Core viewport rule contributes to Mobile'
                    if save:ids.append(state['auditId'])
                    else:
                        assert state['auditId'] is None
                        saved,_=request(f'/api/runs/{run_id}/save','POST',{},status=200);ids.append(saved['auditId']);request(f'/api/runs/{run_id}/save','POST',{},status=404)
                checks.append('Three URL-to-report audits, saved and unsaved/retry-save workflows')
                detail,_=request(f'/api/audits/{ids[0]}');assert detail['audit']['auditId']==ids[0]
                for fmt in ['html','markdown','json','llm']:
                    output,headers=request(f'/api/audits/{ids[0]}/export?format={fmt}');assert 'attachment;' in headers['Content-Disposition'];assert output
                checks.append('HTML, Markdown, JSON, LLM downloads')
                compare,_=request(f'/api/audits/{ids[1]}/compare?against={ids[0]}');assert compare['current']['auditId']==ids[1] and compare['previous']['auditId']==ids[0]
                domains,_=request('/api/domains');assert domains[0]['auditCount']==3
                pages,_=request(f'/api/audits/{ids[0]}/rules/core-title-present/pages');assert pages['total']==1
                checks.append('Persistence, comparison, domain history and per-rule page evidence')
                request(f'/api/audits/{ids[2]}','DELETE',status=204);request(f'/api/audits/{ids[2]}',status=404);checks.append('Delete removes the selected saved audit')
                def cli(arguments,code=0):
                    completed=subprocess.run([binary,*arguments],cwd=tmp,env=env,capture_output=True,text=True,timeout=120)
                    assert completed.returncode==code,(arguments,completed.returncode,completed.stdout[-400:],completed.stderr[-400:])
                    return completed
                assert 'Sonjoo' in cli(['--help']).stdout;cli(['audit','file:///etc/passwd','--no-save'],2);cli(['audit',target,'--categories','invalid','--no-save'],2)
                console_path = pathlib.Path(tmp) / 'exports' / 'audit.txt'
                cli(['audit', target, '--categories', 'core', '--no-save', '--fail-under', '0',
                     '--format', 'console', '--output', str(console_path)])
                console_report = console_path.read_text(encoding='utf-8')
                assert 'SONJOO SEO AUDIT REPORT' in console_report
                assert '127.0.0.1' in console_report and 'sonjoo donate' not in console_report
                checks.append('CLI console audit writes the requested report file')
                explicit_config = pathlib.Path(tmp) / 'explicit.toml'
                explicit_config.write_text('[project]\nname = "CLI workflow test"\n', encoding='utf-8')
                for mode in ('--list', 'show'):
                    effective = json.loads(cli(['config', mode, '--json', '--config', str(explicit_config)]).stdout)
                    assert effective['project']['name'] == 'CLI workflow test'
                invalid = cli(['config', '--list', '--json', '--config', str(explicit_config.with_suffix('.missing'))], 2)
                assert json.loads(invalid.stdout)['error'] is True
                checks.append('CLI config listing honors the requested config file and emits machine-readable JSON')
                gated=cli(['audit',f'{target}?remove-title=1','--no-save','--timeout','1000','--fail-under','100','--format','json'],1)
                assert json.loads(gated.stdout)['gate']['exitCode']==1
                explained=json.loads(cli(['explain','core-title-present','--json']).stdout);assert explained['id']=='core-title-present'
                crawled=cli(['crawl',target,'--max-pages','1']);assert '1' in crawled.stdout and 'crawl' in crawled.stdout.lower()
                analyzed=json.loads(cli(['analyze','--latest','--json','--no-save','--fail-under','70'],1).stdout)
                assert analyzed['crawledPages']==1 and sum(len(c['results']) for c in analyzed['categoryResults'])==402
                assert analyzed['scoreReliability']['state']=='incomplete'
                assert analyzed['gate']['exitCode']==1 and analyzed['gate']['scoreGateApplied'] is False
                assert any(row['url'] == target and row['status'] == 200
                           for row in analyzed['extras']['crawlIndex']['rows'])
                history=json.loads(cli(['report','--list','--format','json']).stdout);assert len(history)==2
                saved_report = json.loads(cli(['report', ids[0], '--format', 'json']).stdout)['result']
                assert saved_report['ruleCoverage'] == detail['result']['ruleCoverage']
                assert saved_report['reportSummary'] == detail['result']['reportSummary']
                coverage = saved_report['ruleCoverage']
                counts = f"{coverage['catalogSize']} catalog rules · {coverage['selectedRules']} selected · {coverage['measuredResults']} measured results"
                assert counts in cli(['report', ids[0]]).stdout
                compared=json.loads(cli(['compare','127.0.0.1','--json']).stdout);assert compared['current'] and compared['previous']
                checks.append('CLI help, invalid options/URLs, CI exit1, explain, stored crawl/analyze, report and compare')
                verify_audit_brief(cli, pathlib.Path(tmp), target)
                checks.append('CLI brief reports, full detail, failed gates and recorded crawl limits')
                verify_rule_reporting(cli, pathlib.Path(tmp), target, info['ruleCount'])
                checks.append('Audit and analysis enforce only configured gates and honor explicit zero overrides')
                checks.append('Controlled title removal preserves findings, coverage and scoring across CLI JSON, HTML and stored crawl analysis. Disabled llms.txt checks suppress probes.')
                verify_donation_instructions(cli, request, target)
                checks.append('Donation instructions and recipient match across CLI, dashboard and docs. Piped and JSON audits stay clear of donation invitations.')
                if args.playwright:
                    rendering = {'ready_selector': '#root h1', 'settle_ms': 0, 'timeout_ms': 10000}
                    started, _ = request('/api/runs', 'POST', {
                        'url': target.removesuffix('/healthy') + '/js-shell', 'save': False,
                        'measureCwv': True, 'config': {
                            'crawler': {'rendering': rendering}, 'rules': {'enable': ['js-rendered-content']},
                        },
                    }, status=202)
                    run_path = f"/api/runs/{started['runId']}"
                    deadline = time.monotonic() + 30
                    while time.monotonic() < deadline:
                        state, _ = request(run_path)
                        if state['status'] != 'running':
                            break
                        time.sleep(.05)
                    assert state['status'] == 'complete', state
                    report, _ = request(run_path + '/result')
                    profile = report['result']['run']['renderingProfile']
                    assert profile['readySelector'] == '#root h1' and profile['comparableLabMetrics'] is False
                    findings, _ = request(run_path + '/rules/js-rendered-content/pages')
                    evidence, = findings['pages']
                    assert evidence['details']['addedBlocks'] >= 2 and evidence['details']['captureState'] == 'complete'
                    checks.append('HTTP API retains custom readiness and rendered content evidence')
            if args.playwright:
                pw_env = dict(env, BASE_URL=base, TARGET_URL=target)
                discovery_port = port()
                discovery_url = f'http://127.0.0.1:{discovery_port}/discovery'
                discovery_log = open(args.output / 'discovery-fixture.log', 'w')
                logs.append(discovery_log)
                discovery_fixture = subprocess.Popen(
                    [sys.executable, str(ROOT / 'tests/fixtures/sites.py'), '--port', str(discovery_port), '--discovery'],
                    cwd=ROOT, env=env, stdout=discovery_log, stderr=discovery_log,
                )
                processes.append(discovery_fixture)
                wait(discovery_url, discovery_fixture)
            if args.playwright and args.browser_group in (None, 'dashboard'):
                subprocess.run(
                    ['node', 'tests/tools.mjs'], cwd=ROOT, env=pw_env, check=True, timeout=30,
                )
                subprocess.run(
                    ['node', 'tests/browser/signin.mjs'], cwd=ROOT, env=pw_env, check=True, timeout=45,
                )
                checks.append('Isolated browser sign-in, expiry, scoped responses and reauthentication')
                subprocess.run(
                    ['node', 'tests/browser/dashboard.mjs'], cwd=ROOT,
                    env=pw_env, check=True, timeout=180,
                )
                checks.append('Browser dashboard: shared navigation, keyboard focus, appearance, responsive layouts, and support')
                subprocess.run(
                    ['node', 'tests/browser/scoring.mjs'], cwd=ROOT,
                    env=dict(pw_env, SCORING_TEST_DATABASE=str(pathlib.Path(tmp) / 'audits.db'),
                             SCORING_TEST_PYTHON=sys.executable), check=True, timeout=180,
                )
                checks.append('Browser scoring models: evidence-only setup, findings and exports, audit health, versioned comparisons, history, mobile, and accessibility')
                verify_discovery_cli(cli, pathlib.Path(tmp), discovery_url)
                checks.append('CLI discovery honors crawler configuration, and stored crawl analysis retains both discovery sources and capped coverage')
                subprocess.run(
                    ['node', 'tests/browser/discovery.mjs'], cwd=ROOT,
                    env=dict(pw_env, DISCOVERY_URL=discovery_url), check=True, timeout=180,
                )
                checks.append('Browser URL discovery: conservative defaults, both sources, cap and unmeasured coverage, rerun settings, saved report, URL evidence, and filtered CSV')
                subprocess.run(
                    ['node', 'tests/browser/inventory.mjs'], cwd=ROOT,
                    env=pw_env, check=True, timeout=180,
                )
                checks.append('Browser page inventory: saved evidence, search and filters, sort and pagination, column preferences and resize, CSV, keyboard, mobile, and bounded 10,000-row navigation')
                subprocess.run(
                    ['node', 'tests/browser/captures.mjs'], cwd=ROOT, env=pw_env, check=True, timeout=180,
                )
                checks.append('Private HTML and viewport captures, mobile layout, local lab evidence and deletion')
                subprocess.run(
                    ['node', 'tests/browser/url-detail.mjs'], cwd=ROOT,
                    env=dict(pw_env, URL_DETAIL_SCREENSHOTS=str(args.output.resolve())), check=True, timeout=180,
                )
                checks.append('Browser URL detail: saved and retained reports, exact variants, graph and evidence, Fix queue, no website replay, mobile, keyboard, and accessibility')
                subprocess.run(
                    ['node', 'tests/browser/validation.mjs'], cwd=ROOT,
                    env=dict(pw_env, VALIDATION_SCREENSHOTS=str(args.output.resolve())), check=True, timeout=180,
                )
                checks.append('Browser fix validation: exact URL re-audit, linked scope, coverage loss, original evidence, saved history, keyboard, mobile, and accessibility')
                subprocess.run(
                    ['node', 'tests/browser/actionable.mjs'], cwd=ROOT,
                    env=dict(pw_env, ACTIONABLE_SCREENSHOTS=str(args.output.resolve())), check=True, timeout=180,
                )
                checks.append('Browser repair queue, shared evidence, profile priorities and CI policy')
            if args.playwright and args.browser_group in (None, 'reports'):
                workspace_home = pathlib.Path(tmp) / 'workspace'
                workspace_home.mkdir()
                workspace_port = port()
                workspace_url = f'http://127.0.0.1:{workspace_port}'
                workspace_env = dict(pw_env, SONJOO_HOME=str(workspace_home), BASE_URL=workspace_url)
                workspace_log = open(args.output / 'workspace-server.log', 'w')
                logs.append(workspace_log)
                workspace_server = subprocess.Popen(
                    [binary, 'serve', '--port', str(workspace_port), '--no-open'],
                    cwd=ROOT, env=workspace_env, stdout=workspace_log, stderr=workspace_log,
                )
                processes.append(workspace_server)
                wait(workspace_url, workspace_server)
                subprocess.run(
                    ['node', 'tests/browser/workspace.mjs'], cwd=ROOT,
                    env=workspace_env, check=True, timeout=180,
                )
                checks.append('SEO workspace: audit setup, live activity, reports, URL evidence and CSV, comparisons, sites, schedules, recovery, and mobile accessibility')
                profile_home = pathlib.Path(tmp) / 'profiles'
                profile_home.mkdir()
                profile_port = port()
                profile_url = f'http://127.0.0.1:{profile_port}'
                profile_env = dict(
                    pw_env, SONJOO_HOME=str(profile_home), BASE_URL=profile_url,
                    SECOND_TARGET_URL=discovery_url,
                    PROFILE_TEST_DATABASE=str(profile_home / 'audits.db'),
                    PROFILE_TEST_PYTHON=sys.executable,
                    PROFILE_SCREENSHOTS=str(args.output.resolve()),
                )
                profile_log = open(args.output / 'profile-server.log', 'w')
                logs.append(profile_log)
                profile_server = subprocess.Popen(
                    [binary, 'serve', '--port', str(profile_port), '--no-open'],
                    cwd=ROOT, env=profile_env, stdout=profile_log, stderr=profile_log,
                )
                processes.append(profile_server)
                wait(profile_url, profile_server)
                subprocess.run(
                    ['node', 'tests/browser/profiles.mjs'], cwd=ROOT,
                    env=profile_env, check=True, timeout=180,
                )
                checks.append('Browser crawl profiles: exact site origins, persistence, one-off overrides, frozen replay, scheduled profile runs, keyboard, mobile, and accessibility')
                subprocess.run(
                    ['node', 'tests/browser/exports.mjs'], cwd=ROOT,
                    env=dict(pw_env, EXPORT_ARTIFACTS=str((args.output / 'professional-exports').resolve()),
                             EXPORT_TEST_PYTHON=sys.executable),
                    check=True, timeout=180,
                )
                checks.append('Browser professional exports: saved and retained XLSX, client and branded PDF, scored issues and advisory evidence, filtered inventory, mobile and keyboard')
                subprocess.run(
                    ['node', 'tests/browser/architecture.mjs'], cwd=ROOT,
                    env=dict(pw_env, ARCHITECTURE_DATABASE=str(pathlib.Path(tmp) / 'audits.db'),
                             ARCHITECTURE_PYTHON=sys.executable,
                             ARCHITECTURE_SCREENSHOTS=str((args.output / 'site-architecture').resolve())),
                    check=True, timeout=180,
                )
                checks.append('Browser site architecture: recorded links and depth, URL discovery filters, evidence navigation, keyboard, mobile, and a bounded 10,000-URL graph')
                subprocess.run(
                    ['node', 'tests/browser/extraction.mjs'], cwd=ROOT,
                    env=dict(pw_env, EXTRACTION_PYTHON=sys.executable,
                             EXTRACTION_ARTIFACTS=str((args.output / 'custom-extraction').resolve())),
                    check=True, timeout=180,
                )
                checks.append('Browser custom extraction: profile editing and reuse, local preview, fetched and rendered sources, per-URL evidence, CSV/XLSX/JSON, keyboard and mobile')
                subprocess.run(
                    [sys.executable, '-B', 'scripts/verify_crawl_profiles.py'], cwd=ROOT,
                    env=dict(pw_env, SONJOO_BIN=str(binary)), check=True, timeout=180,
                )
                checks.append('Scoped HTTP and Chromium, proxy authentication, script isolation, authorized interactions and robots simulation')
                model11_port = port()
                model11_url = f'http://127.0.0.1:{model11_port}'
                model11_log = open(args.output / 'model11-fixture.log', 'w')
                logs.append(model11_log)
                model11_fixture = subprocess.Popen(
                    [sys.executable, str(ROOT / 'tests/fixtures/model11_site.py'), '--port', str(model11_port)],
                    cwd=ROOT, env=env, stdout=model11_log, stderr=model11_log,
                )
                processes.append(model11_fixture)
                wait(f'{model11_url}/healthy/', model11_fixture)
                subprocess.run(
                    ['node', 'tests/browser/model11.mjs'], cwd=ROOT,
                    env=dict(pw_env, MODEL11_URL=model11_url,
                             MODEL11_SCREENSHOTS=str((args.output / 'model11').resolve())),
                    check=True, timeout=180,
                )
                checks.append('Browser audit health: model 11 repair counterfactuals, intentional exclusions, blocked entry, saved and retained parity, partial coverage in dashboard and XML')
            report={'ok':True,'checks':checks};(args.output/'workflows.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report),flush=True)
        finally:
            for p in reversed(processes):
                p.terminate()
                try:p.wait(timeout=5)
                except subprocess.TimeoutExpired:p.kill();p.wait()
            for log in logs:log.close()
if __name__=='__main__':main()
