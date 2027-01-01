#!/usr/bin/env python3
"""Deterministic sites shared by the pinned reference and native implementation."""
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from threading import Event, Lock
from time import sleep
from urllib.parse import urlsplit
from xml.sax.saxutils import escape
import argparse
import gzip
import json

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
    def __init__(self, address, discovery=False):
        self.resume_requests = 0
        self.resume_release = Event()
        self.llms_requests = 0
        self.detail_requests = 0
        self.architecture_requests = 0
        self.extraction_requests = 0
        self.validation_phase = 'original'
        self.validation_requests = {}
        self.request_lock = Lock()
        self.discovery = discovery
        super().__init__(address, Handler)


def discovery_response(path, origin):
    if path == '/robots.txt':
        return 'text/plain', f'User-agent: *\nDisallow: /discovery/robots\nSitemap: {origin}/sitemap.xml\n'
    if path == '/sitemap.xml':
        return 'application/xml', (
            '<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
            f'<sitemap><loc>{origin}/discovery/pages.xml.gz</loc></sitemap></sitemapindex>'
        )
    if path == '/discovery/pages.xml.gz':
        locations = [
            f'{origin}/discovery/sitemap-only',
            f'{origin}/discovery/static?b=2&a=1&utm_source=sitemap#intro',
            f'{origin}/discovery/shared',
            f'{origin}/discovery/robots',
            f'{origin}/discovery/guide.pdf',
            f'{origin.replace("127.0.0.1", "localhost")}/discovery/other-host',
        ]
        xml = '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
        xml += ''.join(f'<url><loc>{escape(url)}</loc></url>' for url in locations)
        return 'application/gzip', gzip.compress((xml + '</urlset>').encode())
    if path == '/discovery/script.js':
        return 'text/javascript', '''
            for (const [url, label, rel] of [
                ['/discovery/static?utm_medium=render&b=2&a=1#copy', 'Static link copied'],
                ['/discovery/javascript?utm_campaign=live#inserted', 'JavaScript only'],
                ['/discovery/shared', 'JavaScript and sitemap'],
                ['/discovery/robots', 'Robots blocked'],
                ['/discovery/unfollowed', 'Unfollowed', 'nofollow'],
                ['/discovery/guide.pdf', 'A download'],
            ]) {
                const link = document.createElement('a');
                link.href = url;
                link.textContent = label;
                if (rel) link.rel = rel;
                document.querySelector('main').append(link);
            }
        '''
    if path == '/discovery':
        return 'text/html; charset=utf-8', (
            '<!doctype html><html lang="en"><head><title>URL discovery fixture</title></head>'
            '<body><main><h1>URL discovery</h1>'
            '<a href="/discovery/static?a=1&amp;b=2&amp;utm_source=raw#intro">Static link</a>'
            '<img src="/image.png" alt="Fixture image" width="1" height="1">'
            '</main><script src="/discovery/script.js"></script></body></html>'
        )
    if path.startswith('/discovery/'):
        return 'text/html; charset=utf-8', (
            f'<!doctype html><html lang="en"><head><title>{escape(path)}</title></head>'
            f'<body><main><h1>{escape(path)}</h1><p>{COPY}</p></main></body></html>'
        )
    return None


def extraction_response(path):
    root = '/custom-extraction'
    if path == f'{root}/render.js':
        return 200, 'text/javascript; charset=utf-8', '''
            const stock = document.createElement('span');
            stock.id = 'rendered-stock';
            stock.textContent = 'Available after rendering';
            document.querySelector('main').append(stock);
        '''
    if path == root:
        title, products = 'Extraction catalog', [('X-101', 'Oak chair'), ('X-202', 'Linen sofa')]
        links = f'<a href="{root}/alternate">Other collection</a>'
    elif path == f'{root}/alternate':
        title, products = 'Other collection', [('X-303', 'Glass lamp')]
        links = f'<a href="{root}">Extraction catalog</a>'
    else:
        return 404, 'text/plain; charset=utf-8', 'Unknown extraction fixture'
    articles = ''.join(
        f'<article data-product="{code}"><h2 class="product-name">{name}</h2><p>SKU: {code}</p></article>'
        for code, name in products
    )
    return 200, 'text/html; charset=utf-8', f'''<!doctype html>
        <html lang="en"><head><meta charset="utf-8"><title>{title}</title></head>
        <body><main><h1>{title}</h1>{articles}<p class="sheet-text">=2+2</p>
        <p class="short-name">Edited selection</p>
        <p class="product-markup"><strong>Sample &amp; proof</strong></p>{links}</main>
        <script src="{root}/render.js"></script></body></html>'''


