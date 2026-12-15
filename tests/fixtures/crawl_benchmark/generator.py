#!/usr/bin/env python3
"""Deterministic, bounded loopback fixture. Run `generator.py --help` for its protocol."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import re
import sys
import threading
import time
from urllib.parse import urlsplit


DEFAULT_SCALE_PAGES = 10_000
TIERS = (100, 1000, DEFAULT_SCALE_PAGES)
PROFILES = ("baseline", "scale", "rendered", "recovery")
DEFINITIONS = Path(__file__).with_name("scenarios.json")
ASSETS = {"/assets/site.css": ("text/css", b"main { max-width: 70ch; }"),
          "/assets/site.js": ("text/javascript", b"document.documentElement.dataset.lab = 'ready';"),
          "/assets/logo.svg": ("image/svg+xml", b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><path d="M0 0h10v10H0z"/></svg>')}
MIXED_EXCLUDED = ("/private", "/filtered", "/orphan", "/sitemap-only")
SECTIONS = ("category", "listing", "article", "product")
NODE = re.compile(r"/(?:category|listing|article|product)/([0-9]{5,})\Z")


def check_count(value):
    if type(value) is not int or not 1 <= value <= sys.maxsize:
        raise ValueError("page-record budget must be positive and fit a Python collection size")
    return value


def definitions():
    data = json.loads(DEFINITIONS.read_text())
    if set(data["profiles"]) != set(PROFILES) or set(data["tiers"]) != set(map(str, TIERS)):
        raise ValueError("unexpected benchmark profiles or tiers")
    for profile, cases in data["profiles"].items():
        allowed = {"baseline": (100, 1000), "scale": (DEFAULT_SCALE_PAGES,),
                   "rendered": (100, 1000), "recovery": (DEFAULT_SCALE_PAGES,)}[profile]
        if not cases:
            raise ValueError(f"empty benchmark profile {profile}")
        for size, name, mode, policy, concurrency in cases:
            check_count(size)
            if (size not in allowed or name not in data["scenarios"]
                    or mode not in {"collection", "phases", "audit", "rendered", "recovery"}
                    or policy not in {"local-throughput", "production-default"}
                    or type(concurrency) is not int or not 1 <= concurrency <= 20
                    or (profile == "rendered") != (name == "rendered")
                    or (profile == "rendered") != (mode == "rendered")
                    or (profile == "recovery") != (mode == "recovery")):
                raise ValueError(f"invalid scenario in profile {profile}")
    return data


def node(index):
    return "/" if index == 0 else f"/{SECTIONS[(index - 1) % len(SECTIONS)]}/{index:05d}"


class Site:
    def __init__(self, name, size):
        self.size = check_count(size)
        settings = definitions()
        self.name = name
        self.layout = settings["scenarios"][name]
        self.seed = settings["seed"]
        if name == "mixed" and size < 8:
            raise ValueError("mixed scenarios require at least eight records")
        self.faults = (dict(zip(range(size - 6, size), (404, 410, 0, 302, 429, 503)))
                       if name == "mixed" else {})

    def links(self, index):
        fanout = self.layout["fanout"]
        first = index * fanout + 1
        # The fault nodes are leaves, so every child still has a healthy discovery route.
        links = [node(i) for i in range(first, min(first + fanout, self.size))]
        if index:
            links.append(node((index - 1) // fanout))
        for offset in range(self.layout["crossLinks"]):
            if self.size > 1:
                links.append(node((self.seed + index * 17 + offset * 31) % self.size))
        if not index and self.name == "mixed":
            links.extend(["/private", "/filtered", node(1) + "?utm_source=fixture", node(1)])
        return links

    def canonical(self, index):
        return node(1 if self.name == "mixed" and index == 2 else index)

    def oracle(self):
        # Inventory is derived directly from the indexed tree and the fault table.
        # It does not follow links or read HTTP responses from the fixture or Sonjoo.
        rows = []
        for index in range(self.size):
            status = self.faults.get(index, 200)
            effective = status if status in (0, 404, 410) else 200
            canonical = None
            if effective == 200:
                canonical = node(1 if status == 302 or (self.name == "mixed" and index == 2) else index)
            rows.append({"path": node(index), "status": effective,
                         "eligible": effective == 200 and status != 302,
                         "canonical": canonical, "redirect": node(1) if status == 302 else None,
                         "transient": status if status in (429, 503) else None,
                         "source": "entry" if index == 0 else "link"})
        broken_sources = {}
        if self.name == "mixed":
            fanout = self.layout["fanout"]
            for target in (self.size - 6, self.size - 5):
                sources = []
                for index in range(self.size):
                    if self.faults.get(index) in (0, 404, 410):
                        continue
                    effective = 1 if self.faults.get(index) == 302 else index
                    is_child = (target - 1) // fanout == effective
                    is_parent = effective > 0 and (effective - 1) // fanout == target
                    is_cross_link = any((target - self.seed - 17 * effective - 31 * i) % self.size == 0
                                        for i in range(self.layout["crossLinks"]))
                    if is_child or is_parent or is_cross_link:
                        sources.append(node(index))
                broken_sources[node(target)] = sorted(sources)
        return {"records": rows, "excluded": list(MIXED_EXCLUDED) if self.name == "mixed" else [],
                "sitemapOnly": "/sitemap-only" if self.name == "mixed" else None,
                "titleMissing": node(1) if self.size > 1 else None, "brokenSources": broken_sources}

    def html(self, index):
        title = "" if index == 1 else f"<title>Sonjoo fixture document {index}</title>"
        links = self.links(index)
        # Linked crawl scope works in HTML mode; verify extra Chromium-created anchors separately.
        anchors = "".join(f'<a href="{path}">Document {n}</a> ' for n, path in enumerate(links))
        if self.name == "rendered":
            navigation = (f"<nav>{anchors}</nav><nav id='links'></nav><script>const links=" + json.dumps(links) +
                          ";for(const [i,url] of links.entries()){const a=document.createElement('a');"
                          "a.href=url;a.dataset.labLink='yes';a.textContent='Document '+i;document.querySelector('#links').append(a)}"
                          "document.querySelector('main').dataset.rendered='yes';</script>")
        else:
            navigation = f"<nav>{anchors}</nav>"
        asset_tags = ("<link rel='stylesheet' href='/assets/site.css'><script defer src='/assets/site.js'></script>"
                      "<img src='/assets/logo.svg' alt='Fixture logo' width='24' height='24'>"
                      if self.name in ("resource-heavy", "rendered") else "")
        entity = json.dumps({"@context": "https://schema.org", "@type": "WebPage", "name": f"Document {index}"})
        digest = hashlib.sha256(f"{self.seed}/{index}".encode()).hexdigest()
        paragraphs = "".join(f"<p>Fixture section {digest[n:n + 8]} contains item {index} and reference {n}.</p>"
                             for n in range(0, 64, 8))
        padding = (f"<p>Details for document {index} ({digest}).</p>" *
                   ((self.layout["bodyBytes"] + index % 127) // 98))
        return (f"<!doctype html><html lang='en'><head><meta charset='utf-8'>{title}"
                f"<meta name='description' content='Local benchmark sample {index} with independent metadata.'>"
                f"<meta name='viewport' content='width=device-width, initial-scale=1'>"
                f"<link rel='canonical' href='{self.canonical(index)}'>"
                f"<script type='application/ld+json'>{entity}</script>{asset_tags}</head>"
                f"<body><main><h1>Fixture document {index}</h1>{paragraphs}{padding}</main>{navigation}</body></html>")

    def index(self, path):
        match = NODE.fullmatch(path)
        if not match or len(match[1]) > len(str(sys.maxsize)):
            return 0 if path == "/" else None
        index = int(match[1])
        return index if 0 < index < self.size and node(index) == path else None


class Fixture(HTTPServer):
    request_queue_size = 32

    def __init__(self, site):
        super().__init__(("127.0.0.1", 0), Handler)
        self.site = site
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.executor = ThreadPoolExecutor(max_workers=24)
        self.slots = threading.BoundedSemaphore(32)
        self.lock = threading.Lock()
        self.counts = Counter()
        self.statuses = Counter()
        self.retries = Counter()
        self.max_active = self.active = self.latency_ns = 0

    def process_request(self, request, address):
        self.slots.acquire()
        self.executor.submit(self.handle, request, address)

    def handle(self, request, address):
        try:
            request.settimeout(5)
            self.finish_request(request, address)
        except (ConnectionError, TimeoutError):
            pass
        finally:
            self.shutdown_request(request)
            self.slots.release()

    def server_close(self):
        super().server_close()
        self.executor.shutdown(wait=True)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        parts = urlsplit(self.path)
        fixture, path = self.server, parts.path
        site = fixture.site
        if path == "/__ready":
            self.respond(200, b"ready")
            return
        if path == "/__counts":
            with fixture.lock:
                requests = sum(fixture.counts.values())
            self.respond(200, str(requests).encode())
            return
        if path == "/__stats":
            with fixture.lock:
                snapshot = {"requests": sum(fixture.counts.values()),
                            "counts": dict(fixture.counts), "statuses": dict(fixture.statuses),
                            "maxActive": fixture.max_active, "handlerSeconds": fixture.latency_ns / 1e9}
            self.respond(200, json.dumps(snapshot).encode(), "application/json")
            return
        index = site.index(path)
        known = index is not None or path in ASSETS or path in MIXED_EXCLUDED or path in {
            "/robots.txt", "/sitemap.xml", "/llms.txt", "/malformed.xml", "/valid-sitemap.xml"
        }
        method = self.command
        start = time.monotonic_ns()
        status = 0
        with fixture.lock:
            fixture.active += 1
            fixture.max_active = max(fixture.max_active, fixture.active)
            key = path if known else "<other>"
            suffix = " (query)" if parts.query else ""
            fixture.counts[f"{method} {key}{suffix}"] += 1
            fault = site.faults.get(index)
            if fault in (429, 503):
                if method == "GET":
                    fixture.retries[index] += 1
                if method == "HEAD" or fixture.retries[index] > 1:
                    fault = None
        try:
            status, body, kind, headers = self.response(path, index, fault)
            self.respond(status, body, kind, headers)
        finally:
            with fixture.lock:
                fixture.statuses[str(status)] += 1
                fixture.active -= 1
                fixture.latency_ns += time.monotonic_ns() - start

    def response(self, path, index, fault):
        site = self.server.site
        if path == "/robots.txt":
            rules = "Disallow: /private\n" if site.name == "mixed" else ""
            return 200, f"User-agent: *\n{rules}Sitemap: {self.server.origin}/sitemap.xml\n".encode(), "text/plain", {}
        if path == "/sitemap.xml":
            paths = ["/", "/sitemap-only"] if site.name == "mixed" else ["/"]
            urls = "".join(f"<url><loc>{self.server.origin}{p}</loc></url>" for p in paths)
            if site.name == "mixed":
                return 200, (f'<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
                             f'<sitemap><loc>{self.server.origin}/valid-sitemap.xml</loc></sitemap>'
                             f'<sitemap><loc>{self.server.origin}/malformed.xml</loc></sitemap></sitemapindex>').encode(), "text/xml", {}
            return 200, f'<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{urls}</urlset>'.encode(), "text/xml", {}
        if path == "/valid-sitemap.xml" and site.name == "mixed":
            urls = "".join(f"<url><loc>{self.server.origin}{p}</loc></url>" for p in ("/", "/sitemap-only"))
            return 200, f'<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{urls}</urlset>'.encode(), "text/xml", {}
        if path == "/malformed.xml" and site.name == "mixed":
            return 200, b"<urlset><url><broken>", "text/xml", {}
        if path in ASSETS and site.name in ("rendered", "resource-heavy"):
            kind, content = ASSETS[path]
            return 200, content, kind, {}
        if path in MIXED_EXCLUDED and site.name == "mixed":
            return 200, b"<!doctype html><title>Out of scope</title>", "text/html", {}
        if fault == 0:
            time.sleep(1.25)
            return 200, b"Late response", "text/html", {}
        if fault in (404, 410):
            return fault, b"<!doctype html><title>Missing document</title>", "text/html", {}
        if fault == 302:
            return 302, b"", "text/plain", {"Location": node(1)}
        if fault in (429, 503):
            return fault, b"Retry fixture", "text/plain", {"Retry-After": "0"}
        if index is None:
            return 404, b"Unknown fixture resource", "text/plain", {}
        mobile = "<!-- mobile variant -->" if "Mobile" in self.headers.get("User-Agent", "") else ""
        return 200, (site.html(index) + mobile).encode(), "text/html; charset=utf-8", {}

    def respond(self, status, body, kind="text/plain", headers=None):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("serve", "oracle"))
    parser.add_argument("scenario", choices=definitions()["scenarios"])
    parser.add_argument("pages", type=int)
    args = parser.parse_args()
    try:
        site = Site(args.scenario, args.pages)
    except ValueError as error:
        parser.error(str(error))
    if args.command == "oracle":
        print(json.dumps(site.oracle()))
    else:
        with Fixture(site) as fixture:
            print(fixture.origin, flush=True)
            fixture.serve_forever()


if __name__ == "__main__":
    main()
