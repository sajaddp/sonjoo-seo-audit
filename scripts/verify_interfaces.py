#!/usr/bin/env python3
"""Execute pinned CLI/API/MCP and bidirectional SQLite/StoredCrawl acceptance."""
import argparse,importlib.util,json,os,pathlib,queue,re,signal,socket,sqlite3,subprocess,tempfile,threading,time,sys,urllib.request,urllib.error
from http.server import ThreadingHTTPServer
ROOT=pathlib.Path(__file__).resolve().parents[1]
def run(command,cwd,env,expected=(0,)):
 p=subprocess.run(list(map(str,command)),cwd=cwd,env=env,text=True,capture_output=True,timeout=90)
 assert p.returncode in expected,(command,p.returncode,p.stdout[-1500:],p.stderr[-1500:])
 return p
def data(p):
 try:return json.loads(p.stdout)
 except Exception:raise AssertionError(p.stdout[-3000:])
def differences(a,b,path=''):
 if type(a)!=type(b):return []if isinstance(a,(int,float))and isinstance(b,(int,float))and a==b else[(path,a,b)]
 if isinstance(a,dict):return[(path+'/'+k,a.get(k),b.get(k))for k in a.keys()^b.keys()]+sum((differences(a[k],b[k],path+'/'+k)for k in a.keys()&b.keys()),[])
 if isinstance(a,list):return[(path+'/length',len(a),len(b))]if len(a)!=len(b)else sum((differences(x,y,path+f'/{i}')for i,(x,y)in enumerate(zip(a,b))),[])
 return []if a==b else[(path,a,b)]