def inventory_response(path, origin):
    root = '/page-inventory'
    if path == f'{root}/redirect':
        return 302, {'Location': f'{root}/alpha'}, 'Moved'
    if path == f'{root}/private-redirect':
        return 302, {'Location': f'{root}/zulu', 'Cache-Control': 'no-store'}, 'Private'
    if path == f'{root}/cookie-redirect':
        return 302, {'Location': f'{root}/alpha', 'Set-Cookie': 'example=fixture'}, 'Private'
    pages = {
        root: ('Product inventory', 'Overview of the collection', 'Collection hub'),
        f'{root}/alpha': ('Alpha catalog', 'SKU-482 summer essentials', 'First product collection'),
        f'{root}/zulu': ('Zulu catalog', 'Winter essentials', 'Second product collection'),
        f'{root}/missing-metadata': ('', '', 'Catalog listing'),
        f'{root}/noindex': ('Internal preview', 'SKU-482 reviewer access', 'Private catalog review'),
        f'{root}/unavailable': ('Unavailable item', '', 'Page unavailable'),
    }
    if path not in pages:
        return 404, {}, 'Unknown fixture URL'
    title, description, heading = pages[path]
    head = f'<link rel="canonical" href="{origin}{path}">'
    if title:
        head += f'<title>{title}</title>'
    if description:
        head += f'<meta name="description" content="{description}">'
    if path == f'{root}/noindex':
        head += '<meta name="robots" content="noindex, follow">'
    if path == f'{root}/alpha':
        head += f'''<meta charset="utf-8"><meta property="og:title" content="سلام Sonjoo">
            <meta property="og:image" content="{origin}/image.png">
            <meta property="og:image" content="{origin}/url-detail/asset.png">
            <meta property="og:url" content="{origin}{path}">
            <meta name="twitter:card" content="summary">
            <meta name="viewport" content="width=device-width">'''
    links = ''
    if path == root:
        links = ''.join(f'<a href="{url}">{url.rsplit("/", 1)[-1]}</a>' for url in pages if url != root)
        links += f'<a href="{root}/redirect">Redirect</a>'
        links += ''.join(
            f'<a href="{root}/queued-{index:02}" rel="nofollow">Queued {index}</a>'
            for index in range(60)
        )
    status = 404 if path == f'{root}/unavailable' else 200
    body = f'<!doctype html><html lang="en"><head>{head}</head><body><main><h1>{heading}</h1><p>{COPY}</p>{links}</main></body></html>'
    return status, {}, body


def architecture_response(path, origin):
    titles = {
        '/architecture-home': 'Architecture entry',
        '/architecture-guides/start': 'Guides overview',
        '/architecture-guides/topic': 'Topic guide',
        '/architecture-guides/deep': 'Deep reference',
        '/architecture-guides/lost': 'Unlinked guide',
        '/architecture-shop/catalog': 'Product catalog',
        '/architecture-shop/preview': 'Private preview',
        '/architecture-missing/expired': 'Expired resource',
        '/architecture-guides/queued': 'Unfetched guide',
    }
    if path == '/architecture-shop/redirect':
        return 301, {'Location': '/architecture-shop/catalog'}, 'Moved'
    if path not in titles:
        return 404, {}, 'Unknown fixture URL'
    destinations = {
        '/architecture-home': [('/architecture-guides/start', False), ('/architecture-shop/catalog', False),
                               ('/architecture-shop/preview', False), ('/architecture-guides/queued', True)],
        '/architecture-guides/start': [('/architecture-guides/topic', False), ('/architecture-missing/expired', False)],
        '/architecture-guides/topic': [('/architecture-guides/deep', False), ('/architecture-guides/start', False)],
        '/architecture-guides/deep': [('/architecture-guides/start', False)],
        '/architecture-shop/catalog': [('/architecture-guides/topic', False), ('/architecture-guides/topic', True),
                                       ('/architecture-shop/redirect', False)],
    }
    nofollow_attribute = ' rel="nofollow"'
    anchors = ''.join(
        f'<a href="{target}"{nofollow_attribute if nofollow else ""}>{titles.get(target, "Catalog redirect")}</a>'
        for target, nofollow in destinations.get(path, [])
    )
    directives = '<meta name="robots" content="noindex, follow">' if path.endswith('/preview') else ''
    title = titles[path]
    status = 410 if path.endswith('/expired') else 200
    body = (f'<!doctype html><html lang="en"><head><title>{title}</title>{directives}'
            f'<link rel="canonical" href="{origin}{path}"></head><body><main>'
            f'<h1>{title}</h1><p>{COPY}</p>{anchors}</main></body></html>')
    return status, {}, body


