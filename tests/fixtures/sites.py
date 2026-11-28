#!/usr/bin/env python3
"""Deterministic sites shared by the pinned reference and native implementation."""
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from threading import Lock
from time import sleep
from urllib.parse import urlsplit
import argparse

COPY = ' '.join(['Search engines need accessible pages with clear titles, helpful descriptions and useful content. This guide explains practical website auditing with concrete evidence, accurate measurements and repeatable checks. Readers can review technical findings and decide which improvements matter for their own websites.'] * 8)
TITLE = '<title>A Practical Guide to Website SEO Auditing</title>'
def page(port, path):
    origin=f'http://127.0.0.1:{port}'
    head=f'<meta charset="utf-8">{TITLE}<meta name="description" content="Learn how to audit a website with practical technical checks, clear evidence, accessible content, useful reports, and repeatable measurements for your next project."><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="canonical" href="{origin}{path}"><link rel="icon" href="/favicon.ico">'
    if path == '/answers':
        return f'''<!doctype html><html lang="en"><head>{head}
        <meta name="robots" content="noindex"><meta property="og:type" content="article"></head>
        <body><main><article><h1>Returns guide</h1><a href="/answers/plan">View the plan</a>
        <p class="byline">Rana Example</p><time datetime="2026-01-01">January 1, 2026</time>
        <h2>What is the return window?</h2>
        <p>The return window is 30 days from delivery. See our <a href="#returns-policy">returns policy</a> for details.</p>
        <h2 id="returns-policy">Policy details</h2><p>Keep your receipt for a return.</p>
        </article></main></body></html>'''
    if path == '/answers/plan':
        return f'''<!doctype html><html lang="en"><head>{head}
        <link rel="llms" href="/missing-llms.txt"><link rel="describedby" href="/fallback/llms.txt">
        <script type="application/ld+json">{{"@context":"https://schema.org","@type":"Product","name":"Example plan"}}</script>
        </head><body><main><h1>Example plan</h1><p>{COPY}</p><button>Add to Cart</button></main></body></html>'''
    if path == '/rich':
        import json
        schema=json.dumps({'@context':'https://schema.org','@type':'Article','headline':'A practical audit guide','author':{'@type':'Person','name':'Sajad Dehshiri'},'datePublished':'2026-01-01','image':origin+'/image.png'})
        head+=f'<meta property="og:title" content="Website audit guide"><meta property="og:description" content="Practical website audits with evidence"><meta property="og:url" content="{origin}/rich"><meta property="og:type" content="article"><meta property="og:image" content="{origin}/image.png"><meta name="twitter:card" content="summary_large_image"><script type="application/ld+json">{schema}</script><link rel="alternate" hreflang="en" href="{origin}/healthy">'
        return f'<!doctype html><html lang="en"><head>{head}</head><body><header><nav><a href="/healthy">Guide</a></nav></header><main><h1>A practical audit guide</h1><p>{COPY}</p><img src="/image.png" alt="Website audit overview" width="800" height="600" loading="lazy"><form><label for="email">Email address</label><input id="email" type="email" autocomplete="email"><button type="submit">Subscribe</button></form></main><footer><a href="/privacy">Privacy policy</a><a href="/about">About us</a><a href="/contact">Contact</a></footer></body></html>'
    if path == '/crawl':
        return f'<!doctype html><html lang="en"><head>{head}</head><body><main><h1>Website audit hub</h1><p>{COPY}</p><a href="/healthy">Read guide</a><a href="/broken">Broken page</a><a href="/noindex">Staging guide</a></main></body></html>'
    if path.startswith('/inventory'):
        links = {
            '/inventory': '<a href="/inventory/a">First article</a><a href="/inventory/b">Second article</a>',
            '/inventory/a': '<a href="/inventory/missing">=SUM(1,2) فارسی &quot;guide&quot;</a>',
            '/inventory/b': '<a href="/inventory/missing" rel="nofollow">Second reference</a>' +
                ''.join(f'<a href="/inventory/extra-{i:02}" rel="nofollow">Extra {i}</a>' for i in range(28)),
            '/inventory/landing': '<a href="/inventory/should-not-expand">Outside the imported list</a>',
        }.get(path, '')
        return f'<!doctype html><html lang="en"><head>{head}</head><body><main><h1>Crawl inventory</h1><p>{COPY}</p>{links}</main></body></html>'
    if path == '/broken':
        return '<html><head><title>x</title></head><body><h1>First</h1><h1>Second</h1><img src="/missing.png"><a href="/gone">click here</a><a href="javascript:void(0)">bad</a><p>Thin content.</p></body></html>'
    if path == '/empty': return '<!doctype html><html><head></head><body></body></html>'
    if path == '/noindex': head+='<meta name="robots" content="noindex, nofollow">'
    if path == '/js-shell': return f'<!doctype html><html lang="en"><head>{head}</head><body><div id="root"></div><script>document.getElementById("root").innerHTML="<h1>Rendered website audit</h1><p>Rendered content is visible after JavaScript executes.</p>"</script></body></html>'
    return f'<!doctype html><html lang="en"><head>{head}</head><body><main><h1>A practical guide to website auditing</h1><h2>Measure what matters</h2><p>{COPY}</p></main></body></html>'

