#!/usr/bin/env python3
"""Compare release Sonjoo binaries against the same deterministic loopback crawl."""

import argparse
from collections import Counter
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import platform
import resource
import statistics
import subprocess
import tempfile
import threading
import time
from urllib.parse import urlsplit


CONFIG = """[crawler]
delay_ms=0
per_host_delay_ms=0
per_host_concurrency=4
[external_links]
enabled=false
[output]
save=false
"""


def make_fixture(origin, count, style):
    paths = ["/"] + [f"/guide/{number}" for number in range(1, count)]
    text = (
        "Check your product pages, fix crawl errors, review accessibility, "
        "improve response time, and make useful information easier to find."
    )
    pages = {}
    for index, path in enumerate(paths):
        canonical = path if style == "healthy" or index < 2 else paths[index - 1]
        links = list(dict.fromkeys((
            paths[(index + 1) % count], paths[(index * 17 + 5) % count], paths[0],
        )))
        locales = ""
        if style == "rich":
            links.extend(paths[(index * 31 + offset) % count] for offset in range(min(24, count)))
            locales = "".join(
                f'<link rel="alternate" hreflang="{language}" '
                f'href="{origin}{paths[(index + offset) % count]}">'
                for offset, language in enumerate(("en", "fr", "de", "x-default"))
            )
        link_list = "".join(f'<li><a href="{href}">Guide {n}</a></li>' for n, href in enumerate(links))
        paragraphs = "".join(
            f"<p>{text} Example {index}.{n}.</p>" for n in range(18 if style == "rich" else 4)
        )
        document = (
            f'<!doctype html><html lang="en"><head><title>SEO field guide {index} | Sonjoo</title>'
            f'<meta name="description" content="Field guide {index} for a practical site review">\n'
            f'<link rel="canonical" href="{origin}{canonical}">{locales}</head><body><main>'
            f'<h1>SEO field guide {index}</h1><ul>{link_list}</ul>{paragraphs}</main></body></html>'
        )
        pages[path] = (200, "text/html; charset=UTF-8", document.encode())
    pages["/robots.txt"] = (
        200, "text/plain", f"User-agent: *\nAllow: /\nSitemap: {origin}/sitemap.xml\n".encode()
    )
    sitemap = (
        '<?xml version="1.0"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
        + "".join(f"<url><loc>{origin}{path}</loc></url>" for path in paths)
        + "</urlset>"
    )
    pages["/sitemap.xml"] = (200, "application/xml", sitemap.encode())
    return set(paths), pages


class FixtureServer(ThreadingHTTPServer):
    def __init__(self, count, style):
        super().__init__(("127.0.0.1", 0), FixtureHandler)
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.expected, self.pages = make_fixture(self.origin, count, style)
        self.lock = threading.Lock()
        self.requests = Counter()


class FixtureHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def handle(self):
        self.connection.settimeout(5)
        try:
            super().handle()
        except (BrokenPipeError, ConnectionResetError):
            # The CLI can close pooled connections when it exits.
            pass

    def respond(self):
        path = urlsplit(self.path).path
        with self.server.lock:
            self.server.requests[self.command, path] += 1
        status, media, body = self.server.pages.get(path, (404, "text/plain", b"Unknown path"))
        self.send_response(status)
        self.send_header("Content-Type", media)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    do_GET = respond
    do_HEAD = respond


