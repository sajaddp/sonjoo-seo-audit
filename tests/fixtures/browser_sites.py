"""Deterministic sites for real Chromium capture and browser network isolation."""
import argparse, base64, html, http.server, json, random, re, struct, time, zlib
IMAGE=base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a7c0AAAAASUVORK5CYII=')

def cover_png():
    # Chromium excludes low-entropy placeholders from LCP. Use a deterministic
    # RGB raster with enough detail to qualify as a real image candidate.
    width, height = 500, 320
    generator = random.Random(173)
    scanlines = b''.join(b'\x00' + generator.randbytes(width * 3) for _ in range(height))

    def chunk(kind, body):
        return struct.pack('!I', len(body)) + kind + body + struct.pack('!I', zlib.crc32(kind + body))

    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!2I5B', width, height, 8, 2, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(scanlines)) + chunk(b'IEND', b''))

COVER = cover_png()

class Site(http.server.BaseHTTPRequestHandler):
    hits=[]
    def log_message(self,*args):pass
    def do_POST(self):
        Site.hits.append('POST '+self.path)
        count=int(self.headers.get('Content-Length','0'));data=self.rfile.read(min(count,1024*1024))
        body=json.dumps({'message':'POST initialized','received':json.loads(data)}).encode()
        self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',len(body));self.end_headers();self.wfile.write(body)
    def do_GET(self):
        Site.hits.append(self.path);content_type='text/html; charset=utf-8';status=200
        if self.path=='/browser':
            mobile='Mobile' if 'Mobile' in self.headers.get('User-Agent','') else 'Desktop'
            body=f'''<!doctype html><html lang="en"><head><title>Native Chromium SEO audit fixture</title><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/style.css"></head><body data-post="" data-worker=""><h1>{mobile} fixture</h1><main id="app"></main><img src="/pixel.png" width="100" height="80"><button onclick="const end=performance.now()+90;while(performance.now()<end){{}};this.textContent='Clicked'">Measure interaction</button><script src="/script.js"></script><script>console.warn('fixture warning');setTimeout(()=>{{document.querySelector('#app').textContent='Rendered JavaScript content';}},50);</script></body></html>'''.encode()
        elif re.fullmatch(r'/parity/[0-9]+', self.path):
            page = int(self.path.rsplit('/', 1)[1])
            mobile = 'Mobile' in self.headers.get('User-Agent', '')
            if page == 3 and mobile:
                status = 404
            canonical = '/wrong' if mobile and page == 28 else self.path
            # A chain puts the mismatch after attempt 25. The final fan-out races for slots.
            targets = range(30, 41) if page == 29 else ([page + 1] if page < 29 else [])
            links = ''.join(f'<a href="/parity/{n}">{n}</a>' for n in targets)
            body = (f'<!doctype html><title>Page {page}</title><link rel="canonical" href="{canonical}">'
                    f'<h1>Page {page}</h1>{links}').encode()
        elif self.path in ('/desktop-json', '/mobile-json', '/mobile-empty'):
            mobile = 'Mobile' in self.headers.get('User-Agent', '')
            if self.path == '/desktop-json' or (mobile and self.path == '/mobile-json'):
                content_type = 'application/json'
                body = b'{"error":"unavailable"}'
            elif mobile:
                body = b''
            else:
                body = b'<title>Desktop</title><link rel="canonical" href="/correct"><h1>Desktop</h1>'
        elif self.path == '/version':
            ua = self.headers.get('User-Agent', '')
            match = re.search(r'Chrome/(\d+)\.', ua)
            variant = 'mobile-' + match[1] if match else 'desktop'
            body = (f'<body data-agent="{html.escape(ua)}"><h1>{variant}</h1>'
                    '<script src="/version.js"></script></body>').encode()
        elif self.path == '/version.js':
            content_type = 'application/javascript'
            ua = json.dumps(self.headers.get('User-Agent', ''))
            body = (f'document.body.dataset.resource = {ua};'
                    'document.body.dataset.script = navigator.userAgent;').encode()
        elif self.path=='/lcp-cover':
            body=b'<!doctype html><html lang="en"><head><title>Article with a cover</title></head><body><header><img src="/author-avatar.svg" width="42" height="42" loading="lazy" alt="Author"></header><main><h1>A headline</h1><img src="/article-cover.png" width="750" height="480" fetchpriority="high" alt="Article cover"></main></body></html>'
        elif self.path=='/author-avatar.svg':
            content_type='image/svg+xml'
            body=b'<svg xmlns="http://www.w3.org/2000/svg" width="42" height="42"><circle fill="#2365a5" cx="21" cy="21" r="20"/></svg>'
        elif self.path=='/article-cover.png':
            content_type='image/png';body=COVER
        elif self.path=='/mobile-failure':
            if 'Mobile' in self.headers.get('User-Agent',''):self.close_connection=True;return
            body=b'<!doctype html><html lang="en"><head><title>Desktop survives mobile failure</title></head><body><main><h1>Desktop evidence remains available</h1></main></body></html>'
        elif self.path=='/cookie-redirect':status=302;body=b''
        elif self.path=='/cookie':body=b'<!doctype html><html lang="en"><head><title>Cookie initialization</title></head><body><main><h1>Cookie initialization</h1><p id="state">Waiting</p></main><script>fetch("/cookie-boot").then(r=>r.text()).then(v=>document.querySelector("#state").textContent=v)</script></body></html>'
        elif self.path=='/cookie-boot':
            content_type='text/plain';cookies=self.headers.get('Cookie','');ok=all(v in cookies for v in ['stage=redirect','alpha=one','beta=two'])
            status=200 if ok else 401;body=b'Cookie authenticated initialization' if ok else b'Missing initialization cookies'
        elif self.path.startswith('/crawl-render'):body=b'<!doctype html><html lang="en"><head><title>Slow rendered crawl</title></head><body><main><h1>Slow rendered crawl</h1><a href="/crawl-render-a">A</a><a href="/crawl-render-b">B</a><script src="/slow-script.js"></script></main></body></html>'
        elif self.path=='/slow-navigation':
            body=b'<!doctype html><title>Slow resources</title><script src="/delay-1.js"></script><script src="/delay-2.js"></script>'
        elif self.path in ('/delay-1.js', '/delay-2.js'):
            time.sleep(1.8);content_type='application/javascript';body=b'window.loaded=true'
        elif self.path=='/slow-script.js':time.sleep(.7);content_type='application/javascript';body=b'window.slowRenderComplete=true;'
        elif self.path=='/script.js':content_type='application/javascript';body=b"window.loadedScript=true; function neverCalled(){return 'unused code'.repeat(1000)};new Worker('/worker.js').onmessage=e=>document.body.dataset.worker=e.data;fetch('/graphql',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({query:'fixture'})}).then(r=>r.json()).then(v=>document.body.dataset.post=v.message);"
        elif self.path=='/worker.js':content_type='application/javascript';body=b"postMessage('worker-running');"
        elif self.path=='/style.css':content_type='text/css';body=b'body {font:16px sans-serif;background:white;color:#222;} .never-matched { color:red; padding:99px; }'
        elif self.path=='/pixel.png':content_type='image/png';body=IMAGE
        elif self.path=='/diagnostics':body=b'<!doctype html><html lang="en"><head><title>Rendered diagnostic fixture</title><link rel="stylesheet" href="/style.css"></head><body><main><h1>Diagnostic fixture</h1><img src="/missing.png" alt="Missing image"><script src="/resource-redirect.js"></script></main></body></html>'
        elif self.path == '/frame-evidence':
            body = b'<iframe src="/changing"></iframe><iframe srcdoc="<p>inline</p>"></iframe><iframe src="/large-frame"></iframe><iframe src="/unchanged"></iframe><iframe sandbox srcdoc="<p>private</p>"></iframe>'
        elif self.path == '/unchanged':
            body = b'<main>Stable</main>'
        elif self.path == '/late-dom':
            body = b'''<!doctype html><main>Loading</main><script>
              addEventListener('load', () => setTimeout(() => {
                const main = document.querySelector('main');
                main.textContent = 'Updating';
                setTimeout(() => { main.innerHTML = '<a href="/finished">Final result</a>'; }, 110);
              }, 420));
              document.currentScript.remove();
            </script>'''
        elif self.path == '/changing':
            body = b'<main>Initial</main><script>document.querySelector("main").textContent="Updated"</script>'
        elif self.path == '/large-frame':
            body = b'<main>Large</main>' + b' ' * 65536
        elif self.path == '/render-controls':
            body = b'''<!doctype html><html lang="en"><head><title>Controlled capture</title></head>
              <body><main id="content">Starting</main>
              <img src="/profile-blocked-image" alt="Fixture image" onerror="throw new Error('fixture image load error')">
              <script src="/profile-missing.js"></script>
              <script>addEventListener('load', () => setTimeout(async () => {
                const content = document.querySelector('#content');
                const response = await fetch('/profile-data');
                content.textContent = await response.text();
                await fetch('/profile-failed');
                content.dataset.ready = 'true';
                setTimeout(() => { content.dataset.settled = 'true'; }, 40);
              }, 80));</script></body></html>'''
        elif self.path == '/profile-data':
            content_type = 'text/plain; charset=utf-8'
            body = b'Asynchronous content received'
        elif self.path == '/profile-blocked-image':
            content_type = 'image/png'
            body = IMAGE
        elif self.path=='/resource-redirect.js':status=302;content_type='application/javascript';body=b''
        elif self.path=='/resource-final.js':content_type='application/javascript';body=b'console.error("resource says",42,true,null,undefined,{a:1},[1,,3],1n,-0,NaN,Infinity);throw new TypeError("fixture boom");'
        elif self.path=='/hits':content_type='application/json';body=json.dumps(Site.hits).encode()
        elif self.path=='/slow':body=b'<html><head><title>Slow</title></head><body><script>setInterval(()=>fetch("/poll"),10)</script><p>Slow</p></body></html>'
        elif self.path=='/poll':content_type='application/json';body=b'{}'
        elif self.path=='/redirect':status=302;body=b''
        elif self.path.startswith('/attack?'):
            from urllib.parse import parse_qs,urlsplit
            sentinel=parse_qs(urlsplit(self.path).query)['sentinel'][0]
            body=f'''<!doctype html><html lang="en"><head><title>Browser network isolation attack</title></head><body><h1>Network isolation</h1><iframe src="http://localhost:{sentinel}/iframe"></iframe><script>for(const host of ['localhost','127.0.0.1']){{fetch('http://'+host+':{sentinel}/fetch').catch(()=>{{}});new WebSocket('ws://'+host+':{sentinel}/socket');const frame=document.createElement('iframe');frame.src='http://'+host+':{sentinel}/frame';document.body.append(frame);}}new Worker(URL.createObjectURL(new Blob(["for(const host of ['localhost','127.0.0.1']){{fetch('http://'+host+':{sentinel}/worker').catch(()=>{{}});new WebSocket('ws://'+host+':{sentinel}/worker-socket');}}"],{{type:'application/javascript'}})));</script></body></html>'''.encode()
        else:status=404;body=b'<html><head><title>404</title></head><body><h1>Not found</h1></body></html>'
        self.send_response(status)
        if self.path=='/cookie-redirect':self.send_header('Location','/cookie');self.send_header('Set-Cookie','stage=redirect; Path=/; HttpOnly; SameSite=Lax')
        if self.path=='/cookie':self.send_header('Set-Cookie','alpha=one; Path=/; HttpOnly; SameSite=Lax');self.send_header('Set-Cookie','beta=two; Path=/; SameSite=Lax')
        if self.path=='/redirect':self.send_header('Location','/browser')
        if self.path=='/resource-redirect.js':self.send_header('Location','/resource-final.js')
        self.send_header('Content-Type',content_type);self.send_header('Content-Length',len(body));self.send_header('Cache-Control','public,max-age=3600');self.end_headers();self.wfile.write(body)
if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--port',type=int,default=18777);a=parser.parse_args();http.server.ThreadingHTTPServer(('127.0.0.1',a.port),Site).serve_forever()
