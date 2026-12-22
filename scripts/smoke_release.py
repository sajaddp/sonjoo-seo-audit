"""Verify and run a portable or installed Sonjoo release with a system-only PATH."""

import argparse
import hashlib
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile
import threading
import time


PACKAGES = {
    "aarch64-apple-darwin": (".tar.gz", "sonjoo", "Darwin", {"arm64", "aarch64"}),
    "x86_64-apple-darwin": (".tar.gz", "sonjoo", "Darwin", {"x86_64"}),
    "x86_64-unknown-linux-gnu": (".tar.gz", "sonjoo", "Linux", {"x86_64", "amd64"}),
    "aarch64-unknown-linux-gnu": (".tar.gz", "sonjoo", "Linux", {"aarch64", "arm64"}),
}
VERSION = r"\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?(?:\+[A-Za-z0-9.-]+)?"


def release_info(archive):
    for target, (suffix, executable, system, architectures) in PACKAGES.items():
        match = re.fullmatch(rf"sonjoo-v({VERSION}){re.escape(f'-{target}{suffix}')}", archive.name)
        if match:
            if platform.system() != system or platform.machine().lower() not in architectures:
                raise ValueError(f"{archive.name} requires a native {target} runtime")
            return match[1], executable
    raise ValueError(f"Unexpected release archive name: {archive.name}")


def sha256_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_checksum(archive, manifest):
    matches = []
    for line in manifest.read_text(encoding="utf-8").splitlines():
        if not line:
            continue
        entry = re.fullmatch(r"([0-9a-fA-F]{64}) [ *](.+)", line)
        if not entry:
            raise ValueError("Invalid SHA256SUMS entry")
        if entry[2] == archive.name:
            matches.append(entry[1].lower())
    if len(matches) != 1:
        raise ValueError(f"Expected one entry for {archive.name} in {manifest.name}")
    if sha256_file(archive) != matches[0]:
        raise ValueError(f"SHA-256 mismatch for {archive.name}")


def extract_binary(archive, binary):
    # Copy just the expected file to a path we own. Archive paths never set the destination.
    with binary.open("xb") as destination:
        with tarfile.open(archive, "r:gz") as package:
            matches = [member for member in package.getmembers() if member.name == binary.name]
            if len(matches) != 1 or not matches[0].isfile() or not matches[0].mode & 0o100:
                raise ValueError(f"Expected one executable {binary.name} in {archive.name}")
            with package.extractfile(matches[0]) as source:
                shutil.copyfileobj(source, destination)
    if os.name != "nt":
        binary.chmod(0o755)


def clean_environment(work):
    home, data, temp = (work / name for name in ("home", "data", "tmp"))
    for directory in (home, data, temp):
        directory.mkdir()
    env = {
        "HOME": str(home),
        "USERPROFILE": str(home),
        "SONJOO_HOME": str(data),
        "TMPDIR": str(temp),
        "TMP": str(temp),
        "TEMP": str(temp),
        "BROWSER": "none",
        "PATH": os.defpath,
    }
    if os.name == "nt":
        env["SystemRoot"] = os.environ["SystemRoot"]
        env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
    if any(shutil.which(command, path=env["PATH"]) for command in ("rustc", "cargo")):
        raise RuntimeError("The smoke test requires a system PATH without Rust or Cargo")
    return env, data


def request(port, path, token=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=1)
    try:
        headers = {"X-Sonjoo-Token": token} if token else {}
        connection.request("GET", path, headers=headers)
        with connection.getresponse() as response:
            if response.status != 200:
                raise RuntimeError(f"{path}: expected HTTP 200, got HTTP {response.status}")
            return response.headers.get_content_type(), response.read()
    finally:
        connection.close()


