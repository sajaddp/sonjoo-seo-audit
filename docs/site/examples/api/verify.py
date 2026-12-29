#!/usr/bin/env python3
"""Run the HTTP API and Rust snippets copied verbatim from the documentation."""

import argparse
import gzip
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from contextlib import ExitStack
from pathlib import Path
from socket import socket
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[4]
CONTENT = ROOT / "docs/site/src/content/docs"
TITLE_RULE = "core-title-present"
CURRENT_SCORING_MODEL = 11
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def snippet(page, title):
    markdown = (CONTENT / page).read_text(encoding="utf-8")
    pattern = rf'^\x60{{3}}\w+ title="{re.escape(title)}"\n(.*?)^\x60{{3}}$'
    matches = re.findall(pattern, markdown, re.MULTILINE | re.DOTALL)
    if len(matches) != 1:
        raise ValueError(f"{page} should contain exactly one {title!r} code example")
    return matches[0]


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def request(base, path, *, token=None, payload=None, status=200):
    headers = {"X-Sonjoo-Token": token} if token else {}
    data = None
    if payload is not None:
        data = json.dumps(payload).encode()
        headers["Content-Type"] = "application/json"
    request = urllib.request.Request(base + path, data=data, headers=headers)
    try:
        response = HTTP.open(request, timeout=2)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        if response.status != status:
            raise RuntimeError(f"{path}: expected HTTP {status}, got {response.status}")
        if path.endswith("/export?format=json.gz"):
            assert response.headers.get_content_type() == "application/gzip"
            assert response.headers.get_filename().endswith(".json.gz")
            return json.loads(gzip.decompress(response.read()))
        return json.load(response)


def wait_for_port(process, log_path, read_port):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and process.poll() is None:
        try:
            port = read_port()
            with HTTP.open(f"http://127.0.0.1:{port}/", timeout=1):
                return port
        except urllib.error.HTTPError:
            # The fixture may return an HTTP error for / once it is listening.
            return port
        except (OSError, ValueError, KeyError):
            time.sleep(0.05)
    raise RuntimeError(f"Local process did not start.\n{log_path.read_text(encoding='utf-8')}")


def read_connections(work):
    return json.loads((work / "home/serve.json").read_text(encoding="utf-8"))


def check_routes(base, token):
    reference = (CONTENT / "api/reference.md").read_text(encoding="utf-8")
    listed = re.findall(r"^\| `([A-Z]+)` \| `(/api[^ `|]*)` \|", reference, re.MULTILINE)
    runtime = {
        (route["method"], route["path"])
        for route in request(base, "/api", token=token)["routes"]
    }
    documented = set(listed)
    if len(listed) != len(documented) or runtime != documented:
        raise RuntimeError(
            f"API reference differs from runtime. Missing: {sorted(runtime - documented)}. "
            f"Extra: {sorted(documented - runtime)}. Duplicates: {len(listed) - len(documented)}."
        )
    return len(documented)


def check_finding(output, target, *, rust=False):
    finding = json.loads(output)
    evidence = finding["details"] if rust else finding
    if (
        finding["ruleId"] != TITLE_RULE
        or finding["status"] != "fail"
        or evidence["pageUrl"] != target
        or evidence["found"] is not False
    ):
        raise RuntimeError(f"Unexpected title check: {finding!r}")


