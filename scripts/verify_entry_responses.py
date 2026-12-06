#!/usr/bin/env python3
"""Exercise the CLI against controlled entry responses and compare recorded expectations.

Only report/error timestamps are removed. Retry counts distinguish the redirect
preflight (Accept: */*) from the actual page request (Accept: text/html,...), so
four exhausted page attempts are not confused with the additional preflight.
"""
import argparse
import collections
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

ROOT = pathlib.Path(__file__).resolve().parents[1]
HTML = ("<!doctype html><html lang='en'><head><title>Entry response fixture</title>"
        "</head><body><main><h1>Entry response fixture</h1><p>"
        + "A useful guide describes practical steps and clear examples for website visitors. " * 40
        + "</p></main></body></html>")
CASES = []
for status in (429, 503):
    for retry_after in (None, "0"):
        suffix = "missing-retry-after" if retry_after is None else "zero-retry-after"
        CASES.extend([
            dict(name=f"recover-{status}-{suffix}", rate=status, failures=2,
                 retry_after=retry_after, expected_attempts=3, expected_error=None),
            dict(name=f"exhaust-{status}-{suffix}", rate=status, failures=99,
                 retry_after=retry_after, expected_attempts=4, expected_error="rate-limited"),
        ])
CASES.extend([
    dict(name="empty-200", body="", expected_error="non-html"),
    dict(name="whitespace-200", body=" \t\r\n  ", expected_error="non-html"),
    dict(name="unicode-whitespace-200", body="\ufeff\u00a0\t\n", expected_error="non-html"),
    dict(name="empty-204", status=204, body="", expected_error="non-html"),
    dict(name="empty-404", status=404, body="", expected_error="non-html"),
    dict(name="missing-type-html", content_type=None, body=HTML, expected_error=None),
    dict(name="missing-type-plain", content_type=None, body="Plain API output", expected_error="non-html"),
    dict(name="missing-type-uppercase-html", content_type=None,
         body=HTML.replace("html", "HTML").replace("head", "HEAD").replace("body", "BODY"), expected_error=None),
    dict(name="uppercase-html-type", content_type="TEXT/HTML; charset=utf-8", body=HTML, expected_error=None),
    dict(name="missing-type-nonascii-tag-boundary", content_type=None,
         body=HTML.replace("<html ", "<htmlé ").replace("</html>", "</htmlé>"), expected_error=None),
    dict(name="missing-type-ascii-tag-suffix", content_type=None,
         body="<htmlish><title>Not an HTML root</title><p>Plain fragment</p></htmlish>", expected_error="non-html"),
    dict(name="json-200", content_type="application/json", body='{"ok":true}', expected_error="non-html"),
    dict(name="json-404", status=404, content_type="application/json", body='{"error":"missing"}', expected_error="non-html"),
    dict(name="html-403", status=403, body=HTML, expected_error="http-error"),
    dict(name="html-404", status=404, body=HTML, expected_error="http-error"),
    dict(name="redirect-404", redirect=True, expected_error="http-error"),
])


class Site(ThreadingHTTPServer):
    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.lock = threading.Lock()
        self.case = None
        self.requests = []
        self.attempts = collections.Counter()

    def reset(self, case):
        with self.lock:
            self.case = case
            self.requests = []
            self.attempts = collections.Counter()

    def snapshot(self):
        with self.lock:
            return list(self.requests)

    def handle_error(self, *_):
        # Redirect preflight cancels response bodies once it has the headers.
        pass


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_HEAD(self):
        self.respond(head=True)

    def do_GET(self):
        self.respond()

    def respond(self, head=False):
        path = urlsplit(self.path).path
        accept_headers = self.headers.get_all("Accept", [])
        accept = ", ".join(accept_headers)
        kind = "page" if any(value.startswith("text/html,") for value in accept_headers) else "preflight"
        with self.server.lock:
            case = self.server.case
            key = (kind, path)
            self.server.attempts[key] += 1
            attempt = self.server.attempts[key]
        status, content_type, body, extra = 200, "text/html; charset=utf-8", HTML, {}
        entry_path = "/" + case["name"]
        if path == "/robots.txt":
            content_type, body = "text/plain", "User-agent: *\nAllow: /\n"
        elif path == "/sitemap.xml":
            status, body = 404, "Not found"
        elif case.get("redirect") and path == entry_path:
            status, body, extra = 302, "Moved", {"Location": "/redirect-target-404"}
        elif case.get("redirect") and path == "/redirect-target-404":
            status = 404
        elif path == entry_path:
            if case.get("rate") and (kind == "preflight" or attempt <= case["failures"]):
                status, body = case["rate"], "Temporarily unavailable"
                if case.get("retry_after") is not None:
                    extra["Retry-After"] = case["retry_after"]
            else:
                status = case.get("status", 200)
                content_type = case.get("content_type", content_type)
                body = case.get("body", HTML)
        else:
            status, body = 404, "Unexpected request"
        record = dict(method=self.command, path=path, kind=kind, accept=accept,
                      acceptHeaders=accept_headers, status=status)
        with self.server.lock:
            self.server.requests.append(record)
        data = body.encode("utf-8")
        self.send_response(status)
        if content_type is not None:
            self.send_header("Content-Type", content_type)
        for name, value in extra.items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        if not head and status != 204:
            self.wfile.write(data)


