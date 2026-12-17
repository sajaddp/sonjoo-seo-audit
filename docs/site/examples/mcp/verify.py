"""Test Sonjoo's stdio server with the official Python and TypeScript MCP SDKs."""

import argparse
import asyncio
from contextlib import closing
import json
import os
from pathlib import Path
import runpy
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from jsonschema import Draft7Validator
from mcp import Client, StdioServerParameters


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
MODERN_VERSION = "2026-07-28"
TITLE_RULE = "core-title-present"
CURRENT_SCORING_MODEL = 11
V1_SUMMARY_FIELDS = {
    "schemaVersion", "score", "pages", "completionState", "coverage", "ruleCoverage",
    "scoreCapped", "gateExitCode", "findings", "omittedFindings",
}


async def verify_python(binary, workspace, origin, config, mode, expected_version):
    address = origin.removeprefix("http://")
    home = workspace / f"python-{mode}"
    parameters = StdioServerParameters(
        command=str(binary),
        args=["mcp", "--allow-host", address, "--config", str(config)],
        cwd=workspace,
        env={
            "SONJOO_HOME": str(home),
            "SONJOO_LOG_PROJECT": "fixture",
            "NO_PROXY": "127.0.0.1",
            "no_proxy": "127.0.0.1",
        },
    )

    async with asyncio.timeout(45), Client(parameters, mode=mode, read_timeout_seconds=15) as client:
        assert client.protocol_version == expected_version, client.protocol_version
        schemas = {tool.name: tool.output_schema for tool in (await client.list_tools()).tools}
        assert {"audit_url", "audit_status", "get_findings", "get_rule_pages"} <= schemas.keys(), schemas.keys()
        for schema in schemas.values():
            if schema is not None:
                Draft7Validator.check_schema(schema)
        if mode == MODERN_VERSION:
            # A pinned Python client can call tools before it requests discovery.
            discovery = await client.session.send_discover(MODERN_VERSION)
            assert MODERN_VERSION in discovery["supportedVersions"], discovery
            assert discovery["_meta"]["io.modelcontextprotocol/serverInfo"]["name"] == "sonjoo", discovery
        else:
            assert client.server_info is not None and client.server_info.name == "sonjoo", client.server_info

        async def call(tool, arguments):
            result = await client.call_tool(tool, arguments)
            assert not result.is_error and result.structured_content is not None, result
            payload = result.structured_content
            Draft7Validator(schemas[tool]).validate(payload)
            text = json.loads(next(block.text for block in result.content if block.type == "text"))
            assert payload == ({"items": text} if isinstance(text, list) else text)
            return payload

        inbox = home / "log-input"
        inbox.mkdir()
        (inbox / "access.log").write_text(
            '192.0.2.1 - - [10/Oct/2000:13:55:36 -0700] "GET /?token=SECRET HTTP/1.1" 200 42\n',
            encoding="utf-8",
        )
        denied = await client.call_tool("log_import", {"project": "other", "action": "status"})
        assert denied.is_error
        progress = await call("log_import", {"project": "fixture", "action": "import", "files": ["access.log"]})
        while progress["state"] == "running":
            await asyncio.sleep(.05)
            progress = await call("log_import", {"project": "fixture", "action": "status"})
        assert progress["events"] == 1 and progress["state"] == "complete", progress
        assert "SECRET" not in str(progress) and "192.0.2.1" not in str(progress)

        activity = await call("log_crawlers", {"project": "fixture", "query": {"group": "ip"}})
        assert activity["matched"] == 1 and activity["rows"][0]["key"].startswith("ip-")
        assert "SECRET" not in str(activity) and "192.0.2.1" not in str(activity)
        daily = await call("log_crawlers", {"project": "fixture", "query": {"group": "day", "sort": "most"}})
        assert daily["overview"]["distinctUrls"] == 1 and daily["overview"]["botEvents"] == 0
        requests = await call("log_crawlers", {"project": "fixture", "query": {
            "group": "day", "requestsFor": daily["rows"][0]["key"],
        }})
        event, = requests["rows"]
        assert event["line"] == 1 and event["bytes"]["average"] == 42 and event["durationUs"]["samples"] == 0
        assert "SECRET" not in str(requests) and "192.0.2.1" not in str(requests)
        (inbox / "urls.csv").write_text("url,links\nhttps://site.test/a,33\n", encoding="utf-8")
        dataset = {"file": "urls.csv", "name": "links", "csv": True, "date": "2026-03-01"}
        added = await call("log_import", {"project": "fixture", "action": "dataset", "dataset": dataset})
        assert added["dataset"]["urls"] == 1
        coverage = await call("log_coverage", {"project": "fixture", "coverage": {"dataset": "links"}})
        assert coverage["counts"] == {"unobserved": 1, "unresolved": 1}
        assert "site.test" not in str(coverage) and "SECRET" not in str(coverage)
        denied = await client.call_tool("log_import", {"project": "fixture", "action": "dataset",
                                                        "dataset": {"name": "test", "audit": "other"}})
        assert denied.is_error
        denied = await client.call_tool("log_crawlers", {"project": "fixture", "query": {"verify": True}})
        assert denied.is_error

        url = f"{origin}/healthy?remove-title=1"
        run = await call("audit_url", {"url": url, "categories": ["core"], "save": True})
        async with asyncio.timeout(20):
            while run["state"] == "running":
                await asyncio.sleep(0.075)
                run = await call("audit_status", {"runId": run["runId"]})
        assert run["state"] == "completed" and run["summary"]["auditId"], run

        finding, = (await call("get_findings", {"id": run["summary"]["auditId"], "ruleId": TITLE_RULE}))["findings"]
        assert finding["ruleId"] == TITLE_RULE and finding["status"] == "fail" and url in finding["pages"], finding

        audit_id = run["summary"]["auditId"]
        history = await call("list_audits", {})
        assert any(saved["auditId"] == audit_id for saved in history["items"]), history
        compact = await call("get_findings", {"id": audit_id, "view": "summary"})
        assert compact["view"] == "summary"
        assert {"ruleId": TITLE_RULE, "status": "fail", "affectedPages": 1} in compact["summary"]["findings"]
        assert url not in str(compact), compact
        status = await call("audit_status", {"runId": run["runId"], "view": "summary"})
        assert "url" not in status and status["summary"] == compact["summary"], status
        v3 = await call("get_findings", {"id": audit_id, "view": "summary-v3"})
        summary = v3["summary"]
        assert summary["schemaVersion"] == 3 and summary["scoringVersion"] == CURRENT_SCORING_MODEL
        assert summary["scoreHeadlineAvailable"] is False
        assert summary["score"] is None and summary["scoreState"] == "provisional", summary
        assert summary["provisionalScore"] is not None, summary
        assert any(row["ruleId"] == TITLE_RULE and row["failedPages"] == 1
                   for row in summary["findings"]), summary
        status = await call("audit_status", {"runId": run["runId"], "view": "summary-v3"})
        assert status["summary"] == summary, status
        evidence = await call("get_rule_pages", {
            "id": audit_id, "ruleId": TITLE_RULE, "limit": 1, "maxBytes": 12000,
        })
        assert evidence["pages"][0]["pageUrl"] == url, evidence

        for view, version in (("summary", 1), ("summary-v2", 2)):
            selected = await call("audit_url", {
                "url": f"{origin}/healthy", "categories": ["eeat", "geo"],
                "save": False, "waitS": 10, "view": view,
            })
            assert selected["state"] == "completed", selected
            polled = await call("audit_status", {"runId": selected["runId"], "view": view})
            findings = await call("get_findings", {"runId": selected["runId"], "view": view})
            for name, response in (("audit_url", selected), ("audit_status", polled), ("get_findings", findings)):
                assert response["view"] == view and response["summary"] == selected["summary"], response
                check_summary(response["summary"], version, None, CURRENT_SCORING_MODEL)
                validator = Draft7Validator(schemas[name])
                mismatched = {**response, "view": "summary-v2" if version == 1 else "summary"}
                assert not validator.is_valid(mismatched), mismatched
                altered = dict(response["summary"])
                if version == 1:
                    altered["scoringVersion"] = CURRENT_SCORING_MODEL
                else:
                    del altered["scoringVersion"]
                assert not validator.is_valid({**response, "summary": altered}), altered

        archived = {
            "schemaVersion": 4, "url": url, "overallScore": 67, "crawledPages": 1,
            "categoryResults": [], "run": {"scoringVersion": 8},
        }
        with closing(sqlite3.connect(home / "audits.db")) as db, db:
            for audit_id, report in (("archived-v8", archived), ("archived-unrecorded", {**archived, "run": {}})):
                db.execute(
                    "INSERT INTO native_audits(audit_id, domain, source, result) VALUES (?, ?, ?, ?)",
                    (audit_id, "127.0.0.1", "cli", json.dumps(report)),
                )
        for audit_id, model in (("archived-v8", 8), ("archived-unrecorded", None)):
            legacy = await call("get_findings", {"id": audit_id, "view": "summary"})
            updated = await call("get_findings", {"id": audit_id, "view": "summary-v2"})
            check_summary(legacy["summary"], 1, 67, model)
            check_summary(updated["summary"], 2, 67, model)
            for summary, format_name in ((legacy["summary"], "summary-json"), (updated["summary"], "summary-v2-json")):
                output = subprocess.run(
                    [str(binary), "report", audit_id, "--format", format_name],
                    cwd=workspace, env={**os.environ, "SONJOO_HOME": str(home)},
                    check=True, capture_output=True, text=True, timeout=10,
                )
                assert json.loads(output.stdout) == summary
    print(f"python-{mode}: connection, tool discovery and audit results passed", flush=True)


