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

from smoke_release import clean_environment, mcp_tools, sha256_file, verify_checksum


def extract_server(archive, manifest, platform, work):
    config = manifest["server"]["mcp_config"]
    command = config["platform_overrides"].get(platform, config)["command"]
    name = "sonjoo.exe" if platform == "win32" else "sonjoo"
    relative = f"server/{platform}/{name}"
    if command.replace("\\", "/") != "${__dirname}/" + relative or config["args"] != ["mcp"]:
        raise ValueError(f"Unexpected MCPB launch configuration for {platform}")
    if platform == "darwin" and manifest["server"]["entry_point"] != relative:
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

    return binary


def verify(directory, version, work, receipts=None):
    bundle = directory / f"sonjoo-v{version}.mcpb"
    verify_checksum(bundle, directory / "SHA256SUMS")
    verify_checksum(bundle, directory / f"{bundle.name}.sha256")
    with zipfile.ZipFile(bundle) as archive:
        manifest = json.loads(archive.read("manifest.json"))
        if manifest["version"] != version or manifest["server"]["type"] != "binary":
            raise ValueError("Unexpected MCPB server version or type")
        if receipts:
            for platform in ("darwin", "win32"):
                binary = extract_server(archive, manifest, platform, work)
                receipt = json.loads((receipts / f"{platform}.json").read_bytes())
                if not manifest["tools"] or receipt != {
                    "version": version, "tools": manifest["tools"], "sha256": sha256_file(binary),
                }:
                    raise ValueError(f"MCPB does not match the native {platform} smoke test")
            return
        binary = extract_server(archive, manifest, sys.platform, work)

    env, _ = clean_environment(work)
    reported = subprocess.check_output([binary, "--version"], env=env, cwd=work, timeout=15)
    if reported.strip() != f"sonjoo {version}".encode():
        raise ValueError("MCPB executable version mismatch")
    tools = mcp_tools(binary, version, work, env)
    if not tools or tools != manifest["tools"]:
        raise ValueError("MCPB tools do not match tools/list")
    print(f"Verified {bundle.name} on {sys.platform} with {len(tools)} tools")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--receipts", type=Path, help="Match final payloads to prior native smoke tests")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="sonjoo-mcpb-") as temp:
        verify(args.directory, args.version, Path(temp), args.receipts)