def ready_dashboard(process, connection_file, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Sonjoo exited before the dashboard was ready (exit {process.returncode})")
        try:
            metadata = json.loads(connection_file.read_bytes())
            if not isinstance(metadata, dict):
                raise RuntimeError("The dashboard wrote invalid connection metadata")
            port, token = metadata.get("port"), metadata.get("token")
            if type(port) is not int or not 0 < port < 65536 or metadata.get("pid") != process.pid:
                raise RuntimeError("The dashboard wrote invalid connection metadata")
            if not isinstance(token, str) or not re.fullmatch(r"[A-Za-z0-9_-]+", token):
                raise RuntimeError("The dashboard wrote an invalid API token")
            mime, html = request(port, "/")
            if (
                mime != "text/html"
                or not re.search(rb"<title>[^<]*\bSonjoo</title>", html)
                or b'src="/workbench/app.js"' not in html
            ):
                raise RuntimeError("The local dashboard did not return Sonjoo HTML")
            return port, token
        except (OSError, json.JSONDecodeError):
            # The connection file is written just before the server starts answering.
            time.sleep(0.05)
    raise RuntimeError(f"The local dashboard did not become ready within {timeout} seconds")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def mcp_tools(binary, version, work, env):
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
        [binary, "mcp"], input=data.encode(), env=env, cwd=work, timeout=20,
    )
    discovery, catalog = (json.loads(line) for line in output.splitlines())
    info = discovery["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]
    if info != {"name": "sonjoo", "version": version}:
        raise ValueError(f"Unexpected MCP server identity: {info}")
    tools = [{"name": t["name"], "description": t["description"]} for t in catalog["result"]["tools"]]
    return tools


class AuditPage(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200 if self.path == "/" else 404)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        if self.path == "/":
            self.wfile.write(b"<!doctype html><title>Sonjoo fixture</title><h1>Local audit</h1>")


def smoke_audit(binary, work, env, timeout):
    render = bool(os.environ.get("SONJOO_CHROMIUM"))
    if render:
        # Keep the browser's OS profile and temp directories consistent.
        env = {**os.environ, "SONJOO_HOME": env["SONJOO_HOME"], "PATH": env["PATH"]}
    with ThreadingHTTPServer(("127.0.0.1", 0), AuditPage) as server:
        url = f"http://127.0.0.1:{server.server_port}/"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            report = json.loads(subprocess.check_output(
                [binary, "audit", url, "--render" if render else "--no-render", "--categories", "js",
                 "--no-save", "--format", "json", "--fail-under", "0"],
                cwd=work, env=env, timeout=timeout,
            ))
        finally:
            server.shutdown()
    if report["page"]["responseStatus"] != 200 or report["page"]["title"] != "Sonjoo fixture":
        raise ValueError("The packaged CLI did not audit the local fixture")
    if render:
        details = next((
            row["details"] for category in report["categoryResults"] for row in category["results"]
            if row["ruleId"] == "js-rendered-content"
        ), None)
        if not details or details.get("renderedDocumentUrl") != url:
            raise ValueError(f"Missing Chromium evidence for the local fixture: {details}")


def verified_tools(binary, version, work, env, timeout, portable):
    if portable:
        receipt = json.loads(portable.read_bytes())
        if receipt["sha256"] != sha256_file(binary) or receipt["version"] != version or not receipt["tools"]:
            raise ValueError("Installed CLI does not match the tested portable executable")
        tools = receipt["tools"]
    else:
        tools = mcp_tools(binary, version, work, env)
        if not tools:
            raise ValueError("The packaged MCP server reported no tools")
    # The Debian ARM64 install adds Chromium after the portable audit.
    if not portable or os.environ.get("SONJOO_CHROMIUM"):
        smoke_audit(binary, work, env, timeout)
    return tools


def smoke_binary(binary, expected_version, work, timeout, portable):
    env, data = clean_environment(work)
    version = subprocess.run(
        [binary, "--version"], cwd=work, env=env, capture_output=True, timeout=timeout,
    )
    if version.returncode != 0:
        detail = version.stderr.decode("utf-8", errors="replace").strip()[-1000:]
        suffix = f"\n{detail}" if detail else ""
        raise RuntimeError(f"The executable exited with {version.returncode} on --version{suffix}")
    if version.stdout.strip() != f"sonjoo {expected_version}".encode():
        raise RuntimeError(f"The executable did not report Sonjoo {expected_version}")
    tools = verified_tools(binary, expected_version, work, env, timeout, portable)
    with subprocess.Popen(
        [binary, "serve", "--no-open", "--port", "0"], cwd=work, env=env,
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    ) as process:
        try:
            port, token = ready_dashboard(process, data / "serve.json", timeout)
            mime, script = request(port, "/workbench/app.js")
            if mime != "text/javascript" or not script:
                raise RuntimeError("The dashboard JavaScript was not available")
            mime, body = request(port, "/api/info", token)
            info = json.loads(body)
            if (
                mime != "application/json"
                or not isinstance(info, dict)
                or info.get("name") != "Sonjoo"
                or info.get("version") != expected_version
            ):
                raise RuntimeError("The running dashboard did not report the packaged Sonjoo version")
        finally:
            stop(process)
    return tools


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--archive", type=Path)
    source.add_argument("--installed-binary", type=Path)
    parser.add_argument("--mcp-receipt", type=Path, help="Record native executable evidence after a successful smoke")
    parser.add_argument("--tested-portable", type=Path, help="Require a matching portable receipt from this container")
    parser.add_argument("--version", help="Expected version for --installed-binary")
    parser.add_argument("--checksum-file", type=Path)
    parser.add_argument("--checksum-only", action="store_true")
    parser.add_argument("--timeout", type=int, default=20)
    args = parser.parse_args()
    if args.tested_portable and (not args.installed_binary or args.mcp_receipt):
        parser.error("--tested-portable requires --installed-binary and cannot produce another receipt")
    if args.timeout < 1:
        parser.error("--timeout must be a positive number of seconds")
    if args.checksum_only and not (args.archive and args.checksum_file):
        parser.error("--checksum-only requires --archive and --checksum-file")
    if args.installed_binary and (not args.version or not re.fullmatch(VERSION, args.version)):
        parser.error("--installed-binary requires a valid --version")
    if args.installed_binary and args.checksum_file:
        parser.error("--checksum-file requires --archive")
    if args.version and args.archive:
        parser.error("--version is inferred from the archive name")
    try:
        if args.checksum_file:
            verify_checksum(args.archive, args.checksum_file)
        if args.checksum_only:
            print(f"Verified SHA-256 for {args.archive.name}")
            return
        with tempfile.TemporaryDirectory(prefix="sonjoo-release-") as temp:
            work = Path(temp).resolve()
            if args.archive:
                version, executable = release_info(args.archive)
                binary = work / executable
                extract_binary(args.archive, binary)
            else:
                version = args.version
                binary = args.installed_binary.resolve(strict=True)
            tools = smoke_binary(binary, version, work, args.timeout, args.tested_portable)
            if args.mcp_receipt:
                receipt = {"version": version, "tools": tools, "sha256": sha256_file(binary)}
                args.mcp_receipt.write_text(json.dumps(receipt), encoding="utf-8")
    except (
        OSError, ValueError, RuntimeError, http.client.HTTPException,
        tarfile.TarError, subprocess.SubprocessError,
    ) as error:
        parser.exit(1, f"Release smoke failed: {error}\n")
    source_name = (args.archive or args.installed_binary).name
    print(f"Verified {source_name} on a system-only PATH without Rust or Cargo")


if __name__ == "__main__":
    main()
