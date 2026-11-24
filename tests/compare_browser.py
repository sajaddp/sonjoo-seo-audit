"""Compare actual native and pinned upstream captures on the identical fixture URL.
Usage: python3 tests/compare_browser.py NATIVE_JSON REFERENCE CHROMIUM OUTPUT_DIR
"""
import json,pathlib,socket,subprocess,sys,time,urllib.parse
ROOT=pathlib.Path(__file__).resolve().parents[1]
native_path,reference,browser,output=sys.argv[1:]
native=json.loads(pathlib.Path(native_path).read_text());out=pathlib.Path(output).resolve();out.mkdir(parents=True,exist_ok=True)
url=urllib.parse.urlsplit(native['url']);server=subprocess.Popen([sys.executable,str(ROOT/'tests/fixtures/browser_sites.py'),'--port',str(url.port)],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
try:
 for attempt in range(100):
  if server.poll() is not None:raise RuntimeError('Browser fixture failed to start: '+server.stderr.read().decode())
  try:
   with socket.create_connection(('127.0.0.1',url.port),timeout=.1):break
  except OSError:time.sleep(.02)
 else:raise RuntimeError('Browser fixture did not become ready')
 subprocess.run(['node',str(ROOT/'tests/browser_reference.mjs'),str(pathlib.Path(reference).resolve()),native['url'],str(out/'reference.json'),browser],check=True,timeout=60)
 expected=json.loads((out/'reference.json').read_text());(out/'native.json').write_text(json.dumps(native,indent=2)+'\n')
 def resources(value):return sorted(value,key=lambda v:(v['url'],v.get('resourceType','')))
 checks={
  'renderedHtml':native['html']==expected['html'],
  'mobileHtml':native['mobileHtml']==expected['mobileHtml'],
  'axe':native['probes']['axe']==expected['probes']['axe'],
  'imageSizing':native['probes']['imageSizing']==expected['probes']['imageSizing'],
  'javascriptCoverage':resources(native['coverage']['js'])==resources(expected['coverage']['js']),
  'cssCoverage':resources(native['coverage']['css'])==resources(expected['coverage']['css']),
  'assetMetadata':resources(native['assets'])==resources(expected['assets']),
  'pageErrors':native['diagnostics']['pageErrors']==expected['diagnostics']['pageErrors'],
  'consoleMessages':native['diagnostics']['consoleMessages']==expected['diagnostics']['consoleMessages'],
  'failedRequests':native['diagnostics']['failedRequests']==expected['diagnostics']['failedRequests'],
 }
 summary={'checks':checks,'chromiumVersion':expected['chromiumVersion'],'nativeCwv':native['cwv'],'referenceCwv':expected['cwv'],'nativeDiagnostics':native['diagnostics'],'referenceDiagnostics':expected['diagnostics'],'intentionalDifferences':['Live navigation/paint/event timings vary between runs.','When pinned web-vitals 4 attribution omits INP on newer Chromium, the native driver reports real Event Timing interactions and records metricSources.inp=event-timing-fallback.','Native browser networking uses DNS-pinned Rust fulfillment. Live sentinel tests cover unrelated private-origin iframe, fetch, WebSocket and blob-worker attempts; unusual native browser protocols have not been exhaustively audited.']}
 (out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2))
 if not all(checks.values()):sys.exit(1)
finally:
 server.terminate()
 try:server.wait(timeout=5)
 except subprocess.TimeoutExpired:server.kill();server.wait(timeout=5)