def stable(document):
    """The selected title rule and snapshots have no live measurements."""
    return {key: value for key, value in document.items() if key != "timestamp"}


def run_tool(command, cwd, env, output):
    process = subprocess.run(command, cwd=cwd, env=env, text=True, capture_output=True, timeout=30)
    output.with_suffix(".stdout").write_text(process.stdout)
    output.with_suffix(".stderr").write_text(process.stderr)
    if output.is_file():
        document = json.loads(output.read_text())
    else:
        try:
            document = json.loads(process.stdout)
        except json.JSONDecodeError as error:
            raise RuntimeError(f"No JSON response from {command[0]}: {process.stdout!r} {process.stderr!r}") from error
        output.write_text(json.dumps(document, indent=2) + "\n")
    return process.returncode, document


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/sonjoo")
    parser.add_argument("--output", type=pathlib.Path, default=ROOT / "parity-artifacts/entry-responses")
    parser.add_argument("--case", action="append", dest="cases")
    args = parser.parse_args()
    binary, output = args.binary.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    expected = json.loads((ROOT / "tests/fixtures/entry-responses.json").read_text())
    with binary.open("rb") as stream:
        binary_hash = hashlib.file_digest(stream, "sha256").hexdigest()
    site = Site()
    worker = threading.Thread(target=site.serve_forever, daemon=True)
    worker.start()
    origin = f"http://127.0.0.1:{site.server_port}"
    rows, differences = [], []
    try:
        with tempfile.TemporaryDirectory(prefix="seo-entry-responses-") as temporary:
            temporary = pathlib.Path(temporary)
            config = temporary / "entry.toml"
            config.write_text("[crawler]\ntimeout_ms=1000\nmax_retry_after_ms=0\n"
                              "delay_ms=0\nper_host_delay_ms=0\n"
                              "[rules]\nenable=['core-title-present']\n"
                              "[external_links]\nenabled=false\n[output]\nsave=false\n")
            environment = dict(os.environ, SONJOO_HOME=str(temporary / "native"))
            for case in CASES:
                name = case["name"]
                if args.cases and name not in args.cases:
                    continue
                url = f"{origin}/{name}"
                site.reset(case)
                path = output / f"{name}.json"
                path.unlink(missing_ok=True)
                code, document = run_tool(
                    [str(binary), "audit", url, "--format", "json", "--no-save", "--no-render",
                     "--fail-under", "0", "--config", str(config), "-o", str(path)],
                    temporary, environment, path,
                )
                requests = site.snapshot()
                attempts = sum(row["kind"] == "page" and row["path"] == f"/{name}" for row in requests)
                headers = collections.Counter(
                    (row["kind"], row["method"], row["path"], tuple(row["acceptHeaders"]))
                    for row in requests
                )
                observed_requests = [[*key[:-1], list(key[-1]), count] for key, count in sorted(headers.items())]
                observed = json.loads(json.dumps(stable(document))
                                      .replace(origin, "http://fixture.test")
                                      .replace(origin.removeprefix("http://"), "fixture.test"))
                expected_report = expected[name]["document"]
                if not case["expected_error"]:
                    expected_report = {**expected_report, **expected["successfulReportFields"]}
                checks = {
                    "exitCode": code == (2 if case["expected_error"] else 0),
                    "response": observed == expected_report,
                    "requests": observed_requests == expected[name]["requests"],
                    "attempts": attempts == case.get("expected_attempts", 1),
                }
                row = dict(case=name, exitCode=code, pageAttempts=attempts, checks=checks)
                rows.append(row)
                if not all(checks.values()):
                    differences.append(dict(case=name, observed=observed, requests=observed_requests))
                print(json.dumps(row), flush=True)
    finally:
        site.shutdown()
        site.server_close()
        worker.join(timeout=2)
    summary = dict(nativeBinarySha256=binary_hash, scenarios=rows,
                   cases=len(rows), mismatches=len(differences),
                   normalization="The generated local origin is replaced and the top-level timestamp is omitted; request counts, codes, hints, messages and all other report fields remain exact.")
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    (output / "differences.json").write_text(json.dumps(differences, indent=2) + "\n")
    return int(bool(differences))


if __name__ == "__main__":
    sys.exit(main())
