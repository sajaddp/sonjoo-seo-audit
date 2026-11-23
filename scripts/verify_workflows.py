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
def main():
    parser=argparse.ArgumentParser();parser.add_argument('--reference',type=pathlib.Path);parser.add_argument('--playwright',action='store_true');parser.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts');args=parser.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='seo-workflow-') as tmp:
        target_port=port();api_port=port();base=f'http://127.0.0.1:{api_port}';target=f'http://127.0.0.1:{target_port}/healthy';env=dict(os.environ,SEO_AUDIT_HOME=tmp,SEOMATOR_HOME=str(pathlib.Path(tmp)/'upstream'),BROWSER='none');processes=[];logs=[]
        try:
            for name,command,cwd in [('fixtures',[sys.executable,str(ROOT/'tests/fixtures/sites.py'),'--port',str(target_port)],ROOT),('rust',[str(ROOT/'target/debug/seo-audit-with-rust'),'serve','--port',str(api_port),'--no-open'],ROOT)]:
                log=open(args.output/f'{name}-server.log','w');logs.append(log);processes.append(subprocess.Popen(command,cwd=cwd,env=env,stdout=log,stderr=log))
            wait(target,processes[0]);wait(base,processes[1]);token=json.loads((pathlib.Path(tmp)/'serve.json').read_text())['token'];checks=[]
            def request(path,method='GET',body=None,status=200,headers=None,auth=True):
                h={'X-SEOmator-Token':token} if auth else {}
                if body is not None:h['Content-Type']='application/json';body=json.dumps(body).encode()
                h.update(headers or {});req=urllib.request.Request(base+path,data=body,headers=h,method=method)
                try:r=urllib.request.urlopen(req,timeout=120);data=r.read();actual=r.status;rh=r.headers
                except urllib.error.HTTPError as e:data=e.read();actual=e.code;rh=e.headers
                assert actual==status,(path,actual,status,data[:500]);return (json.loads(data) if 'application/json' in rh.get('Content-Type','') else data),rh
            request('/api/info',status=401,auth=False);checks.append('API rejects missing token')
            request('/api/info',headers={'X-SEOmator-Token':'wrong'},status=401);checks.append('API rejects wrong token')
            request('/api/info',headers={'Origin':'https://attacker.example'},status=403);request('/api/info',headers={'Host':'attacker.example'},status=403);request('/',headers={'Sec-Fetch-Dest':'iframe'},status=403);checks.append('Origin, Host and frame guards reject cross-origin requests')
            info,_=request('/api/info');assert info['ruleCount']==398 and info['categoryCount']==20;assert isinstance(info['capabilities']['browserRender'],bool);checks.append('398-rule registry, 20 categories and honest capabilities')
            request('/api/audits?limit=0',status=400);request('/api/runs','POST',{'url':'file:///etc/passwd'},status=400);request('/api/runs','POST',{'url':target,'maxpages':5},status=400);request('/api/runs','POST',{'url':target,'timeout':1},status=400);checks.append('Invalid URLs, unknown options and out-of-range limits reject')
            ids=[]
            for save in [True,True,False]:
                started,_=request('/api/runs','POST',{'url':target,'save':save,'timeout':1000,**({'categories':['unknown-category']} if not save else {})},status=202);run_id=started['runId']
                deadline=time.monotonic()+180
                while time.monotonic()<deadline:
                    state,_=request(f'/api/runs/{run_id}')
                    if state['status']!='running':break
                    time.sleep(.05)
                assert state['status']=='complete',state
                result,_=request(f'/api/runs/{run_id}/result');assert sum(len(c['results']) for c in result['result']['categoryResults'])==398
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
            binary=str(ROOT/'target/debug/seo-audit-with-rust')
            def cli(arguments,code=0):
                completed=subprocess.run([binary,*arguments],cwd=tmp,env=env,capture_output=True,text=True,timeout=120)
                assert completed.returncode==code,(arguments,completed.returncode,completed.stdout[-400:],completed.stderr[-400:])
                return completed
            cli(['--help']);cli(['audit','file:///etc/passwd','--no-save'],2);cli(['audit',target,'--categories','invalid','--no-save'],2)
            gated=cli(['audit',target,'--no-save','--timeout','1000','--fail-under','100','--format','json'],1)
            assert json.loads(gated.stdout)['gate']['exitCode']==1
            explained=json.loads(cli(['explain','core-title-present','--json']).stdout);assert explained['id']=='core-title-present'
            crawled=cli(['crawl',target,'--max-pages','1']);assert '1' in crawled.stdout and 'crawl' in crawled.stdout.lower()
            analyzed=json.loads(cli(['analyze','--latest','--json','--no-save']).stdout);assert analyzed['crawledPages']==1;assert sum(len(c['results']) for c in analyzed['categoryResults'])==398
            history=json.loads(cli(['report','--list','--format','json']).stdout);assert len(history)==2
            compared=json.loads(cli(['compare','127.0.0.1','--json']).stdout);assert compared['current'] and compared['previous']
            checks.append('CLI help, invalid options/URLs, CI exit1, explain, stored crawl/analyze, report and compare')
            if args.playwright:
                pw_env=dict(env,BASE_URL=base,TARGET_URL=target,CHROMIUM_PATH=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),PLAYWRIGHT_REPORT=str((args.output/'dashboard-rust.json').resolve()),PLAYWRIGHT_DETAIL=str((args.output/'dashboard-rust-detail.json').resolve()))
                subprocess.run(['node','tests/dashboard.mjs'],cwd=ROOT,env=pw_env,check=True,timeout=240);checks.append('Playwright native dashboard URL entry → report → 4 exports → reload → history')
                if args.reference:
                    upstream_port=port();upstream_base=f'http://127.0.0.1:{upstream_port}';log=open(args.output/'upstream-server.log','w');logs.append(log);upstream=subprocess.Popen(['node','dist/cli.js','serve','--port',str(upstream_port),'--no-open'],cwd=args.reference,env=env,stdout=log,stderr=log);processes.append(upstream);wait(upstream_base,upstream)
                    subprocess.run(['node','tests/dashboard.mjs'],cwd=ROOT,env=dict(pw_env,BASE_URL=upstream_base,EXPECT_RUST='false',PLAYWRIGHT_REPORT=str((args.output/'dashboard-reference.json').resolve()),PLAYWRIGHT_DETAIL=str((args.output/'dashboard-reference-detail.json').resolve())),check=True,timeout=240);checks.append('Playwright reference dashboard same URL-to-report/export workflow')
            report={'ok':True,'checks':checks};(args.output/'workflows.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report),flush=True)
        finally:
            for p in reversed(processes):
                p.terminate()
                try:p.wait(timeout=5)
                except subprocess.TimeoutExpired:p.kill();p.wait()
            for log in logs:log.close()
if __name__=='__main__':main()
