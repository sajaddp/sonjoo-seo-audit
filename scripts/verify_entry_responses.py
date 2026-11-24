#!/usr/bin/env python3
"""Run both actual CLIs against identical entry responses and retain raw evidence.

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
import shutil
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


def counts(requests):
    result = collections.Counter((row["kind"], row["method"], row["path"]) for row in requests)
    return {" ".join(key): count for key, count in sorted(result.items())}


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
    parser.add_argument("--reference", type=pathlib.Path, default=ROOT.parent / "reference")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/seo-audit-with-rust")
    parser.add_argument("--output", type=pathlib.Path, default=ROOT / "parity-artifacts/entry-responses")
    parser.add_argument("--case", action="append", dest="cases")
    args = parser.parse_args()
    reference, binary, output = args.reference.resolve(), args.binary.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    pin = (ROOT / "reference/COMMIT").read_text().strip()
    actual_pin = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=reference, text=True).strip()
    if pin != actual_pin:
        raise RuntimeError(f"Reference pin mismatch: {actual_pin}")
    cargo = shutil.which("cargo") or str(pathlib.Path.home() / ".cargo/bin/cargo")
    build = subprocess.run([cargo, "build", "--locked", "--bin", "seo-audit-with-rust"], cwd=ROOT,
                           text=True, capture_output=True)
    (output / "build.log").write_text(build.stdout + build.stderr)
    if build.returncode:
        raise RuntimeError(f"Fresh native build failed; see {output / 'build.log'}")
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
            environment = dict(os.environ, SEO_AUDIT_HOME=str(temporary / "native"),
                               SEOMATOR_HOME=str(temporary / "reference"))
            for case in CASES:
                if args.cases and case["name"] not in args.cases:
                    continue
                url = origin + "/" + case["name"]
                records = []
                for label, prefix, cwd in (("reference", ["node", str(reference / "dist/cli.js")], reference),
                                            ("native", [str(binary)], ROOT)):
                    site.reset(case)
                    path = output / f"{case['name']}-{label}.json"
                    path.unlink(missing_ok=True)
                    code, document = run_tool(prefix + ["audit", url, "--format", "json", "--no-save",
                                                        "--no-cwv", "--fail-under", "0", "--config", str(config),
                                                        "-o", str(path)], cwd, environment, path)
                    requests = site.snapshot()
                    path.with_suffix(".requests.json").write_text(json.dumps(requests, indent=2) + "\n")
                    entry_attempts = sum(row["kind"] == "page" and row["path"] == "/" + case["name"]
                                         for row in requests)
                    records.append(dict(label=label, exitCode=code, document=document, requests=requests,
                                        entryAttempts=entry_attempts))
                reference_result, native = records
                problems = []
                if reference_result["exitCode"] != native["exitCode"]:
                    problems.append("exitCode")
                if stable(reference_result["document"]) != stable(native["document"]):
                    problems.append("errorOrStableReport")
                if counts(reference_result["requests"]) != counts(native["requests"]):
                    problems.append("requestCounts")
                def header_counts(requests):
                    return collections.Counter((row["kind"], row["method"], row["path"],
                                                tuple(row["acceptHeaders"])) for row in requests)
                if header_counts(reference_result["requests"]) != header_counts(native["requests"]):
                    problems.append("requestAcceptHeaders")
                expected_attempts = case.get("expected_attempts", 1)
                expected_error = case["expected_error"]
                for result in records:
                    if result["entryAttempts"] != expected_attempts:
                        problems.append(f"{result['label']}.expectedPageAttempts")
                    if result["document"].get("code") != expected_error:
                        problems.append(f"{result['label']}.expectedErrorCode")
                    if bool(result["document"].get("error")) != bool(expected_error):
                        problems.append(f"{result['label']}.expectedOutcome")
                row = dict(case=case["name"], referenceExit=reference_result["exitCode"], nativeExit=native["exitCode"],
                           referenceCode=reference_result["document"].get("code"), nativeCode=native["document"].get("code"),
                           expectedPageAttempts=expected_attempts, referencePageAttempts=reference_result["entryAttempts"],
                           nativePageAttempts=native["entryAttempts"], differences=problems)
                rows.append(row)
                if problems:
                    differences.append(dict(case=case["name"], fields=problems,
                                            reference=stable(reference_result["document"]),
                                            native=stable(native["document"]),
                                            referenceCounts=counts(reference_result["requests"]),
                                            nativeCounts=counts(native["requests"])))
                print(json.dumps(row), flush=True)
    finally:
        site.shutdown()
        site.server_close()
        worker.join(timeout=2)
    summary = dict(referenceCommit=pin, nativeBinarySha256=binary_hash, scenarios=rows,
                   cases=len(rows), mismatches=len(differences),
                   normalization="Only the top-level report/error timestamp is omitted; request counts, codes, hints, messages and all other report fields remain exact.")
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    (output / "differences.json").write_text(json.dumps(differences, indent=2) + "\n")
    return int(bool(differences))


if __name__ == "__main__":
    sys.exit(main())
