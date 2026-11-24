#!/usr/bin/env python3
"""Both dashboards, slow fixture and actual Playwright share a network namespace."""
import argparse,importlib.util,os,pathlib,socket,subprocess,tempfile,threading,time,urllib.request
from http.server import ThreadingHTTPServer
ROOT=pathlib.Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('sites',ROOT/'tests/fixtures/sites.py');sites=importlib.util.module_from_spec(spec);spec.loader.exec_module(sites)
class Handler(sites.Handler):
 def do_GET(self,head=False):
  if self.path=='/slow':time.sleep(5);self.path='/healthy'
  try:return super().do_GET(head)
  except(BrokenPipeError,ConnectionResetError):pass
 def log_message(self,*args):pass
def port():
 with socket.socket()as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]
def main():
 p=argparse.ArgumentParser();p.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');p.add_argument('--native-only',action='store_true');p.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/dashboard-quality');args=p.parse_args();args.output.mkdir(parents=True,exist_ok=True);site=ThreadingHTTPServer(('127.0.0.1',0),Handler);threading.Thread(target=site.serve_forever,daemon=True).start();origin=f'http://127.0.0.1:{site.server_port}'
 with tempfile.TemporaryDirectory(prefix='seo-ui-quality-')as tmp:
  for name,cwd,cmd in [('native',ROOT,[str(ROOT/'target/debug/seo-audit-with-rust')]),('reference',args.reference,['node','dist/cli.js'])]:
   if args.native_only and name!='native':continue
   api_port=port();base=f'http://127.0.0.1:{api_port}';env=dict(os.environ,SEO_AUDIT_HOME=tmp+'/native',SEOMATOR_HOME=tmp+'/reference',BROWSER='none',BASE_URL=base,TARGET_URL=origin+'/healthy',SLOW_URL=origin+'/slow',EXPECT_RUST=str(name=='native').lower(),PLAYWRIGHT_REPORT=str((args.output/(name+'.json')).resolve()))
   with open(args.output/(name+'.log'),'w')as log:
    process=subprocess.Popen([*cmd,'serve','--port',str(api_port),'--no-open'],cwd=cwd,env=env,stdout=log,stderr=log)
    try:
     for _ in range(200):
      if process.poll()is not None:raise RuntimeError(f'{name} server exited')
      try:urllib.request.urlopen(base,timeout=1);break
      except OSError:time.sleep(.05)
     else:raise RuntimeError('Dashboard startup timeout')
     subprocess.run(['node','tests/dashboard-quality.mjs'],cwd=ROOT,env=env,check=True,timeout=420)
    finally:
     process.terminate()
     try:process.wait(timeout=10)
     except subprocess.TimeoutExpired:process.kill();process.wait()
 site.shutdown()
if __name__=='__main__':main()
