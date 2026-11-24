#!/usr/bin/env python3
"""Same-site differential acceptance for runtime/configuration/rendered edge cases.
Raw reports and every difference are retained. Only live timings, Chromium-generated
IDs and random 404 probe suffixes can be classified as variable observations.
"""
import argparse, gzip, importlib.util, json, os, pathlib, re, socket, subprocess, sys, tempfile, threading, time, urllib.request
from http.server import ThreadingHTTPServer
ROOT=pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'scripts'))
from parity import indexed, expected_dynamic_difference, run_cli
spec=importlib.util.spec_from_file_location('fixture_sites',ROOT/'tests/fixtures/sites.py');sites=importlib.util.module_from_spec(spec);spec.loader.exec_module(sites)

def variable_reading(rule_id,a,b):
    if expected_dynamic_difference(rule_id,a,b):return True
    if rule_id not in {'cwv-fcp','cwv-lcp','cwv-ttfb','cwv-tbt','cwv-inp'} or a is None or b is None:return False
    def normalized(row):
        import copy
        row=copy.deepcopy(row);row['message']=re.sub(r'\b[0-9]+(?:\.[0-9]+)?(?:ms|s)\b','<elapsed>',row.get('message',''))
        for key in ['value','valueFormatted']:
            if key in row.get('details',{}):row['details'][key]='<elapsed>'
        return row
    return normalized(a)==normalized(b)
def intentional_improvement(rule_id,a,b):
    if rule_id!='cwv-inp' or a is None or b is None:return False
    return (all(a.get(k)==b.get(k) for k in ['ruleId','status','score','weight','reason','advisory'])
        and a['status']=='not-measured' and a.get('weight')==0 and 'value' not in a.get('details',{})
        and b.get('details',{}).get('synthetic') is True and isinstance(b['details'].get('value'),(int,float)) and b['details']['value']>=0
        and a.get('details',{}).get('pageUrl')==b['details'].get('pageUrl'))

class Handler(sites.Handler):
    def do_GET(self,head=False):
        from urllib.parse import urlsplit
        path=urlsplit(self.path).path; origin=f'http://127.0.0.1:{self.server.server_port}'
        if not path.startswith('/advanced/'):
            return super().do_GET(head)
        status=200;headers={};html=sites.page(self.server.server_port,path)
        key=path.rsplit('/',1)[-1]
        if key=='headers':
            headers={'X-Robots-Tag':'googlebot: noindex, nofollow','Link':f'<{origin}/healthy>; rel="canonical"','Content-Security-Policy':"default-src 'self'; frame-ancestors 'none'",'Set-Cookie':'session=redacted; Secure; HttpOnly; SameSite=Lax'}
            html=html.replace('</head>','<meta name="googlebot" content="noarchive"><link rel="canonical" href="/healthy"></head>')
        elif key=='unicode':
            html='<!doctype html><html lang="fa"><head><title>راهنمای آزمون 🌍</title><meta name="description" content="'+('نمونه ' * 25)+'"><link rel="canonical" href="?b=2&amp;a=1"><script type="application/ld+json">{"@type":"Article","headline":"🌍",}</script></head><body><h1>راهنمای آزمون</h1><p>'+('محتوای قابل بررسی ' * 120)+'</p></body></html>'
        elif key=='network':
            html=html.replace('</main>','<img src="/missing.png"><a href="/advanced/hop1">Redirect path</a><a href="/advanced/gone">Gone article</a><a href="http://localhost:1/blocked">Blocked external service</a></main>').replace('</head>',f'<meta property="og:image" content="{origin}/image.png"><link rel="alternate" media="only screen and (max-width: 640px)" href="/healthy"></head>')
        elif key=='hop1':status=301;headers={'Location':'/advanced/hop2'};html='Moved'
        elif key=='hop2':status=302;headers={'Location':'/advanced/hop3'};html='Moved'
        elif key=='hop3':status=307;headers={'Location':'/healthy'};html='Moved'
        elif key=='gone':status=410;html='<title>Gone</title><h1>Gone</h1>'
        elif key=='soft404':html='<title>Resource unavailable</title><h1>Resource unavailable</h1><p>This item has vanished.</p>'
        elif key=='custom':html=html.replace('</main>','<span class="sku">A1</span><span class="sku">B2</span><p>Price: 9.99. Old brand.</p></main>')
        elif key=='crawl':html=html.replace('</main>',''.join(f'<a href="/advanced/{x}">{x}</a>' for x in ['duplicate-a','duplicate-b','gone','hop1'])+'</main>')
        elif key.startswith('duplicate-'):html=sites.page(self.server.server_port,'/advanced/duplicate-a').replace('</main>','<p>'+('shared guide with duplicate paragraphs '*15)+'</p></main>')
        elif key=='render':html=html.replace('</main>','<button id="go">Show content</button><div id="dynamic"></div><script>document.title="Rendered audit title";document.querySelector("#dynamic").innerHTML="<h2>Content added by JavaScript</h2><p>Measured rendered content.</p>";document.querySelector("#go").onclick=()=>document.body.dataset.clicked="yes";</script></main>')
        data=html.encode()
        if key=='gzip':data=gzip.compress(data,mtime=0);headers['Content-Encoding']='gzip'
        self.send_response(status);self.send_header('Content-Type','text/html; charset=utf-8');self.send_header('Content-Length',str(len(data)));self.send_header('Cache-Control','public, max-age=3600');self.send_header('X-Content-Type-Options','nosniff');self.send_header('Referrer-Policy','strict-origin-when-cross-origin')
        for k,v in headers.items():self.send_header(k,v)
        self.end_headers()
        if not head:self.wfile.write(data)

