#!/usr/bin/env python3
"""Observe real Chromium descendants and assert CLI/MCP signal cleanup."""
import argparse,importlib.util,json,os,pathlib,re,signal,subprocess,tempfile,threading,time,sys,urllib.request
from http.server import ThreadingHTTPServer
ROOT=pathlib.Path(__file__).resolve().parents[1]
def chrome_children(pid):
    by_parent = {}
    listing = subprocess.check_output(
        ['ps', '-ww', '-axo', 'pid=,ppid=,args='], text=True, errors='replace',
    )
    for line in listing.splitlines():
        fields = line.split(maxsplit=2)
        if len(fields) == 3:
            child, parent, command = fields
            by_parent.setdefault(int(parent), []).append((int(child), command))
    pending = by_parent.get(pid, []).copy()
    browsers = {}
    while pending:
        child, command = pending.pop()
        if re.search(r'chromium|chrome', command, re.IGNORECASE):
            browsers[child] = command
        pending.extend(by_parent.get(child, []))
    return browsers


def ready_browser(browsers):
    # Wait for the real profile handshake and DevTools endpoint.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    for pid, command in browsers.items():
        profile = re.search(r'(?:^| )--user-data-dir=(.+?)(?= --|$)', command)
        if not profile:
            continue
        try:
            lines = (pathlib.Path(profile[1]) / 'DevToolsActivePort').read_text().splitlines()
            if len(lines) < 2 or not lines[1].startswith('/devtools/browser/'):
                continue
            port = int(lines[0])
            with opener.open(f'http://127.0.0.1:{port}/json/version', timeout=.2) as response:
                version = json.load(response)
            if alive(pid) and version.get('webSocketDebuggerUrl') and 'Chrome' in version.get('Browser', ''):
                return version['Browser']
        except (OSError, ValueError):
            continue
    return None


def alive(pid):
    process = subprocess.run(['ps', '-p', str(pid), '-o', 'stat='], capture_output=True, text=True)
    status = process.stdout.strip()
    return process.returncode == 0 and bool(status) and status[0] not in 'ZX'
def main():
 default_chromium = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' if sys.platform == 'darwin' else '/usr/bin/chromium'
 ap=argparse.ArgumentParser();ap.add_argument('--chromium',default=os.environ.get('SONJOO_CHROMIUM',default_chromium));ap.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/interfaces/signals.json');args=ap.parse_args();spec=importlib.util.spec_from_file_location('sites',ROOT/'tests/fixtures/sites.py');sites=importlib.util.module_from_spec(spec);spec.loader.exec_module(sites);server=ThreadingHTTPServer(('127.0.0.1',0),sites.Handler);server.handle_error=lambda *_:None;threading.Thread(target=server.serve_forever,daemon=True).start();url=f'http://127.0.0.1:{server.server_port}/js-shell';checks=[]
 try:
  with tempfile.TemporaryDirectory(prefix='seo-signal-')as temp:
   env=dict(os.environ,SONJOO_CHROMIUM=str(pathlib.Path(args.chromium).resolve()),SONJOO_CHROMIUM_NO_SANDBOX='1',SONJOO_HOME=temp)
   for mode in['audit','mcp']:
    for sig in[signal.SIGINT,signal.SIGTERM]:
     command=[str(ROOT/'target/debug/sonjoo')];command+=['audit',url,'--render','--categories','perf','--no-save','--format','json','--fail-under','0']if mode=='audit'else['mcp','--allow-private'];p=subprocess.Popen(command,cwd=temp,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
     try:
      if mode=='mcp':
       for request in[{'jsonrpc':'2.0','id':1,'method':'initialize','params':{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'signal-test','version':'1'}}},{'jsonrpc':'2.0','method':'notifications/initialized'},{'jsonrpc':'2.0','id':2,'method':'tools/call','params':{'name':'audit_url','arguments':{'url':url,'render':True,'categories':['perf']}}}]:p.stdin.write(json.dumps(request)+'\n');p.stdin.flush()
      deadline=time.monotonic()+20;chrome={};browser_version=None
      while time.monotonic()<deadline and p.poll()is None:
       chrome=chrome_children(p.pid)
       browser_version=ready_browser(chrome)
       if browser_version:break
       time.sleep(.005)
      if not browser_version:
       p.send_signal(signal.SIGINT)if p.poll()is None else None
       diagnostic=p.communicate(timeout=10)
       raise AssertionError((mode,'Chromium DevTools never became ready',p.returncode,tuple(v[-1000:]for v in diagnostic)))
      chrome=chrome_children(p.pid);assert chrome;started=time.monotonic();p.send_signal(sig);stdout,stderr=p.communicate(timeout=10);elapsed=time.monotonic()-started;assert p.returncode==130,(mode,sig,p.returncode,stdout[-500:],stderr[-500:]);deadline=time.monotonic()+3
      while any(alive(pid)for pid in chrome)and time.monotonic()<deadline:time.sleep(.02)
      remaining=[pid for pid in chrome if alive(pid)];assert not remaining,(mode,sig,remaining)
      checks.append({'mode':mode,'signal':signal.Signals(sig).name,'exitCode':p.returncode,'cancelToExitMs':round(elapsed*1000),'observedChromiumProcesses':len(chrome),'browserReady':True,'devToolsVersionEndpointChecked':True,'browserVersion':browser_version,'remainingLiveChromium':0});print(checks[-1],flush=True)
     finally:
      if p.poll()is None:p.kill();p.wait()
   args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(json.dumps({'checks':checks},indent=2)+'\n')
  return 0
 finally:server.shutdown();server.server_close()
if __name__=='__main__':sys.exit(main())
