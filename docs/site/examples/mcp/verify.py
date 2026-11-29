"""Test Sonjoo's stdio server with the official Python and TypeScript MCP SDKs."""

import argparse
import asyncio
import os
from pathlib import Path
import runpy
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from mcp import Client, StdioServerParameters


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
MODERN_VERSION = "2026-07-28"
TITLE_RULE = "core-title-present"


async def verify_python(binary, workspace, origin, config, mode, expected_version):
    address = origin.removeprefix("http://")
    parameters = StdioServerParameters(
        command=str(binary),
        args=["mcp", "--allow-host", address, "--config", str(config)],
        cwd=workspace,
        env={
            "SONJOO_HOME": str(workspace / f"python-{mode}"),
            "NO_PROXY": "127.0.0.1",
            "no_proxy": "127.0.0.1",
        },
    )

    async with asyncio.timeout(45), Client(parameters, mode=mode, read_timeout_seconds=15) as client:
        assert client.protocol_version == expected_version, client.protocol_version
        tools = {tool.name for tool in (await client.list_tools()).tools}
        assert {"audit_url", "audit_status", "get_findings", "get_rule_pages"} <= tools, tools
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
            return result.structured_content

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
        compact = await call("get_findings", {"id": audit_id, "view": "summary"})
        assert compact["view"] == "summary"
        assert {"ruleId": TITLE_RULE, "status": "fail", "affectedPages": 1} in compact["summary"]["findings"]
        assert url not in str(compact), compact
        status = await call("audit_status", {"runId": run["runId"], "view": "summary"})
        assert "url" not in status and status["summary"] == compact["summary"], status
        evidence = await call("get_rule_pages", {
            "id": audit_id, "ruleId": TITLE_RULE, "limit": 1, "maxBytes": 12000,
        })
        assert evidence["pages"][0]["pageUrl"] == url, evidence
    print(f"python-{mode}: connection, tool discovery and audit results passed", flush=True)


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