def main():
    ap=argparse.ArgumentParser();ap.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');ap.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/extended');ap.add_argument('--chromium',type=pathlib.Path);ap.add_argument('--scenario',action='append');args=ap.parse_args()
    out=args.output.resolve();out.mkdir(parents=True,exist_ok=True);ref=args.reference.resolve();binary=ROOT/'target/debug/seo-audit-with-rust'
    pin=(ROOT/'reference/COMMIT').read_text().strip();assert subprocess.check_output(['git','rev-parse','HEAD'],cwd=ref,text=True).strip()==pin
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);server.handle_error=lambda *_:None;thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();origin=f'http://127.0.0.1:{server.server_port}'
    cases=[('headers','headers',[],''),('unicode','unicode',[],''),('network','network',[],''),('gzip','gzip',[],''),('soft404-options','soft404',[],'[rule_options."technical-soft-404"]\nextra_title_phrases=["Resource unavailable"]\nextra_body_phrases=["has vanished"]\nmin_words=150\n'),('description-options','healthy',[],'[rule_options."core-description-length"]\nmin_length=10\nmax_length=40\n'),('enable-title','network',[],'[rules]\nenable=["core-title-*"]\n'),('disable-network','network',[],'[rules]\ndisable=["links-*","images-*","technical-*"]\n'),('custom','custom',[],'[[custom.search]]\nname="Old brand"\ntext="Old brand"\nexpect="absent"\nfail_ci=true\n[[custom.search]]\nname="Price"\ntext="(?<=Price: )9\\\\.99"\nmatch="regex"\n[[custom.extract]]\nname="SKUs"\nselector=".sku"\nmultiple=true\n'),('override','soft404',[],'[rules.override."core-description-present"]\npriority="high"\nfail_ci=true\n'),('crawl-errors','crawl',['--crawl','--max-pages','6','--concurrency','2'],''),('crawl-filter','crawl',['--crawl','--max-pages','6'],'[crawler]\ninclude=["/advanced/*"]\nexclude=["*gone*","*hop*"]\n'),('near-options','crawl',['--crawl','--max-pages','3'],'[rule_options."content-duplicate-near"]\nwarn_threshold=0.5\nfail_threshold=0.8\ninclude_non_indexable=true\ninclude_paginated=true\n')]
    cases.extend([('fractional-capacity','crawl',['--crawl'],'[crawler]\nmax_pages=1.5\nconcurrency=1.5\nper_host_concurrency=1.5\n[rules]\nenable=[\"core-title-*\"]\n'),('config-upper-bounds','healthy',['--crawl'],'[crawler]\nmax_pages=7500\ntimeout_ms=300000\n[rules]\nenable=[\"core-title-*\"]\n')])
    cases.extend([('advisory-only-category','healthy',[],'[rules]\nenable=[\"core-canonical-fragment\",\"content-*\"]\n'),('advisory-only-crawl','crawl',['--crawl','--max-pages','3'],'[rules]\nenable=[\"core-canonical-fragment\",\"content-*\"]\n')])
    cases.extend([('staging','headers',['--staging'],''),('external-disabled','network',[],'[external_links]\nenabled=false\n'),('selected-categories','healthy',['--categories','technical,core'],'')])
    if args.chromium:
        cases += [('suppressed-mobile','render',['--no-cwv','--mobile','--simulate-interaction'],''),('cwv-last-enabled','render',['--no-cwv','--cwv'],''),('cwv-last-disabled','render',['--cwv','--no-cwv'],''),('implicit-mobile','render',['--mobile'],'')]
        cases += [('render','render',['--render'],''),('mobile','render',['--render','--mobile'],''),('interaction','render',['--render','--simulate-interaction'],''),('render-crawl','crawl',['--crawl','--max-pages','3','--render','--concurrency','2'],'')]
    summary=[];differences=[]
    try:
      with tempfile.TemporaryDirectory(prefix='seo-extended-') as tmp:
        env=dict(os.environ,SEO_AUDIT_HOME=tmp+'/native',SEOMATOR_HOME=tmp+'/reference',SEO_REFERENCE_ROOT=str(ref))
        if args.chromium:
            env.update(SEO_AUDIT_CHROMIUM=str(args.chromium.resolve()),SEO_AUDIT_CHROMIUM_NO_SANDBOX='1',SEO_REFERENCE_CHROMIUM=str(args.chromium.resolve()))
        for name,path,flags,config in cases:
            if args.scenario and name not in args.scenario:continue
            cfg=pathlib.Path(tmp)/(name+'.toml');cfg.write_text(config)
            url=origin+('/healthy' if path=='healthy' else '/advanced/'+path)
            common=['--no-save',*(['--timeout','1000'] if name!='config-upper-bounds' else []),'--format','json','--config',str(cfg),*flags]
            if not any(f in flags for f in ['--render','--cwv','--mobile','--simulate-interaction']):common+=['--no-cwv']
            commands=[['node',*(['--require',str(ROOT/'tests/chromium_preload.cjs')] if args.chromium else []),'dist/cli.js','audit',url,*common], [str(binary),'audit',url,*common]]
            results=[];exits=[]
            for label,cmd,cwd in zip(['reference','native'],commands,[ref,ROOT]):
                output=out/f'{name}-{label}.json';code,result=run_cli([*cmd,'-o',str(output)],cwd,env,output);results.append(result);exits.append(code)
            a,b=results;ai,bi=map(indexed,results);rows=[]
            for key in sorted(ai.keys()|bi.keys()):
                x,y=ai.get(key),bi.get(key);fields=['missing-rule'] if x is None or y is None else [k for k in ['status','score','weight','advisory','reason','message','details','overridden'] if x.get(k)!=y.get(k)]
                if fields:rows.append(dict(scenario=name,ruleId=key[0],pageUrl=key[1],fields=fields,reference=x,native=y,expectedDynamic=variable_reading(key[0],x,y),intentionalImprovement=intentional_improvement(key[0],x,y)))
            for key in sorted((a.keys()|b.keys())-{'categoryResults','timestamp'}):
                if a.get(key)!=b.get(key):rows.append(dict(scenario=name,field=key,reference=a.get(key),native=b.get(key),expectedDynamic=False))
            if [{k:v for k,v in c.items() if k!='results'} for c in a['categoryResults']] != [{k:v for k,v in c.items() if k!='results'} for c in b['categoryResults']]:rows.append(dict(scenario=name,field='categorySummaries',reference=[{k:v for k,v in c.items() if k!='results'} for c in a['categoryResults']],native=[{k:v for k,v in c.items() if k!='results'} for c in b['categoryResults']],expectedDynamic=False))
            category_diffs=[dict(categoryId=c['categoryId'],reference=c['score'],native=next((d['score'] for d in b['categoryResults'] if d['categoryId']==c['categoryId']),None)) for c in a['categoryResults'] if c['score']!=next((d['score'] for d in b['categoryResults'] if d['categoryId']==c['categoryId']),None)]
            item=dict(scenario=name,referenceResults=len(ai),nativeResults=len(bi),statusDifferences=sum(ai.get(k,{}).get('status')!=bi.get(k,{}).get('status') for k in ai.keys()|bi.keys()),referenceScore=a['overallScore'],nativeScore=b['overallScore'],exits=exits,categoryDifferences=category_diffs,differences=len(rows),unexpected=sum(not r['expectedDynamic'] and not r.get('intentionalImprovement',False) for r in rows))
            summary.append(item);differences+=rows;print(json.dumps(item),flush=True)
      report=dict(referenceCommit=pin,scenarios=summary,ruleRows=sum(r['referenceResults'] for r in summary),unexpectedDifferenceRows=sum(not r['expectedDynamic'] and not r.get('intentionalImprovement',False) for r in differences),rawDifferenceRows=len(differences),intentionalImprovementRows=sum(r.get('intentionalImprovement',False) for r in differences),normalizations=['Only live elapsed/request/navigation/paint/event timings; statuses, scores, thresholds and other evidence stay exact.','INP EventTiming fallback is an explicit measured synthetic improvement and remains not-measured/unscored.'])
      (out/'summary.json').write_text(json.dumps(report,indent=2)+'\n');(out/'differences.json').write_text(json.dumps(differences,indent=2)+'\n')
      return int(report['unexpectedDifferenceRows']>0 or any(r['referenceScore']!=r['nativeScore'] or r['exits'][0]!=r['exits'][1] or r['categoryDifferences'] for r in summary))
    finally:server.shutdown();server.server_close();thread.join(timeout=2)
if __name__=='__main__':sys.exit(main())
