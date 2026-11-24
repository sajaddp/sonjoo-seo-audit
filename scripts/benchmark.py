#!/usr/bin/env python3
"""Same-site CLI measurements; fresh processes and homes, no release claims.

The fixture and both programs run in this process namespace. Tree RSS is the
sampled sum of the root process and recursive children, including Chromium.
Shared memory pages are counted per process; this is not proportional set size.
"""
import argparse,datetime,hashlib,importlib.util,json,os,pathlib,platform,signal,statistics,subprocess,tempfile,threading,time
from http.server import ThreadingHTTPServer
import psutil
ROOT=pathlib.Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('benchmark_sites',ROOT/'tests/fixtures/sites.py');sites=importlib.util.module_from_spec(spec);spec.loader.exec_module(sites)
class Handler(sites.Handler):
 def handle(self):
  try:super().handle()
  except (BrokenPipeError,ConnectionResetError):pass
 def log_message(self,*args):pass

def measured(command,cwd,env,prefix,timeout):
 stdout_path=prefix.with_suffix('.stdout.txt');stderr_path=prefix.with_suffix('.stderr.txt');samples=0;peak=0;began=time.perf_counter()
 with stdout_path.open('w')as stdout,stderr_path.open('w')as stderr:
  process=subprocess.Popen(list(map(str,command)),cwd=cwd,env=env,stdout=stdout,stderr=stderr,start_new_session=True);monitored=psutil.Process(process.pid)
  try:
   while True:
    try:tree=[monitored,*monitored.children(recursive=True)]
    except (psutil.NoSuchProcess,psutil.AccessDenied):tree=[]
    rss=0
    for child in tree:
     try:rss+=child.memory_info().rss
     except (psutil.NoSuchProcess,psutil.AccessDenied):pass
    peak=max(peak,rss);samples+=1
    if process.poll()is not None:break
    if time.perf_counter()-began>timeout:raise TimeoutError(f'Benchmark exceeded {timeout}s: {command}')
    time.sleep(.01)
   code=process.wait()
  finally:
   if process.poll()is None:
    os.killpg(process.pid,signal.SIGTERM)
    try:process.wait(timeout=5)
    except subprocess.TimeoutExpired:os.killpg(process.pid,signal.SIGKILL);process.wait()
 return {'wallSeconds':round(time.perf_counter()-began,6),'peakTreeRssBytes':peak,'rssSamples':samples,'exitCode':code,'stdoutFile':str(stdout_path),'stderrFile':str(stderr_path)}

def main():
 p=argparse.ArgumentParser();p.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');p.add_argument('--binary',type=pathlib.Path,default=ROOT/'target/debug/seo-audit-with-rust');p.add_argument('--chromium',type=pathlib.Path);p.add_argument('--samples',type=int,default=3);p.add_argument('--timeout',type=float,default=240);p.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/benchmark');args=p.parse_args()
 if args.samples<1:p.error('--samples must be positive')
 if not args.chromium:p.error('--chromium is required for the rendered scenario')
 reference=args.reference.resolve();binary=args.binary.resolve();browser=args.chromium.resolve();out=args.output.resolve();out.mkdir(parents=True,exist_ok=True)
 expected=(ROOT/'reference/COMMIT').read_text().strip();commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=reference,text=True).strip()
 if commit!=expected:raise RuntimeError(f'Reference differs from pin: {commit}')
 if not binary.is_file()or not browser.is_file():raise RuntimeError('Build the debug binary and provide an existing Chromium executable')
 binary_hash=hashlib.sha256(binary.read_bytes()).hexdigest();reference_cli_hash=hashlib.sha256((reference/'dist/cli.js').read_bytes()).hexdigest()
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);threading.Thread(target=server.serve_forever,daemon=True).start();origin=f'http://127.0.0.1:{server.server_port}'
 cases=[('single','/healthy',[]),('crawl','/crawl',['--crawl','--max-pages','4','--concurrency','3']),('render','/js-shell',['--render'])];measurements=[]
 try:
  with tempfile.TemporaryDirectory(prefix='seo-benchmark-')as tmp:
   for scenario_index,(scenario,path,flags)in enumerate(cases):
    for sample in range(args.samples):
     order=['reference','native']if (scenario_index+sample)%2==0 else ['native','reference']
     for tool in order:
      label=f'{scenario}-{sample}-{tool}';directory=pathlib.Path(tmp)/label;directory.mkdir();raw=out/(label+'.json');prefix=out/label
      env=dict(os.environ,FORCE_COLOR='0',NO_COLOR='1',TZ='UTC',SEO_AUDIT_HOME=str(directory/'native-home'),SEOMATOR_HOME=str(directory/'reference-home'),SEO_AUDIT_CHROMIUM=str(browser),SEO_AUDIT_CHROMIUM_NO_SANDBOX='1',SEO_REFERENCE_ROOT=str(reference),SEO_REFERENCE_CHROMIUM=str(browser))
      command=[str(binary)]if tool=='native'else['node',*(['--require',str(ROOT/'tests/chromium_preload.cjs')]if scenario=='render'else[]),str(reference/'dist/cli.js')]
      command+=['audit',origin+path,'--no-save','--format','json','--output',str(raw),*flags]
      record={'scenario':scenario,'sample':sample,'tool':tool,'url':origin+path,'command':command,**measured(command,directory,env,prefix,args.timeout)}
      if record['exitCode']not in (0,1)or not raw.is_file():raise RuntimeError(f'{label} failed: {record}; see {prefix}.stderr.txt')
      value=json.loads(raw.read_text());record.update(overallScore=value['overallScore'],ruleResults=sum(len(c['results'])for c in value['categoryResults']),reportFile=str(raw));measurements.append(record);print(json.dumps(record),flush=True)
  summary=[]
  for scenario,_,_ in cases:
   for tool in ['reference','native']:
    rows=[r for r in measurements if r['scenario']==scenario and r['tool']==tool];summary.append({'scenario':scenario,'tool':tool,'runs':len(rows),'medianWallSeconds':round(statistics.median(r['wallSeconds']for r in rows),6),'medianPeakTreeRssMiB':round(statistics.median(r['peakTreeRssBytes']for r in rows)/1024**2,3),'minWallSeconds':min(r['wallSeconds']for r in rows),'maxWallSeconds':max(r['wallSeconds']for r in rows)})
  if hashlib.sha256(binary.read_bytes()).hexdigest()!=binary_hash:raise RuntimeError('Native binary changed during measurements; rerun on a stable build')
  report={'referenceCommit':commit,'referenceCliSha256':reference_cli_hash,'nativeBinarySha256':binary_hash,'createdAt':datetime.datetime.now(datetime.timezone.utc).isoformat(),'nativeBuild':'debug','chromium':str(browser),'samples':args.samples,'samplingIntervalMs':10,'python':platform.python_version(),'psutil':psutil.__version__,'method':'Alternating reference/native order; isolated empty data homes and working directories; identical live fixtures and default CLI settings; --no-save JSON; whole-process-tree RSS sampled every10ms including Chromium. RSS sums count shared pages per process, not proportional set size. Wall time includes CLI startup. Debug-build observations, not release throughput claims.','measurements':measurements,'summary':summary}
  (out/'summary.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps({'summary':summary}),flush=True)
 finally:server.shutdown();server.server_close()
if __name__=='__main__':main()
