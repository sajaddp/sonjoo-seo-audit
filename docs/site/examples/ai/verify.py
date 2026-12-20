"""Exercise the documented AEO and MCP examples against the local fixture."""

import argparse
from itertools import count
import json
import os
from pathlib import Path
from queue import Queue
import re
import runpy
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic, sleep


ROOT = Path(__file__).resolve().parents[4]
DOCS = ROOT / "docs/site/src/content/docs/ai"
FIXTURE_ADDRESS = "127.0.0.1:18765"
TITLE_RULE = "core-title-present"
EXAMPLES = re.compile(r"<!-- docs-test:(\S+) -->\n~~~\w+\n(.*?)\n~~~", re.DOTALL)


def snippet(page, name):
    examples = dict(EXAMPLES.findall((DOCS / page).read_text(encoding="utf-8")))
    return examples[name]


def verify_aeo(workspace, env, origin):
    result = subprocess.run(
        ["sh", "-eu"], cwd=workspace, env=env, text=True,
        input=snippet("review-reports.md", "aeo-return-window"),
        capture_output=True, timeout=30,
    )
    assert result.returncode == 0, result.stderr
    evidence = json.loads(result.stdout)
    assert evidence["state"] == "answer-found", evidence
    assert "30 days from delivery" in evidence["passage"], evidence
    assert evidence["evidenceUrl"] == f"{origin}/answers", evidence


def verify_mcp(workspace, env, address, binary):
    launch = json.loads(snippet("mcp.md", "mcp-local-server"))
    target = json.loads(snippet("mcp.md", "mcp-title-audit"))
    assert launch["command"] == "sonjoo"
    target["url"] = target["url"].replace(FIXTURE_ADDRESS, address)
    arguments = [address if arg == FIXTURE_ADDRESS else arg for arg in launch["args"]]
    process = subprocess.Popen(
        [binary, *arguments], cwd=workspace, env=env, text=True,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    )
    responses = Queue()
    request_ids = count(1)

    def read_responses():
        for line in process.stdout:
            responses.put(json.loads(line))
        responses.put(None)

    reader = Thread(target=read_responses, daemon=True)
    reader.start()

    def request(method, params):
        request_id = next(request_ids)
        params["_meta"] = {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        }
        request_data = {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        process.stdin.write(json.dumps(request_data) + "\n")
        process.stdin.flush()
        response = responses.get(timeout=10)
        assert response and response.get("id") == request_id and "error" not in response, response
        return response["result"]

    def call(name, arguments):
        result = request("tools/call", {"name": name, "arguments": arguments})
        assert not result.get("isError"), result
        return json.loads(result["content"][0]["text"])

    try:
        discovery = request("server/discover", {})
        assert discovery["supportedVersions"] == ["2026-07-28"]
        assert discovery["_meta"]["io.modelcontextprotocol/serverInfo"]["name"] == "sonjoo"
        run = call("audit_url", target)
        run_id = run["runId"]
        deadline = monotonic() + 15
        while run["state"] == "running" and monotonic() < deadline:
            sleep(0.1)
            run = call("audit_status", {"runId": run_id})
        assert run["state"] == "completed" and run["auditId"], run
        saved = call("get_findings", {"id": run["auditId"], "ruleId": TITLE_RULE})
        finding, = saved["findings"]
        assert finding["ruleId"] == TITLE_RULE and finding["status"] == "fail", finding
        assert target["url"] in finding["pages"], finding
        assert "no <title> tag" in finding["message"].lower(), finding
    finally:
        process.stdin.close()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        reader.join()
        process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sonjoo", type=Path, default=ROOT / "target/debug/sonjoo")
    binary = parser.parse_args().sonjoo.resolve()
    if not binary.is_file():
        parser.error("build Sonjoo with cargo build --locked --bin sonjoo or pass --sonjoo")

    fixture = runpy.run_path(str(ROOT / "tests/fixtures/sites.py"))["FixtureServer"]
    with TemporaryDirectory(prefix="sonjoo-docs-ai-") as temporary, fixture(("127.0.0.1", 0)) as server:
        workspace = Path(temporary)
        bin_dir = workspace / "bin"
        bin_dir.mkdir()
        (bin_dir / "sonjoo").symlink_to(binary)
        address = f"127.0.0.1:{server.server_port}"
        origin = f"http://{address}"
        env = {
            **os.environ,
            "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}",
            "SONJOO_HOME": str(workspace / "history"),
            "SONJOO_DOCS_TARGET": origin,
            "NO_PROXY": "127.0.0.1",
            "no_proxy": "127.0.0.1",
        }
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            verify_aeo(workspace, env, origin)
            print("Verified the documented AEO passage and evidence URL.")
            verify_mcp(workspace, env, address, binary)
            print("Verified the documented MCP workflow and saved missing-title finding.")
        finally:
            server.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
