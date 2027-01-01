"""Test Sonjoo's stdio server with the official Python and TypeScript MCP SDKs."""

import argparse
import asyncio
import json
import os
from pathlib import Path
import runpy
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


def verify_handshake_errors(binary, workspace):
    version = "io.modelcontextprotocol/protocolVersion"
    capabilities = "io.modelcontextprotocol/clientCapabilities"
    cases = [
        ("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}}, -32602, "server/discover"),
        ("tools/list", {}, -32602, version),
        ("tools/list", {"_meta": {version: MODERN_VERSION, capabilities: []}}, -32602, capabilities),
        ("server/discover", {"_meta": {version: "2099-01-01", capabilities: {}}}, -32022, "negotiation"),
    ]
    frames = "".join(
        json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params}) + "\n"
        for i, (method, params, _, _) in enumerate(cases)
    )
    proc = subprocess.run(
        [binary, "mcp"], input=frames, text=True, capture_output=True, check=True, timeout=15,
        cwd=workspace, env={**os.environ, "SONJOO_HOME": str(workspace / "handshakes")},
    )
    for i, (line, (_, _, code, hint)) in enumerate(zip(proc.stdout.splitlines(), cases, strict=True)):
        reply = json.loads(line)
        assert reply["jsonrpc"] == "2.0" and reply["id"] == i and "result" not in reply, reply
        error = reply["error"]
        assert error["code"] == code and MODERN_VERSION in error["message"] and hint in error["message"], reply


async def verify_python(binary, workspace, origin, config, mode):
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
        assert client.protocol_version == MODERN_VERSION, client.protocol_version
        schemas = {tool.name: tool.output_schema for tool in (await client.list_tools()).tools}
        assert {"audit_url", "audit_status", "get_findings", "get_rule_pages"} <= schemas.keys(), schemas.keys()
        for schema in schemas.values():
            if schema is not None:
                Draft7Validator.check_schema(schema)
        if mode == MODERN_VERSION:
            # A pinned Python client can call tools before it requests discovery.
            discovery = await client.session.send_discover(MODERN_VERSION)
            assert discovery["supportedVersions"] == [MODERN_VERSION], discovery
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

        rules = await call("list_rules", {"query": TITLE_RULE})
        assert any(rule["id"] == TITLE_RULE for rule in rules["items"]), rules

        inbox = home / "log-input"
        inbox.mkdir()
        (inbox / "access.log").write_text(
            '192.0.2.1 - - [10/Oct/2000:13:55:36 -0700] "GET /?token=SECRET HTTP/1.1" 200 42\n',
            encoding="utf-8",
        )
        denied = await client.call_tool("log_import", {"project": "other", "action": "status"})
        assert denied.is_error
        preview = await call("log_import", {"project": "fixture", "action": "preview", "files": ["access.log"]})
        assert preview["files"][0]["kept"] == 1
        assert all(value not in str(preview) for value in ("access.log", "192.0.2.1", "SECRET"))
        assert not (home / "logs/project-fixture.db").exists()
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

        denied = await client.call_tool("log_coverage", {"project": "fixture",
                                                        "coverage": {"dataset": "links", "verify": True}})
        assert denied.is_error
        url = f"{origin}/healthy?remove-title=1"
        run = await call("audit_url", {"url": url, "categories": ["core"], "save": True})
        async with asyncio.timeout(20):
            while run["state"] == "running":
                await asyncio.sleep(0.075)
                run = await call("audit_status", {"runId": run["runId"]})
        assert run["state"] == "completed" and run["auditId"], run

        finding, = (await call("get_findings", {"id": run["auditId"], "ruleId": TITLE_RULE}))["findings"]
        assert finding["ruleId"] == TITLE_RULE and finding["status"] == "fail" and url in finding["pages"], finding

        audit_id = run["auditId"]
        history = await call("list_audits", {})
        assert any(saved["auditId"] == audit_id for saved in history["items"]), history
        v3 = await call("get_findings", {"id": audit_id, "view": "summary-v3"})
        summary = v3["summary"]
        assert summary["schemaVersion"] == 3 and summary["scoringVersion"] == CURRENT_SCORING_MODEL
        assert summary["scoreHeadlineAvailable"] is False
        assert summary["score"] is None and summary["scoreState"] == "provisional", summary
        assert summary["provisionalScore"] is not None, summary
        assert any(row["ruleId"] == TITLE_RULE and row["failedPages"] == 1
                   for row in summary["findings"]), summary
        status = await call("audit_status", {"runId": run["runId"], "view": "summary-v3"})
        assert url not in str(v3) and "url" not in status, status
        assert status["summary"] == summary == run["summary"], status
        assert status["auditId"] == audit_id
        for retired in ("summary", "summary-v2"):
            rejected = await client.call_tool("get_findings", {"id": audit_id, "view": retired})
            assert rejected.is_error, rejected
        for fmt in ("summary-v3-json", "summary-json", "summary-v2-json"):
            output = subprocess.run(
                [str(binary), "report", audit_id, "--format", fmt],
                cwd=workspace, env={**os.environ, "SONJOO_HOME": str(home)},
                capture_output=True, text=True, timeout=10,
            )
            if fmt == "summary-v3-json":
                assert output.returncode == 0 and json.loads(output.stdout) == summary, output
            else:
                assert output.returncode == 2 and fmt in output.stderr, output
        evidence = await call("get_rule_pages", {
            "id": audit_id, "ruleId": TITLE_RULE, "limit": 1, "maxBytes": 12000,
        })
        assert evidence["pages"][0]["pageUrl"] == url, evidence

        view = "summary-v3"
        selected = await call("audit_url", {
            "url": f"{origin}/healthy", "categories": ["eeat", "geo"],
            "save": False, "waitS": 10, "view": view,
        })
        assert selected["state"] == "completed", selected
        polled = await call("audit_status", {"runId": selected["runId"], "view": view})
        findings = await call("get_findings", {"runId": selected["runId"], "view": view})
        for name, response in (("audit_url", selected), ("audit_status", polled), ("get_findings", findings)):
            assert response["view"] == view and response["summary"] == selected["summary"], response
            assert response["summary"]["schemaVersion"] == 3
            assert response["summary"]["score"] is None
            assert response["summary"]["scoringVersion"] == CURRENT_SCORING_MODEL
            validator = Draft7Validator(schemas[name])
            mismatched = {**response, "view": "summary-v2"}
            assert not validator.is_valid(mismatched), mismatched
            altered = dict(response["summary"])
            del altered["scoringVersion"]
            assert not validator.is_valid({**response, "summary": altered}), altered
    async with Client(parameters, mode=mode, read_timeout_seconds=15) as reader:
        saved = await reader.call_tool("audit_status", {"runId": run["runId"], "view": view})
        assert saved.structured_content == status, saved
        private = await reader.call_tool("audit_status", {"runId": selected["runId"]})
        assert private.is_error and "run-not-found" in private.content[0].text, private
    print(f"python-{mode}: connection, tool discovery and audit results passed", flush=True)