def detail_response(path, query, origin):
    root = '/url-detail'
    article = f'{root}/article?note=100%25&v=a%26b'
    if path == f'{root}/redirect':
        return 302, {'Location': article}, 'Moved'
    if path == f'{root}/loop':
        return 302, {'Location': f'{root}/loop-back'}, 'Moved'
    if path == f'{root}/loop-back':
        return 307, {'Location': f'{root}/loop'}, 'Moved'
    if path == f'{root}/missing':
        return 404, {}, '<!doctype html><html lang="en"><title>Missing article</title><h1>Missing article</h1></html>'
    if path == root:
        links = f'<a href="{escape(article)}">Measured article</a><a href="{root}/article?v=healthy">Healthy variant</a>'
        links += f'<a href="{root}/redirect">Moved article</a><a href="{root}/loop">Looping redirect</a>'
        title, metadata, heading = '<title>URL detail fixture</title>', '', 'URL detail fixture'
    elif path == f'{root}/article':
        title = '<title>The healthy article variant</title>' if query == 'v=healthy' else ''
        metadata = '''<meta name="description" content="Measured article description">
            <script type="application/ld+json">{"@context":"https://schema.org","@type":"Article","headline":"Measured article"}</script>
            <script type="application/ld+json">{broken json}</script>'''
        alternate = origin.replace('127.0.0.1', 'localhost')
        links = f'<a href="{root}/missing">Broken fixture destination</a>'
        links += f'<a href="{alternate}/healthy?token=fixture-query-private" rel="nofollow">External reference</a>'
        links += f'<img src="{root}/asset.png?token=fixture-resource-private" width="1" height="1" alt="Fixture image">'
        links += ''.join(
            f'<a href="{root}/queued-{index:02}" rel="nofollow">Queued {index}</a>' for index in range(32)
        )
        heading = 'Measured article'
    else:
        return 404, {}, 'Unknown fixture URL'
    body = f'''<!doctype html><html lang="en"><head><meta charset="utf-8">{title}{metadata}</head>
        <body><main><h1>{heading}</h1><h2>Stored evidence</h2><p>{COPY}</p>{links}</main></body></html>'''
    return 200, {'Set-Cookie': 'session=fixture-cookie-private; HttpOnly'}, body


def validation_response(path, query, origin, phase):
    root = '/fix-validation'
    linked_pages = [
        (f'{root}/missing?edition=guide%26notes&rev=1', 'Editorial guide'),
        (f'{root}/duplicate-a', 'First relationship page'),
        (f'{root}/duplicate-b', 'Second relationship page'),
        (f'{root}/other', 'Unaffected page'),
    ]
    titles = {
        root: 'A practical index of editing resources',
        f'{root}/missing': '' if phase == 'original' else 'A field guide to editing search snippets',
        f'{root}/duplicate-a': 'Practical editorial reference resources' if phase == 'original' else 'Editorial reference for content teams',
        f'{root}/duplicate-b': 'Practical editorial reference resources' if phase == 'original' else 'Search reference for technical editors',
        f'{root}/other': 'A reference for unaffected site sections',
    }
    if path not in titles:
        return 404, 'Unknown fixture URL'
    links = ''.join(f'<a href="{escape(url)}">{label}</a>' for url, label in linked_pages
                    if path == root and (phase != 'gap' or not url.endswith('/duplicate-b')))
    address = f'{origin}{path}' + (f'?{query}' if query else '')
    title = f'<title>{titles[path]}</title>' if titles[path] else ''
    body = f'''<!doctype html><html lang="en"><head><meta charset="utf-8">{title}
        <meta name="viewport" content="width=device-width, initial-scale=1">
        <link rel="canonical" href="{escape(address)}"><link rel="icon" href="/image.png">
        <meta name="description" content="A practical editing reference for site owners who want to improve search snippets with repeatable checks, documented evidence, and useful examples.">
        </head><body><main><h1>Editorial reference and measurement</h1><p>{COPY}</p>{links}</main></body></html>'''
    return 200, body