class Mcp:
 def __init__(self,command,cwd,env):
  self.p=subprocess.Popen(list(map(str,command)),cwd=cwd,env=env,text=True,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,bufsize=1);self.q=queue.Queue();self.id=0
  def reader():
   for line in self.p.stdout:
    try:self.q.put(json.loads(line))
    except Exception:self.q.put({'invalid':line})
  threading.Thread(target=reader,daemon=True).start();self.request('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'interface-acceptance','version':'1'}});self.p.stdin.write(json.dumps({'jsonrpc':'2.0','method':'notifications/initialized'})+'\n');self.p.stdin.flush()
 def request(self,method,params):
  self.id+=1;self.p.stdin.write(json.dumps({'jsonrpc':'2.0','id':self.id,'method':method,'params':params})+'\n');self.p.stdin.flush()
  while True:
   value=self.q.get(timeout=40);assert 'invalid'not in value,value
   if value.get('id')==self.id:return value
 def tool(self,name,args):
  value=self.request('tools/call',{'name':name,'arguments':args});assert'result'in value,value;r=value['result'];text=r['content'][0]['text']
  if text.startswith('<seo-audit '):
   nonce=re.search(r' nonce="([0-9a-f]{32})"',text)
   if nonce:text=text.replace(nonce[1],'SECURITY_NONCE')
  try:payload=json.loads(text)
  except json.JSONDecodeError:payload=text
  return{'isError':r.get('isError',False),'payload':payload}
 def close(self):
  self.p.stdin.close()
  try:self.p.wait(timeout=10)
  except subprocess.TimeoutExpired:self.p.kill();self.p.wait()
class Api:
 def __init__(self,command,cwd,env,home):
  sock=socket.socket();sock.bind(('127.0.0.1',0));port=sock.getsockname()[1];sock.close();self.base=f'http://127.0.0.1:{port}';descriptor=home/'serve.json';descriptor.unlink(missing_ok=True);self.p=subprocess.Popen(list(map(str,[*command,'serve','--port',port,'--no-open'])),cwd=cwd,env=env,text=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL);deadline=time.monotonic()+20
  while time.monotonic()<deadline:
   assert self.p.poll()is None,('Server exited',self.p.returncode)
   if descriptor.exists():
    try:self.token=json.loads(descriptor.read_text())['token'];return
    except Exception:pass
   time.sleep(.02)
  raise AssertionError('Server startup timeout')
 def request(self,path,method='GET',body=None,headers=None,auth=True):
  h={'X-SEOmator-Token':self.token}if auth else{};h.update(headers or{})
  if isinstance(body,(dict,list)):body=json.dumps(body).encode();h.setdefault('Content-Type','application/json')
  req=urllib.request.Request(self.base+path,data=body,headers=h,method=method)
  try:r=urllib.request.urlopen(req,timeout=15)
  except urllib.error.HTTPError as e:r=e
  raw=r.read().decode();kind=r.headers.get('Content-Type','');value=json.loads(raw)if'json'in kind else raw
  if isinstance(value,dict)and'error'in value and isinstance(value['error'].get('details'),dict):
   d=value['error']['details']
   for k in['host','origin']:
    if isinstance(d.get(k),str):d[k]=d[k].replace(self.base,'http://127.0.0.1:PORT').replace(self.base.split('//')[1],'127.0.0.1:PORT')
   if isinstance(d.get('allowedOrigins'),list):d['allowedOrigins']=[v.rsplit(':',1)[0]+':PORT'for v in d['allowedOrigins']]
  return{'status':r.status,'body':value,'type':kind}
 def close(self):
  self.p.send_signal(signal.SIGINT)
  try:self.p.wait(timeout=15)
  except subprocess.TimeoutExpired:self.p.kill();self.p.wait();raise AssertionError('Server failed graceful shutdown')
def main():
 ap=argparse.ArgumentParser();ap.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');ap.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/interfaces');args=ap.parse_args();ref=args.reference.resolve();out=args.output.resolve();out.mkdir(parents=True,exist_ok=True);binary=ROOT/'target/debug/seo-audit-with-rust';helper=ROOT/'scripts/reference_interfaces.mjs';pin=(ROOT/'reference/COMMIT').read_text().strip();assert run(['git','rev-parse','HEAD'],ref,os.environ).stdout.strip()==pin
 spec=importlib.util.spec_from_file_location('sites',ROOT/'tests/fixtures/sites.py');sites=importlib.util.module_from_spec(spec);spec.loader.exec_module(sites)
 class Handler(sites.Handler):
  def do_GET(self,head=False):
   if self.path=='/mcp-slow':time.sleep(2)
   if self.path=='/robots.txt'and getattr(self.server,'slow_robots',False):
    body=b'User-agent: *\nCrawl-delay: 10\n';self.send_response(200);self.send_header('Content-Type','text/plain');self.send_header('Content-Length',str(len(body)));self.end_headers()
    if not head:self.wfile.write(body)
    return
   return super().do_GET(head)
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);server.handle_error=lambda *_:None;threading.Thread(target=server.serve_forever,daemon=True).start();origin=f'http://127.0.0.1:{server.server_port}';checks=[];all_diffs=[]
 def checked(label,a,b):
  diffs=differences(a,b);all_diffs.extend({'check':label,'path':p,'reference':x,'native':y}for p,x,y in diffs);checks.append({'check':label,'differences':len(diffs)});(out/'differences.json').write_text(json.dumps(all_diffs,indent=2)+'\n');print(label,len(diffs),flush=True)
 try:
  with tempfile.TemporaryDirectory(prefix='seo-interface-acceptance-')as temp:
   work=pathlib.Path(temp);home=work/'home';home.mkdir();env=dict(os.environ,SEO_AUDIT_HOME=str(home),SEOMATOR_HOME=str(home),SEO_REFERENCE_ROOT=str(ref),NO_COLOR='1',FORCE_COLOR='0')
   fixture={'schemaVersion':1,'url':origin+'/healthy','overallScore':50,'timestamp':'2026-11-23T10:00:00.000Z','crawledPages':1,'run':{'scoringVersion':5,'crawl':False,'measureCwv':False,'categories':['core'],'enableRules':['*'],'disableRules':[]},'categoryResults':[{'categoryId':'core','score':50,'passCount':1,'warnCount':0,'failCount':1,'notMeasuredCount':0,'results':[{'ruleId':'core-title-present','status':'pass','score':100,'weight':25,'message':'Title tag is present','details':{'pageUrl':origin+'/healthy','found':True,'title':'Interoperability'}},{'ruleId':'core-description-present','status':'fail','score':0,'weight':20,'message':'No <meta name="description"> tag found in the document','details':{'pageUrl':origin+'/healthy','found':False},'overridden':{'priority':'high','failCi':True}}]}],'coverage':{'pages':[origin+'/healthy'],'detail':'per-page'},'extras':{'custom':{'searches':[],'extractions':[{'name':'Titles','pages':[{'url':origin+'/healthy','values':['One','Two']}]}]},'linkScores':{origin+'/healthy':100}}}
   path=work/'result.json';path.write_text(json.dumps(fixture));seed=data(run(['node',helper,'seed',home/'audits.db',path],work,env));sid=seed['saved']['auditId'];checked('source SQLite -> native full detail',seed['detail'],data(run([binary,'report',sid,'--format','json'],work,env)))
   legacy=work/'.seomator/reports';legacy.mkdir(parents=True);nid='2026-11-23-aabbcc';(legacy/(nid+'.json')).write_text(json.dumps(dict(fixture,id=nid,project='Interoperability')));run([binary,'db','migrate'],work,env);checked('native SQLite -> source full detail',data(run(['node',helper,'detail',home/'audits.db',nid],work,env)),data(run([binary,'report',nid,'--format','json'],work,env)))
   for label,flags in[('all',[]),('project',['--project','Interoperability']),('since',['--since','2026-11-22']),('none',['--project','Missing'])]:checked('report list '+label,data(run(['node',ref/'dist/cli.js','report','--list','--format','json',*flags],work,env)),data(run([binary,'report','--list','--format','json',*flags],work,env)))
   for label,flags in[('report list plain',['report','--list']),('compare JSON',['compare','127.0.0.1','--json']),('compare plain',['compare','127.0.0.1']),('trend JSON',['compare','127.0.0.1','--trend','--json']),('trend plain',['compare','127.0.0.1','--trend'])]:
    a=run(['node',ref/'dist/cli.js',*flags],work,env);b=run([binary,*flags],work,env);checked('CLI '+label,data(a)if flags[-1]=='--json'else a.stdout,data(b)if flags[-1]=='--json'else b.stdout)
   run([binary,'crawl',origin+'/crawl','--max-pages','2'],work,env);paths=list((work/'.seomator/crawls').glob('*.json'));assert len(paths)==1;snapshot=json.loads(paths[0].read_text());cid=snapshot['id'];checked('native crawl -> source loadCrawl',data(run(['node',helper,'crawl-read',work,cid],work,env)),snapshot)
   commands=[['node',ref/'dist/cli.js'],[binary]]
   results=[data(run([*cmd,'analyze',cid,'--categories','core','--json','--no-save'],work,env,(0,1)))for cmd in commands];checked('native snapshot -> both analyzers core evidence',results[0]['categoryResults'],results[1]['categoryResults'])
   run([binary,'db','migrate'],work,env);project=data(run(['node',helper,'project-read','127.0.0.1',cid],work,env));checked('native ProjectDatabase -> source HTML',[p['html']for p in snapshot['pages']],[p['html']for p in project['pages']])
   source_id='2026-11-23-ddffee';source={'id':source_id,'url':origin+'/healthy','project':'Interoperability','timestamp':'2026-11-23T11:00:00.000Z','config':{},'pages':[{'url':origin+'/healthy','status':200,'html':sites.page(server.server_port,'/healthy'),'headers':{'content-type':'text/html; charset=utf-8'},'depth':0,'loadTime':1}],'stats':{'totalPages':1,'duration':1,'errorCount':0}};source_path=work/'source.json';source_path.write_text(json.dumps(source));run(['node',helper,'crawl-save',work,source_path],work,env);results=[data(run([*cmd,'analyze',source_id,'--categories','core','--json','--no-save'],work,env,(0,1)))for cmd in commands];checked('source snapshot -> both analyzers core evidence',results[0]['categoryResults'],results[1]['categoryResults'])
   for extra in[[],['--allow-private']]:
    clients=[Mcp([*cmd,'mcp',*extra],work,env)for cmd in commands]
    try:
     checked('MCP descriptor schemas '+str(extra),clients[0].request('tools/list',{})['result'],clients[1].request('tools/list',{})['result'])
     calls=[('audit_url',{'url':'invalid'}),('audit_url',{'url':'ftp://example.com/'}),('audit_url',{'url':origin,'categories':['unknown']}),('audit_status',{'runId':'missing'}),('cancel_run',{'runId':'missing'}),('explain_rule',{'ruleId':'core-title-present'}),('list_rules',{'category':'core'}),('list_audits',{'domain':'127.0.0.1'}),('get_audit',{'id':sid}),('get_findings',{'id':sid}),('get_findings',{'id':sid,'limit':1,'status':'fail'}),('get_findings',{'id':sid,'limit':1,'cursor':'-1'}),('get_findings',{'id':sid,'limit':1,'cursor':'1junk'})]
     if not extra:calls += [('audit_url',{'url':origin,'render':True}),('audit_url',{'url':origin})]
     else:server.slow_robots=True;calls += [('audit_url',{'url':origin,'crawl':True,'maxPages':10,'maxDurationS':1})]
     for name,payload in calls:checked('MCP '+name+' '+str(payload)+' '+str(extra),clients[0].tool(name,payload),clients[1].tool(name,payload))
    finally:
     for c in clients:c.close()
     server.slow_robots=False
   cfg=work/'mcp-live.toml';cfg.write_text('[output]\nsave=false\n');clients=[Mcp([*cmd,'mcp','--allow-private','--config',cfg],work,env)for cmd in commands]
   try:
    def stable_run(value):
     value=json.loads(json.dumps(value));p=value['payload'];p['runId']='RUN_ID'
     for k in['startedAt','finishedAt']:
      if p.get(k)is not None:p[k]='WALL_CLOCK'
     return value
    a,b=[c.tool('audit_url',{'url':origin+'/healthy','categories':['core'],'waitS':25})for c in clients];checked('MCP actual completion summary',stable_run(a),stable_run(b))
    for c in clients:c.active_id=c.tool('audit_url',{'url':origin+'/mcp-slow','categories':['core']})['payload']['runId']
    a,b=[c.tool('audit_url',{'url':origin+'/healthy'})for c in clients]
    for v in[a,b]:v['payload']['message']=re.sub(r'runId [^)]+','runId RUN_ID',v['payload']['message']);v['payload']['runId']='RUN_ID'
    checked('MCP busy rejection',a,b);a,b=[c.tool('cancel_run',{'runId':c.active_id})for c in clients]
    for v in[a,b]:v['payload']['runId']='RUN_ID'
    checked('MCP cancel acknowledgement',a,b);a,b=[c.tool('audit_status',{'runId':c.active_id})for c in clients];checked('MCP retained cancelled state',stable_run(a),stable_run(b))
   finally:
    for c in clients:c.close()
   clients=[Api(cmd,work,env,home)for cmd in commands]
   try:
    cases=[('/api','GET',None,None,False),('/api/missing','GET',None,None,True),('/api/audits','PUT',None,None,True),('/api','GET',None,{'Origin':'http://evil.example'},True),('/api/audits?limit=201','GET',None,None,True),('/api/audits?limit=0x10','GET',None,None,True),('/api/audits?offset=%20%20','GET',None,None,True),('/api/audits?limit=1e2','GET',None,None,True),('/api/audits?limit=NaN','GET',None,None,True),('/api/audits?status=failed','GET',None,None,True),('/api/audits?status=completed&limit=1&offset=1','GET',None,None,True),('/api/audits/not-valid','GET',None,None,True),('/api/audits/2026-11-23-unknown','GET',None,None,True),('/api/runs/missing','GET',None,None,True),('/api/runs/current','GET',None,None,True),('/api/runs/current','DELETE',None,None,True),('/api/runs','POST',b'{}',{'Content-Type':'text/plain'},True),('/api/runs','POST',b'{',{'Content-Type':'application/json'},True),('/api/runs','POST',{},None,True),('/api/runs','POST',{'url':origin,'maxPages':'2'},None,True),('/api/runs','POST',{'url':origin,'maxpages':2},None,True),(f'/api/audits/{sid}','GET',None,None,True),(f'/api/audits/{sid}/export?format=bad','GET',None,None,True),(f'/api/audits/{sid}/export?format=json','GET',None,None,True),(f'/api/audits/{sid}/rules/core-description-present/pages?limit=1','GET',None,None,True),('/api/domains','GET',None,None,True),('/api/domains/127.0.0.1/trend','GET',None,None,True)]
    for path,method,body,headers,auth in cases:checked('HTTP '+method+' '+path,clients[0].request(path,method,body,headers,auth),clients[1].request(path,method,body,headers,auth))
    for crawl in[False,True]:
     a,b=[c.request('/api/runs','POST',{'url':origin+'/mcp-slow','crawl':crawl,'save':False,'categories':['core']})for c in clients]
     for v in[a,b]:v['body']['runId']='RUN_ID';v['body']['run']['runId']='RUN_ID';v['body']['run']['startedAt']='WALL_CLOCK'
     checked('HTTP actual initial '+str(crawl)+' state',a,b)
     for c in clients:c.request('/api/runs/current','DELETE')
     deadline=time.monotonic()+5
     for c in clients:
      while c.request('/api/runs/current')['body']['run']is not None:
       assert time.monotonic()<deadline,'cancel did not settle';time.sleep(.01)
    a,b=[c.request('/api')['body']for c in clients];checked('HTTP18method/path/purpose inventory',a['routes'],b['routes']);a,b=[c.request('/api/info')['body']for c in clients];checked('HTTP category/rule inventory',{k:a[k]for k in['categories','categoryCount','ruleCount']},{k:b[k]for k in['categories','categoryCount','ruleCount']})
   finally:
    for c in clients:c.close()
   target_cfg=work/'output-target.toml';target_cfg.write_text('[output]\nformat="json"\npath="reports/audit.json"\nsave=false\n')
   for label,flags,target in[('configured-file',[],'reports/audit.json'),('explicit-json',['--format','json'],None),('json-alias',['--json'],None),('explicit-markdown',['--format','markdown'],None),('explicit-file',['--format','json','-o','nested/report.json'],'nested/report.json'),('console-ignores-output',['--format','console','-o','ignored.txt'],None),('text-alias',[],None)]:
    if label=='text-alias':target_cfg.write_text('[output]\nformat="text"\npath="reports/audit.json"\nsave=false\n')
    observations=[]
    for cmd in commands:
     for name in['reports/audit.json','nested/report.json','ignored.txt']:(work/name).unlink(missing_ok=True)
     result=run([*cmd,'audit',origin+'/healthy','--categories','core','--no-cwv','--fail-under','0','--config',target_cfg,*flags],work,env)
     observed={'stdout':bool(result.stdout.strip()),'files':[name for name in['reports/audit.json','nested/report.json','ignored.txt']if(work/name).exists()]};assert observed['files']==([target]if target else[]),observed;observations.append(observed)
    checked('CLI output target '+label,*observations)
   run([binary,'audit',origin+'/healthy','--categories','core','--no-cwv','--format','json','--fail-under','0'],work,env)
   with sqlite3.connect(home/'audits.db')as db:native_id=db.execute('SELECT audit_id FROM audits ORDER BY id DESC LIMIT 1').fetchone()[0]
   checked('native audit dual-write -> source full detail',data(run(['node',helper,'detail',home/'audits.db',native_id],work,env)),data(run([binary,'report',native_id,'--format','json'],work,env)))
  summary={'referenceCommit':pin,'checks':checks,'unexpectedDifferences':len(all_diffs),'normalizations':['Fresh report security nonces.','Independent local server ports in origin error details.','HTTP/MCP run IDs and wall-clock startedAt/finishedAt only; findings, progress, summaries and error bodies remain exact.']};(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2));return bool(all_diffs)
 finally:server.shutdown();server.server_close()
if __name__=='__main__':sys.exit(main())
