"""Run both actual CLIs against a slow rendered site with a one-second crawl budget."""
import argparse,json,os,pathlib,socket,subprocess,time
p=argparse.ArgumentParser();p.add_argument('--native',default='target/debug/seo-audit-with-rust');p.add_argument('--reference',default='../reference');p.add_argument('--chromium',required=True);p.add_argument('--output',default='tests/browser-evidence/crawl-deadline');a=p.parse_args()
root=pathlib.Path(__file__).resolve().parents[1];out=pathlib.Path(a.output).resolve();out.mkdir(parents=True,exist_ok=True)
with socket.socket() as reservation:reservation.bind(('127.0.0.1',0));port=reservation.getsockname()[1]
server=subprocess.Popen(['python3',str(root/'tests/fixtures/browser_sites.py'),'--port',str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
try:
 for _ in range(100):
  if server.poll() is not None:raise RuntimeError('fixture failed')
  try:
   with socket.create_connection(('127.0.0.1',port),.1):break
  except OSError:time.sleep(.02)
 else:raise RuntimeError('fixture unavailable')
 args=['audit',f'http://127.0.0.1:{port}/crawl-render','--crawl','--render','--max-pages','3','--concurrency','1','--max-duration','1','--categories','core','--timeout','3000','--format','json','--no-save','--fail-under','0']
 env=dict(os.environ,SEO_AUDIT_CHROMIUM=str(pathlib.Path(a.chromium).resolve()))
 commands={'native':[str(pathlib.Path(a.native).resolve())]+args,'reference':['node',str(root/'tests/reference_browser_cli.mjs'),str(pathlib.Path(a.reference).resolve()),str(pathlib.Path(a.chromium).resolve())]+args}
 runs={}
 for name,command in commands.items():
  started=time.monotonic();r=subprocess.run(command,env=env,text=True,capture_output=True,timeout=30);elapsed=round((time.monotonic()-started)*1000)
  (out/f'{name}.stderr.txt').write_text(r.stderr);(out/f'{name}.json').write_text(r.stdout)
  if r.returncode:raise RuntimeError(f'{name} CLI failed with {r.returncode}: {r.stderr}')
  v=json.loads(r.stdout);runs[name]={'exitCode':r.returncode,'elapsedMs':elapsed,'coverage':v.get('coverage'),'completionState':v.get('completionState'),'crawl':v.get('extras',{}).get('crawl'),'overallScore':v.get('overallScore')}
 checks={key:runs['native'][key]==runs['reference'][key] for key in ['coverage','completionState','crawl','overallScore']}
 summary={'checks':checks,'runs':runs};(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2))
 if not all(checks.values()):raise RuntimeError('Deadline CLI parity differs')
finally:
 server.terminate()
 try:server.wait(timeout=5)
 except subprocess.TimeoutExpired:server.kill();server.wait(timeout=5)
