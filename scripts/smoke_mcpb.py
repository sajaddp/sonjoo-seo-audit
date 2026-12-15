"""Start the native server from the verified release MCPB and check its tool catalog."""

import argparse
import json
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile

from smoke_release import clean_environment, verify_checksum


def verify(directory, version, work):
    bundle = directory / f"sonjoo-v{version}.mcpb"
    verify_checksum(bundle, directory / "SHA256SUMS")
    verify_checksum(bundle, directory / f"{bundle.name}.sha256")
    with zipfile.ZipFile(bundle) as archive:
        manifest = json.loads(archive.read("manifest.json"))
        if manifest["version"] != version or manifest["server"]["type"] != "binary":
            raise ValueError("Unexpected MCPB server version or type")
        config = manifest["server"]["mcp_config"]
        command = config["platform_overrides"].get(sys.platform, config)["command"]
        name = "sonjoo.exe" if sys.platform == "win32" else "sonjoo"
        relative = f"server/{sys.platform}/{name}"
        if command.replace("\\", "/") != "${__dirname}/" + relative or config["args"] != ["mcp"]:
            raise ValueError(f"Unexpected MCPB launch configuration for {sys.platform}")
        if sys.platform == "darwin" and manifest["server"]["entry_point"] != relative:
            raise ValueError("Unexpected MCPB entry point")
        binary = work / relative
        binary.parent.mkdir(parents=True)
        member = archive.getinfo(relative)
        mode = member.external_attr >> 16
        if not stat.S_ISREG(mode) or not mode & 0o100:
            raise ValueError(f"Expected an executable at {relative}")
        with archive.open(member) as source, binary.open("xb") as target:
            shutil.copyfileobj(source, target)
        binary.chmod(0o755)

    env, _ = clean_environment(work)
    reported = subprocess.check_output([binary, "--version"], env=env, cwd=work, timeout=15)
    if reported.strip() != f"sonjoo {version}".encode():
        raise ValueError("MCPB executable version mismatch")
    meta = {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    }
    requests = [
        {"jsonrpc": "2.0", "id": i, "method": method, "params": {"_meta": meta}}
        for i, method in enumerate(("server/discover", "tools/list"), 1)
    ]
    data = "".join(json.dumps(request) + "\n" for request in requests)
    output = subprocess.check_output(
        [binary, *config["args"]], input=data.encode(), env=env, cwd=work, timeout=20,
    )
    discovery, catalog = (json.loads(line) for line in output.splitlines())
    info = discovery["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]
    if info != {"name": "sonjoo", "version": version}:
        raise ValueError(f"Unexpected MCP server identity: {info}")
    tools = [{"name": t["name"], "description": t["description"]} for t in catalog["result"]["tools"]]
    if not tools or tools != manifest["tools"]:
        raise ValueError("MCPB tools do not match tools/list")
    print(f"Verified {bundle.name} on {sys.platform} with {len(tools)} tools")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="sonjoo-mcpb-") as temp:
        verify(args.directory, args.version, Path(temp))