def check_evidence_responses(base, token, target):
    def api(path, **options):
        return request(base, "/api" + path, token=token, **options)

    def json_export(path):
        error = api(path + "/export?format=unknown", status=400)["error"]
        assert error["code"] == "invalid-option"
        assert set(error["details"]["allowed"]) == {"html", "client-html", "markdown", "json", "json.gz", "llm", "xlsx", "pdf"}
        report = api(path + "/export?format=json")
        assert api(path + "/export?format=json.gz") == report
        return report

    def run(save, categories, rules):
        started = api("/runs", status=202, payload={
            "url": target, "save": save, "categories": categories,
            "measureCwv": False,
            "config": {"rules": {"enable": rules}},
        })
        path = f"/runs/{started['runId']}"
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            state = api(path)
            if state["status"] == "complete":
                return path, state["auditId"]
            if state["status"] != "running":
                raise RuntimeError(f"Unexpected evidence audit state: {state!r}")
            time.sleep(0.05)
        raise TimeoutError(f"Evidence audit did not finish: {path}")

    envelope = {"audit", "result", "ruleMetadata", "categoryWeights"}
    pages = "/rules/geo-pay-per-crawl/pages"
    example = json.loads(snippet("api/runs-and-findings.md", "evidence-rule-pages.json")
                         .replace("https://example.com/", target))
    evidence_scope = (["geo"], ["geo-pay-per-crawl", "geo-semantic-html"])

    path, audit_id = run(False, *evidence_scope)
    assert audit_id is None
    retained = api(path + "/result")
    assert set(retained) == envelope and retained["audit"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert retained["result"]["run"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert retained["result"]["run"]["scoringRulesSelected"] is False
    assert retained["result"]["coverage"]["detail"] == "aggregated"
    assert api(path + pages) == example
    assert api(path + pages + "?status=issues") == {"total": 0, "pages": []}

    retained_export = json_export(path)
    assert "result" not in retained_export and retained_export["run"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert retained_export["coverage"]["detail"] == "per-page"
    before = api(path + "/save", payload={})["auditId"]

    _, after = run(True, *evidence_scope)
    path = f"/audits/{after}"
    saved = api(path)
    assert set(saved) == envelope and saved["audit"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert saved["audit"]["run"]["scoringVersion"] == saved["result"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert saved["audit"]["run"]["scoringRulesSelected"] is False
    assert saved["result"]["scoringRulesSelected"] is False
    assert "run" not in saved["result"] and saved["result"]["coverage"]["detail"] == "aggregated"
    assert saved["audit"]["overallScore"] is None and saved["result"]["overallScore"] is None
    category, = saved["result"]["categoryResults"]
    assert category["score"] is None
    assert all(row["advisory"] is True and row["score"] is None and row["weight"] == 0
               for row in category["results"])
    assert api(path + pages) == example

    saved_export = json_export(path)
    assert set(saved_export) == envelope and saved_export["result"]["run"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert saved_export["result"]["coverage"]["detail"] == "per-page"
    comparison = api(path + f"/compare?against={before}")
    assert comparison["current"]["scoringVersion"] == comparison["previous"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert comparison["scoreDelta"] is None and comparison["scoringModelChanged"] is False
    assert comparison["categoryDeltas"][0]["currentState"] == "evidence-only"
    assert comparison["categoryDeltas"][0]["delta"] is None
    assert api("/audits")[0]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert api("/domains")[0]["latest"]["scoringVersion"] == CURRENT_SCORING_MODEL
    assert api("/domains/127.0.0.1/trend")[0]["scoringVersion"] == CURRENT_SCORING_MODEL

    for rule, selected, role in (
        ("js-rendered-canonical", False, "not-applicable"),
        ("js-rendered-title", True, "not-applicable"),
    ):
        _, mixed_id = run(True, ["geo", "js"], ["geo-semantic-html", rule])
        path = f"/audits/{mixed_id}"
        mixed = api(path)
        assert mixed["audit"]["run"]["scoringRulesSelected"] is selected
        assert mixed["result"]["scoringRulesSelected"] is selected
        assert mixed["result"]["overallScore"] is None
        assert mixed["result"]["scoreReliability"]["state"] == "unavailable"
        row, = api(path + f"/rules/{rule}/pages")["pages"]
        assert row["status"] == "not-measured" and row["score"] is None
        assert row["scoringRole"] == role and row["reason"] == "needs-render", row
    print("Verified documented rule-page, report, export, comparison, and history response shapes.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sonjoo", type=Path, default=ROOT / "target/debug/sonjoo")
    args = parser.parse_args()
    if not args.sonjoo.is_file():
        parser.error("build Sonjoo with cargo build --locked --bin sonjoo or pass --sonjoo")

    with socket() as listener:
        listener.bind(("127.0.0.1", 0))
        fixture_port = listener.getsockname()[1]

    with TemporaryDirectory(prefix="sonjoo-api-docs-") as temporary, ExitStack() as stack:
        work = Path(temporary)
        env = {
            **os.environ,
            "SONJOO_HOME": str(work / "home"),
            "CARGO_TARGET_DIR": os.environ.get("CARGO_TARGET_DIR", str(ROOT / "target")),
            "BROWSER": "none",
            "NO_PROXY": "127.0.0.1",
            "no_proxy": "127.0.0.1",
        }
        fixture_log = work / "fixture.log"
        with fixture_log.open("w", encoding="utf-8") as log:
            fixture = subprocess.Popen(
                [sys.executable, ROOT / "tests/fixtures/sites.py", "--port", str(fixture_port)],
                cwd=work, env=env, stdout=log, stderr=subprocess.STDOUT,
            )
        stack.callback(stop, fixture)
        wait_for_port(fixture, fixture_log, lambda: fixture_port)

        sonjoo_log = work / "sonjoo.log"
        with sonjoo_log.open("w", encoding="utf-8") as log:
            server = subprocess.Popen(
                [args.sonjoo.resolve(), "serve", "--no-open", "--port", "0"],
                cwd=work, env=env, stdout=log, stderr=subprocess.STDOUT,
            )
        stack.callback(stop, server)
        port = wait_for_port(server, sonjoo_log, lambda: read_connections(work)["port"])

        token = read_connections(work)["token"]
        base = f"http://127.0.0.1:{port}"
        target = f"http://127.0.0.1:{fixture_port}/healthy?remove-title=1"
        unauthenticated = request(base, "/api/info", status=401)
        if unauthenticated["error"]["code"] != "unauthorized":
            raise RuntimeError(f"Unexpected authentication response: {unauthenticated!r}")
        print(f"Verified authentication and {check_routes(base, token)} HTTP routes.")

        preview = request(base, "/api/extraction/preview", token=token, payload={
            "rule": {"name": "Page heading", "method": "css", "expression": "main h1", "source": "original"},
            "html": "<main><h1>Sample product</h1></main>",
        })
        if preview["status"] != "matched" or preview["values"] != ["Sample product"]:
            raise RuntimeError(f"Unexpected extraction preview response: {preview!r}")

        started = request(
            base, "/api/runs", token=token,
            payload={"url": target, "save": False, "categories": ["core"]},
            status=202,
        )
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            current = request(base, "/api/runs/current", token=token)["run"]
            if current is None:
                break
            time.sleep(0.05)
        state = request(base, f"/api/runs/{started['runId']}", token=token)
        if state["status"] != "complete" or state["auditId"] is not None:
            raise RuntimeError(f"Expected a complete unsaved run, got {state!r}")

        for name, runner in (("audit-api.sh", "sh"), ("audit.mjs", "node"), ("audit.mts", "node")):
            (work / name).write_text(snippet("api/quickstart.md", name), encoding="utf-8")
            result = subprocess.check_output([runner, name, target], cwd=work, env=env, timeout=90)
            check_finding(result, target)
            print(f"Verified the {name} example.")

        check_evidence_responses(base, token, target)

        project = work / "embed"
        (project / "src").mkdir(parents=True)
        (work / "sonjoo-seo-audit").symlink_to(ROOT, target_is_directory=True)
        for name in ("Cargo.lock", "rust-toolchain.toml"):
            shutil.copyfile(ROOT / name, project / name)
        for name in ("Cargo.toml", "src/main.rs"):
            (project / name).write_text(snippet("rust/embedding.md", name), encoding="utf-8")
        result = subprocess.check_output(
            ["cargo", "run", "--offline", "--quiet", "--", target],
            cwd=project, env=env, timeout=420,
        )
        check_finding(result, target, rust=True)
        print("Verified the Rust embedding example.")


if __name__ == "__main__":
    main()
