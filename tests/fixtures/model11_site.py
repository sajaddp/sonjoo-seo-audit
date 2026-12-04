#!/usr/bin/env python3
"""Ten synthetic pages exercising the incomplete-perfect-score regression."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit


PAGES = {
    '': 'North Ridge public services',
    'services': 'Available services and hours',
    'rates': 'Rates and service charges',
    'guide': 'Guide to your first appointment',
    'locations': 'Accessibility and office locations',
    'contact': 'Contact the service team',
    'calculator': 'Estimate your service charge',
    'account/sign-in': 'Sign in to your account',
    'reference/notes': 'Service reference notes',
    'reference/terms': 'Service reference terms',
}
PUBLIC = tuple(PAGES)[:7]
MISSING_DESCRIPTIONS = {'services', 'guide', 'locations'}
UNLISTED_NOINDEX = {'reference/notes', 'reference/terms'}
MODES = {'healthy', 'metadata', 'security', 'defective', 'blocked-entry'}


class AuditSite(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_HEAD(self):
        self.do_GET(head=True)

    def do_GET(self, head=False):
        path = urlsplit(self.path).path
        mode, _, slug = path.lstrip('/').partition('/')
        origin = f'http://127.0.0.1:{self.server.server_port}'
        mime, status, headers = 'text/html; charset=utf-8', 200, {}
        if path == '/robots.txt':
            mime, body = 'text/plain', 'User-agent: *\nAllow: /\n'
        elif path == '/sitemap.xml':
            mime = 'application/xml'
            locations = ''.join(f'<url><loc>{origin}/{profile}/{page}</loc></url>'
                                for profile in sorted(MODES) for page in PUBLIC
                                if profile != 'blocked-entry' or page)
            body = f'<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{locations}</urlset>'
        elif mode not in MODES or slug not in PAGES:
            status, body = 404, '<!doctype html><title>Page unavailable</title>'
        else:
            title = PAGES[slug]
            noindex = slug == 'account/sign-in' or slug in UNLISTED_NOINDEX or (
                not slug and mode == 'blocked-entry')
            description = '' if mode in {'metadata', 'defective'} and slug in MISSING_DESCRIPTIONS else (
                f'<meta name="description" content="{title}. Find details and get help from the service team.">')
            robots = '<meta name="robots" content="noindex,follow">' if noindex else ''
            links = ''.join(f'<li><a href="/{mode}/{page}">{label}</a></li>' for page, label in PAGES.items())
            if slug == 'calculator':
                button = '' if mode == 'defective' else 'Calculate estimate'
                content = f'<label for="units">Units</label><input id="units" type="number"><button>{button}</button>'
            elif slug == 'account/sign-in':
                content = ('<form method="post"><label for="password">Password</label>'
                           '<input id="password" type="password" autocomplete="current-password">'
                           '<button>Sign in</button></form>')
            else:
                content = f'<p>{title}. Find the information you need before visiting the service office.</p>'
            if mode not in {'security', 'defective'} or slug not in PUBLIC:
                headers = {'X-Content-Type-Options': 'nosniff', 'X-Frame-Options': 'DENY',
                           'Referrer-Policy': 'strict-origin-when-cross-origin'}
            body = (f'<!doctype html><html lang="en"><head><meta charset="utf-8">'
                    f'<meta name="viewport" content="width=device-width, initial-scale=1">'
                    f'<title>{title}</title>{description}{robots}</head><body>'
                    f'<header><nav aria-label="Services"><ul>{links}</ul></nav></header>'
                    f'<main><h1>{title}</h1>{content}</main></body></html>')
        data = body.encode()
        self.send_response(status)
        self.send_header('Content-Type', mime)
        self.send_header('Content-Length', str(len(data)))
        for key, value in headers.items():
            self.send_header(key, value)
        self.end_headers()
        if not head:
            self.wfile.write(data)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--port', type=int, default=18767)
    args = parser.parse_args()
    ThreadingHTTPServer(('127.0.0.1', args.port), AuditSite).serve_forever()