class Handler(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def do_POST(self):
        control = '/_fixture/fix-validation/'
        path = urlsplit(self.path).path
        phase = path.removeprefix(control)
        if not path.startswith(control) or phase not in ('original', 'gap', 'repaired'):
            self.send_error(404)
            return
        self.rfile.read(int(self.headers.get('Content-Length', 0)))
        with self.server.request_lock:
            self.server.validation_phase = phase
            if phase == 'original':
                self.server.validation_requests.clear()
        self.send_response(204)
        self.end_headers()

    def do_HEAD(self): self.do_GET(head=True)
    def do_GET(self, head=False):
        address = urlsplit(self.path)
        path = address.path
        status=200; content_type='text/html; charset=utf-8'; extra={}
        discovery = None
        if getattr(self.server, 'discovery', False):
            discovery = discovery_response(path, f'http://127.0.0.1:{self.server.server_port}')
        if path == '/llms.txt' and isinstance(self.server, FixtureServer):
            with self.server.request_lock:
                self.server.llms_requests += 1
        if (path == '/url-detail' or path.startswith('/url-detail/')) and isinstance(self.server, FixtureServer):
            with self.server.request_lock:
                self.server.detail_requests += 1
        if discovery is not None:
            content_type, body = discovery
        elif path == '/robots.txt':
            content_type='text/plain'; body=f'User-agent: *\nAllow: /\nDisallow: /custom-extraction/private\nSitemap: http://127.0.0.1:{self.server.server_port}/sitemap.xml\n'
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
        elif path == '/_fixture/detail-requests' and isinstance(self.server, FixtureServer):
            content_type = 'text/plain'
            with self.server.request_lock:
                body = str(self.server.detail_requests)
        elif path == '/_fixture/architecture-requests':
            content_type = 'text/plain'
            with self.server.request_lock:
                body = str(self.server.architecture_requests)
        elif path.startswith('/architecture-'):
            with self.server.request_lock:
                self.server.architecture_requests += 1
            status, extra, body = architecture_response(path, f'http://127.0.0.1:{self.server.server_port}')
        elif path == '/_fixture/extraction-requests':
            content_type = 'text/plain'
            with self.server.request_lock:
                body = str(self.server.extraction_requests)
        elif path == '/custom-extraction' or path.startswith('/custom-extraction/'):
            with self.server.request_lock:
                self.server.extraction_requests += 1
            status, content_type, body = extraction_response(path)
        elif path == '/_fixture/fix-validation/requests':
            content_type = 'application/json'
            with self.server.request_lock:
                body = json.dumps(self.server.validation_requests)
        elif path == '/fix-validation' or path.startswith('/fix-validation/'):
            request = f'{self.command} {path}' + (f'?{address.query}' if address.query else '')
            with self.server.request_lock:
                phase = self.server.validation_phase
                self.server.validation_requests[request] = self.server.validation_requests.get(request, 0) + 1
            status, body = validation_response(path, address.query, f'http://127.0.0.1:{self.server.server_port}', phase)
        elif path == '/healthy' and address.query == 'remove-title=1':
            body = page(self.server.server_port, path).replace(TITLE, '', 1)
        elif path == '/sitemap.xml': content_type='application/xml'; body=f'<?xml version="1.0" encoding="utf-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>http://127.0.0.1:{self.server.server_port}/healthy</loc></url></urlset>'
        elif path == '/redirect': status=301; extra['Location']='/healthy'; body='Moved'
        elif path == '/inventory/redirect': status=302; extra['Location']='/inventory/landing'; body='Moved'
        elif path == '/page-inventory' or path.startswith('/page-inventory/'):
            status, extra, body = inventory_response(path, f'http://127.0.0.1:{self.server.server_port}')
        elif path == '/url-detail' or (path.startswith('/url-detail/') and path != '/url-detail/asset.png'):
            status, extra, body = detail_response(path, address.query, f'http://127.0.0.1:{self.server.server_port}')
        elif path == '/cli-audit/':
            body = ''.join(f'<a href="/cli-audit/{i}">Article {i}</a>' for i in range(50))
        elif path == '/cli-audit/slow':
            body = '<a href="/cancel-slow">Slow article</a>'
        elif path.startswith('/cli-audit/'):
            body = '<p>Missing title, description and heading.</p>'
        elif path == '/crawl-redirect': status=302; extra['Location']='/crawl-branch/'; body='Moved'
        elif path == '/crawl-branch/':
            body='<!doctype html><html><head><title>Crawl branch</title><meta property="og:image" content="/crawl-fixture.png"></head><body><a href="first">First<img src="/crawl-fixture.png" alt="Fixture"></a><a href="second">Second</a></body></html>'
        elif path in ['/crawl-branch/first', '/crawl-branch/second']:
            if not head:
                sleep(.8)
            body=page(self.server.server_port,path)
        elif path == '/resume':
            with self.server.request_lock:
                self.server.resume_requests += 1
            body = '<title>Start</title><a href="/resume/next">Continue</a>'
        elif path == '/resume/next':
            if not self.server.resume_release.is_set():
                # The test terminates the first client before releasing this request.
                self.server.resume_release.wait(30)
                return
            body = '<title>Finish</title>'
        elif path == '/cancel-slow':
            if not head:
                sleep(5)
            body=page(self.server.server_port,path)
        elif path in ['/healthy','/broken','/empty','/noindex','/js-shell','/rich','/crawl','/answers','/answers/plan','/','/inventory','/inventory/a','/inventory/b','/inventory/landing']: body=page(self.server.server_port,path)
        elif path in ['/image.png', '/crawl-fixture.png', '/url-detail/asset.png']:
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
    parser = argparse.ArgumentParser()
    parser.add_argument('--port', type=int, default=18765)
    parser.add_argument('--discovery', action='store_true')
    args = parser.parse_args()
    FixtureServer(('127.0.0.1', args.port), discovery=args.discovery).serve_forever()
