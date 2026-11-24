#!/usr/bin/env python3
"""Run both real CLIs on identical fixture sites and retain every rule-level difference.

Use --strict to fail on any remaining parity gap. Network timings/nonces are
reported as differences; they are not silently removed to manufacture a pass.
"""
import argparse, copy, json, os, pathlib, re, subprocess, sys, tempfile, time, urllib.request
ROOT=pathlib.Path(__file__).resolve().parents[1]
SCENARIOS=['healthy','broken','empty','noindex','redirect','js-shell','rich','crawl']

def run_cli(command, cwd, env, output):
    p=subprocess.run(command,cwd=cwd,env=env,text=True,capture_output=True,timeout=180)
    if p.returncode not in (0,1):
        raise RuntimeError(f'{command[0]} failed ({p.returncode}): {p.stdout[-1000:]} {p.stderr[-1000:]}')
    if not output.is_file(): raise RuntimeError(f'Missing report: {output}: {p.stderr[-1000:]}')
    return p.returncode,json.loads(output.read_text())

def indexed(result):
    return {(r['ruleId'],r.get('details',{}).get('pageUrl',result['url'])):r for c in result['categoryResults'] for r in c['results']}

def expected_dynamic_difference(rule_id, a, b):
    if a is None or b is None:return False
    if rule_id not in {'technical-timeout','perf-response-time','technical-404-page'}:return False
    def normalized(row):
        row=copy.deepcopy(row)
        if rule_id in {'technical-timeout','perf-response-time'}:
            row['message']=re.sub(r'\b[0-9]+(?:\.[0-9]+)?ms\b','<elapsed>ms',row.get('message',''))
            if 'responseTimeMs' in row.get('details',{}):row['details']['responseTimeMs']='<elapsed>'
        elif rule_id=='technical-404-page':
            details=row.get('details',{})
            if 'testUrl' in details:details['testUrl']=re.sub(r'/seo-audit-test-nonexistent-page-[a-z0-9]+$', '/seo-audit-test-nonexistent-page-<random>',details['testUrl'])
        return row
    return normalized(a)==normalized(b)

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');parser.add_argument('--binary',type=pathlib.Path,default=ROOT/'target/debug/seo-audit-with-rust');parser.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts');parser.add_argument('--scenarios',nargs='+',default=SCENARIOS);parser.add_argument('--strict',action='store_true');parser.add_argument('--semantic',action='store_true',help='Fail on differences beyond explicitly listed live timing and random404 probe evidence');args=parser.parse_args()
    ref=args.reference.resolve();binary=args.binary.resolve();out=args.output.resolve();out.mkdir(parents=True,exist_ok=True)
    commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ref,text=True).strip();expected=(ROOT/'reference/COMMIT').read_text().strip()
    if commit!=expected:raise RuntimeError(f'Reference commit {commit} differs from pin {expected}')
    import socket
    with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
    server=subprocess.Popen([sys.executable,str(ROOT/'tests/fixtures/sites.py'),'--port',str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
    summary=[];differences=[]
    try:
        for _ in range(100):
            try:urllib.request.urlopen(f'http://127.0.0.1:{port}/healthy',timeout=1);break
            except OSError:time.sleep(.05)
        with tempfile.TemporaryDirectory(prefix='rust-seo-parity-') as home:
            env=dict(os.environ,SEO_AUDIT_HOME=str(pathlib.Path(home)/'rust'),SEOMATOR_HOME=str(pathlib.Path(home)/'reference'))
            for scenario in args.scenarios:
                url=f'http://127.0.0.1:{port}/{scenario}';flags=['--no-cwv','--no-save','--timeout','1000','--format','json'];flags+=['--crawl','--max-pages','4','--concurrency','2'] if scenario=='crawl' else []
                ref_file=out/f'reference-{scenario}.json';rust_file=out/f'rust-{scenario}.json'
                ref_code,a=run_cli(['node','dist/cli.js','audit',url,*flags,'-o',str(ref_file)],ref,env,ref_file)
                rust_code,b=run_cli([str(binary),'audit',url,*flags,'-o',str(rust_file)],ROOT,env,rust_file)
                ai=indexed(a);bi=indexed(b);rows=[]
                for key in sorted(ai.keys()|bi.keys()):
                    x=ai.get(key);y=bi.get(key);fields=[]
                    if x is None or y is None:fields=['missing-rule']
                    else:fields=[k for k in ['status','score','weight','advisory','reason','message','details','overridden'] if x.get(k)!=y.get(k)]
                    if fields:rows.append({'scenario':scenario,'ruleId':key[0],'pageUrl':key[1],'fields':fields,'reference':x,'rust':y,'expectedDynamic':expected_dynamic_difference(key[0],x,y)})
                for field in sorted((a.keys()|b.keys())-{'categoryResults','timestamp'}):
                    if a.get(field)!=b.get(field):rows.append(dict(scenario=scenario,field=field,reference=a.get(field),rust=b.get(field),expectedDynamic=False))
                if [{k:v for k,v in c.items() if k!='results'} for c in a['categoryResults']] != [{k:v for k,v in c.items() if k!='results'} for c in b['categoryResults']]:rows.append(dict(scenario=scenario,field='categorySummaries',reference=[{k:v for k,v in c.items() if k!='results'} for c in a['categoryResults']],rust=[{k:v for k,v in c.items() if k!='results'} for c in b['categoryResults']],expectedDynamic=False))
                status_match=sum(ai[k].get('status')==bi.get(k,{}).get('status') for k in ai)
                r={'scenario':scenario,'url':url,'referenceScore':a['overallScore'],'rustScore':b['overallScore'],'referenceExit':ref_code,'rustExit':rust_code,'referenceResults':len(ai),'rustResults':len(bi),'statusMatches':status_match,'statusDifferences':len(ai)-status_match,'messageMatches':sum(ai[k].get('message')==bi.get(k,{}).get('message') for k in ai),'evidenceMatches':sum(ai[k].get('details')==bi.get(k,{}).get('details') for k in ai),'exactRuleMatches':len(ai)-len(rows),'differenceRows':len(rows),'referenceTopLevelKeys':sorted(a),'rustTopLevelKeys':sorted(b),'categoryScoreDifferences':[{'categoryId':c['categoryId'],'reference':c['score'],'rust':next((d['score'] for d in b['categoryResults'] if d['categoryId']==c['categoryId']),None)} for c in a['categoryResults'] if c['score']!=next((d['score'] for d in b['categoryResults'] if d['categoryId']==c['categoryId']),None)]}
                summary.append(r);differences+=rows;print(json.dumps(r),flush=True)
        report={'referenceCommit':commit,'referenceVersion':'8.0.1','rustVersion':'0.1.0','scenarios':summary,'remainingDifferenceRows':len(differences),'expectedDynamicDifferences':sum(r['expectedDynamic'] for r in differences),'unexpectedDifferenceRows':sum(not r['expectedDynamic'] for r in differences),'scoreAndExitParity':all(r['referenceScore']==r['rustScore'] and r['referenceExit']==r['rustExit'] and not r['categoryScoreDifferences'] and r['referenceResults']==r['rustResults'] for r in summary),'normalizations':['technical-timeout/perf-response-time elapsed milliseconds (status/score/thresholds remain exact)','technical-404-page randomized nonexistent probe URL suffix only']}
        (out/'summary.json').write_text(json.dumps(report,indent=2)+'\n');(out/'differences.json').write_text(json.dumps(differences,indent=2)+'\n')
        if args.strict and differences:return 1
        if args.semantic and (any(not r["expectedDynamic"] for r in differences) or not report["scoreAndExitParity"]):return 1
    finally:server.terminate();server.wait(timeout=5)
    return 0
if __name__=='__main__':sys.exit(main())