class FixtureServer(ThreadingHTTPServer):
    def __init__(self, address):
        self.llms_requests = 0
        self.request_lock = Lock()
        super().__init__(address, Handler)


class Handler(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def do_HEAD(self): self.do_GET(head=True)
    def do_GET(self, head=False):
        address = urlsplit(self.path)
        path = address.path
        status=200; content_type='text/html; charset=utf-8'; extra={}
        if path == '/llms.txt' and isinstance(self.server, FixtureServer):
            with self.server.request_lock:
                self.server.llms_requests += 1
        if path == '/robots.txt':
            content_type='text/plain'; body=f'User-agent: *\nAllow: /\nSitemap: http://127.0.0.1:{self.server.server_port}/sitemap.xml\n'
            body += 'User-agent: OAI-SearchBot\nDisallow: /answers\nUser-agent: OAI-SearchBot\nAllow: /%61nswers$\n'
            body += 'User-agent: GPTBot\nDisallow: /answers$\n'
            body += 'User-agent: Googlebot\nDisallow: /answers/plan\n'
            body += 'User-agent: Google-Extended\nDisallow: /answers$\n'
        elif path == '/llms.txt' and not self.headers.get('Host', '').startswith('localhost:'):
            content_type='text/plain; charset=utf-8'; body='# Example site\n\n> Site guide for agents\n'
        elif path in ['/llms.txt', '/fallback/llms.txt']:
            body='<!doctype html><html><body>HTML fallback</body></html>'
        elif path == '/_fixture/llms-requests' and isinstance(self.server, FixtureServer):
            content_type = 'text/plain'
            with self.server.request_lock:
                body = str(self.server.llms_requests)
        elif path == '/healthy' and address.query == 'remove-title=1':
            body = page(self.server.server_port, path).replace(TITLE, '', 1)
        elif path == '/sitemap.xml': content_type='application/xml'; body=f'<?xml version="1.0" encoding="utf-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>http://127.0.0.1:{self.server.server_port}/healthy</loc></url></urlset>'
        elif path == '/redirect': status=301; extra['Location']='/healthy'; body='Moved'
        elif path == '/inventory/redirect': status=302; extra['Location']='/inventory/landing'; body='Moved'
        elif path == '/crawl-redirect': status=302; extra['Location']='/crawl-branch/'; body='Moved'
        elif path == '/crawl-branch/':
            body='<!doctype html><html><head><title>Crawl branch</title></head><body><a href="first">First</a><a href="second">Second</a><img src="/crawl-fixture.png" alt="Fixture"></body></html>'
        elif path in ['/crawl-branch/first', '/crawl-branch/second']:
            if not head:
                sleep(.8)
            body=page(self.server.server_port,path)
        elif path == '/cancel-slow':
            if not head:
                sleep(5)
            body=page(self.server.server_port,path)
        elif path in ['/healthy','/broken','/empty','/noindex','/js-shell','/rich','/crawl','/answers','/answers/plan','/','/inventory','/inventory/a','/inventory/b','/inventory/landing']: body=page(self.server.server_port,path)
        elif path in ['/image.png', '/crawl-fixture.png']:
            import base64
            if head and path == '/crawl-fixture.png':
                sleep(.8)
            content_type='image/png'; body=base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=')
        else: status=404; body='<!doctype html><html><head><title>404 Page not found</title></head><body><h1>Page not found</h1></body></html>'
        data=body.encode() if isinstance(body,str) else body;self.send_response(status);self.send_header('Content-Type',content_type);self.send_header('Content-Length',str(len(data)));self.send_header('Cache-Control','public, max-age=3600');self.send_header('X-Content-Type-Options','nosniff');self.send_header('Referrer-Policy','strict-origin-when-cross-origin')
        for k,v in extra.items():self.send_header(k,v)
        self.end_headers()
        if not head:self.wfile.write(data)
    def log_message(self,*args):pass
if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('--port',type=int,default=18765);args=parser.parse_args();FixtureServer(('127.0.0.1',args.port)).serve_forever()