def run_audit(label, binary, server, categories):
    with tempfile.TemporaryDirectory(prefix="sonjoo-bench-") as directory:
        home = Path(directory)
        config = home / "bench.toml"
        config.write_text(CONFIG, encoding="utf-8")
        output = home / "result.json"
        command = [
            str(binary), "audit", server.origin, "--crawl", "--max-pages", str(len(server.expected)),
            "--concurrency", "4", "--timeout", "1000", "--no-save", "--config", str(config),
            "--format", "json", "--output", str(output),
        ]
        if categories:
            command.extend(("--categories", categories))
        environment = {key: value for key, value in os.environ.items() if "PROXY" not in key.upper()}
        environment["SONJOO_HOME"] = str(home)
        with server.lock:
            server.requests.clear()
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        started = time.monotonic()
        process = subprocess.run(command, env=environment, cwd=home, capture_output=True, timeout=150)
        elapsed = time.monotonic() - started
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        if process.returncode:
            raise SystemExit(f"{label} returned {process.returncode}\n{process.stderr.decode(errors='replace')}")
        result = json.loads(output.read_text(encoding="utf-8"))

    coverage = result["coverage"]
    urls = coverage["pages"]
    expected_urls = {server.origin + path for path in server.expected}
    actual_urls = set(urls)
    if (
        actual_urls != expected_urls
        or len(urls) != len(expected_urls)
        or coverage["measured"] != len(expected_urls)
        or result["completionState"] != "completed"
    ):
        missing = sorted(expected_urls - actual_urls)
        unexpected = sorted(actual_urls - expected_urls)
        raise SystemExit(
            f"{label} failed coverage: {coverage['measured']} measured, {len(urls)} records, "
            f"{len(expected_urls)} expected, {result['completionState']}; "
            f"missing={missing}, unexpected={unexpected}"
        )

    with server.lock:
        requests = server.requests.copy()
    fetched_html = {path for method, path in requests if method == "GET" and path in server.expected}
    if fetched_html != server.expected or not requests["GET", "/robots.txt"]:
        raise SystemExit(f"{label} did not request all fixture pages and robots.txt")
    request_totals = Counter()
    for (method, path), count in requests.items():
        if path in server.expected:
            kind = "page"
        elif path in ("/robots.txt", "/sitemap.xml"):
            kind = path
        else:
            kind = "other"
        request_totals[f"{method} {kind}"] += count
    rules = {
        rule["ruleId"] for category in result["categoryResults"] for rule in category["results"]
    }
    if not rules:
        raise SystemExit(f"{label} produced no rule results")
    return rules, {
        "label": label,
        "seconds": elapsed,
        "cpu_s": (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime),
        "requests": dict(sorted(request_totals.items())),
        "score": result["overallScore"],
        "rule_ids": len(rules),
    }


def benchmark(binaries, count, style, repeats, categories):
    with FixtureServer(count, style) as server:
        fixture_thread = threading.Thread(target=server.serve_forever, daemon=True)
        fixture_thread.start()
        try:
            outcomes = []
            baseline_rules = None
            for trial in range(repeats + 1):
                shift = trial % len(binaries)
                for label, binary in binaries[shift:] + binaries[:shift]:
                    rules, measurements = run_audit(label, binary, server, categories)
                    if baseline_rules is None:
                        baseline_rules = rules
                    if rules != baseline_rules:
                        raise SystemExit(
                            f"{label} selected different rules. Missing {sorted(baseline_rules - rules)}. "
                            f"Unexpected {sorted(rules - baseline_rules)}."
                        )
                    row = {
                        "style": style, "pages": count, "trial": trial, "categories": categories,
                        **measurements,
                    }
                    outcomes.append(row)
                    print(json.dumps(row), flush=True)
            for label, _ in binaries:
                sample = [row for row in outcomes if row["label"] == label and row["trial"] > 0]
                print(json.dumps({"median": {
                    "label": label,
                    "pages": count,
                    "style": style,
                    "wall_s": statistics.median(row["seconds"] for row in sample),
                    "cpu_s": statistics.median(row["cpu_s"] for row in sample),
                }}), flush=True)
        finally:
            server.shutdown()
            fixture_thread.join()


def executable(value):
    path = Path(value).expanduser().resolve()
    if not path.is_file() or not os.access(path, os.X_OK):
        raise argparse.ArgumentTypeError(f"Expected an executable Sonjoo release binary at {path}")
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=executable, help="Baseline release binary")
    parser.add_argument("--candidate", required=True, type=executable, help="Candidate release binary")
    parser.add_argument("--original", type=executable, help="Optional original PR release binary")
    parser.add_argument("--counts", default=[1, 20], nargs="+", type=int)
    parser.add_argument("--style", choices=["healthy", "rich"], default="healthy")
    parser.add_argument("--repeats", default=3, type=int, help="Measured repetitions after one warmup")
    parser.add_argument("--categories", default="", help="Comma-separated categories, defaulting to all rules")
    args = parser.parse_args()
    if not all(1 <= count <= 1000 for count in args.counts):
        parser.error("Each count must be between 1 and 1,000 pages")
    if args.repeats < 1:
        parser.error("Repeat count must be positive")
    binaries = [("baseline", args.baseline), ("candidate", args.candidate)]
    if args.original:
        binaries.insert(1, ("original", args.original))
    versions = {}
    for label, path in binaries:
        digest = hashlib.sha256()
        with path.open("rb") as binary:
            for chunk in iter(lambda: binary.read(1024 * 1024), b""):
                digest.update(chunk)
        versions[label] = {"path": str(path), "sha256": digest.hexdigest()}
    print(json.dumps({
        "environment": platform.platform(),
        "binaries": versions,
        "policy": "loopback fixture, four workers, zero configured delays, robots enforced, external links disabled",
    }), flush=True)
    for count in args.counts:
        benchmark(binaries, count, args.style, args.repeats, args.categories)


if __name__ == "__main__":
    main()