async def verify_reconnect(binary, workspace, origin, config, server):
    # Kill the actual worker while its second page is blocked. An independent
    # client must recover the first capture and publish exactly one report.
    home = workspace / "reconnect"
    args = ["mcp", "--allow-host", origin.removeprefix("http://"), "--config", str(config)]
    env = {"SONJOO_HOME": str(home), "NO_PROXY": "127.0.0.1"}
    params = StdioServerParameters(command=str(binary), args=args, cwd=workspace, env=env)
    url = f"{origin}/resume"
    start = {"url": url, "crawl": True, "save": True, "maxPages": 5, "discoverSitemaps": False,
             "config": {"rules": {"enable": [TITLE_RULE]}}}
    meta = {"io.modelcontextprotocol/protocolVersion": MODERN_VERSION, "io.modelcontextprotocol/clientCapabilities": {}}
    request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"_meta": meta, "name": "audit_url", "arguments": start}}
    async with asyncio.timeout(45), Client(params, read_timeout_seconds=20) as reader:
        worker = await asyncio.create_subprocess_exec(
            binary, *args, cwd=workspace, env={**os.environ, **env},
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
        )
        try:
            worker.stdin.write((json.dumps(request) + "\n").encode())
            reply = json.loads(await worker.stdout.readline())["result"]
            assert not reply.get("isError"), reply
            run_id = reply["structuredContent"]["runId"]
            key = {"runId": run_id}
            resume = {"url": url, "resumeRunId": run_id}
            async with asyncio.timeout(15):
                while True:
                    status = (await reader.call_tool("audit_status", key)).structured_content
                    assert status["state"] == "running", status
                    if status["progress"].get("crawled") == 1:
                        break
                    await asyncio.sleep(.1)
            assert (await reader.call_tool("audit_url", resume)).is_error
        finally:
            if worker.returncode is None:
                worker.kill()
            await worker.wait()
            server.resume_release.set()
        stopped = (await reader.call_tool("audit_status", key)).structured_content
        assert stopped["state"] == "interrupted" and stopped["nextAction"]["arguments"] == resume, stopped
        assert (await reader.call_tool("audit_url", {**resume, "maxPages": 2})).is_error
        assert (await reader.call_tool("audit_url", {**resume, "url": origin})).is_error
        result = await reader.call_tool("audit_url", {**resume, "waitS": 15})
        run = result.structured_content
        assert run and run["state"] == "completed" and run["runId"] == run_id, result
        assert run["diagnostics"]["maxPages"] == 5 and run["summary"]["coverage"]["measured"] == 2, run
        assert server.resume_requests == 1, server.resume_requests
    async with Client(params, read_timeout_seconds=15) as reader:
        assert (await reader.call_tool("audit_url", resume)).is_error
        status = (await reader.call_tool("audit_status", key)).structured_content
        assert status["auditId"] == run["auditId"] and status["summary"] == run["summary"]
        evidence = await reader.call_tool("get_rule_pages", {**key, "ruleId": TITLE_RULE})
        assert evidence.structured_content["total"] == 2, evidence
        history = await reader.call_tool("list_audits", {})
        assert len(history.structured_content["items"]) == 1, history
    print("Saved MCP run recovered after worker termination", flush=True)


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
        verify_handshake_errors(binary, workspace)
        config = workspace / "sonjoo.toml"
        config.write_text("[crawler]\nmax_pages = 1\n[output]\nsave = true\n", encoding="utf-8")
        origin = f"http://127.0.0.1:{server.server_port}"
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            subprocess.run(["node", str(HERE / "verify.mjs"), str(binary), origin, str(config)], check=True, timeout=120)
            asyncio.run(verify_python(binary, workspace, origin, config, "auto"))
            asyncio.run(verify_python(binary, workspace, origin, config, MODERN_VERSION))
            asyncio.run(verify_reconnect(binary, workspace, origin, config, server))
        finally:
            server.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