def check_summary(summary, version, score, model):
    expected_fields = V1_SUMMARY_FIELDS | ({"scoringVersion"} if version == 2 else set())
    assert summary.keys() == expected_fields, summary
    assert summary["schemaVersion"] == version and summary["score"] == score, summary
    if version == 2:
        assert summary["scoringVersion"] == model, summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    name = "sonjoo.exe" if os.name == "nt" else "sonjoo"
    parser.add_argument("--sonjoo", type=Path, default=ROOT / "target" / "debug" / name)
    binary = parser.parse_args().sonjoo.resolve()
    if not binary.is_file():
        parser.error("build Sonjoo with cargo build --locked --bin sonjoo or pass --sonjoo")

    fixture = runpy.run_path(str(ROOT / "tests" / "fixtures" / "sites.py"))["FixtureServer"]
    with TemporaryDirectory(prefix="sonjoo-mcp-sdk-") as directory, fixture(("127.0.0.1", 0)) as server:
        workspace = Path(directory)
        config = workspace / "sonjoo.toml"
        config.write_text("[crawler]\nmax_pages = 1\n[output]\nsave = true\n", encoding="utf-8")
        origin = f"http://127.0.0.1:{server.server_port}"
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            subprocess.run(["node", str(HERE / "verify.mjs"), str(binary), origin, str(config)], check=True, timeout=120)
            asyncio.run(verify_python(binary, workspace, origin, config, "legacy", "2025-11-25"))
            asyncio.run(verify_python(binary, workspace, origin, config, MODERN_VERSION, MODERN_VERSION))
        finally:
            server.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
