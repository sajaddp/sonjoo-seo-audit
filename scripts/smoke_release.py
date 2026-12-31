"""Verify and run a portable Sonjoo release with a system-only PATH."""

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
import tempfile
import threading
import time
import zipfile


PACKAGES = {
    "macOS-arm64.zip": ("Darwin", {"arm64", "aarch64"}),
    "Windows-x64.zip": ("Windows", {"amd64", "x86_64"}),
    "Windows-arm64.zip": ("Windows", {"arm64", "aarch64"}),
    "Linux-x64.AppImage": ("Linux", {"x86_64", "amd64"}),
    "Linux-arm64.AppImage": ("Linux", {"arm64", "aarch64"}),
}


def unpack(archive, version, work):
    name = archive.name.removeprefix(f"Sonjoo-v{version}-")
    system, architectures = PACKAGES.get(name, (None, set()))
    if name == archive.name or platform.system() != system or platform.machine().lower() not in architectures:
        raise ValueError(f"Expected a native Sonjoo {version} package, got {archive.name}")
    if system == "Windows":
        with zipfile.ZipFile(archive) as package:
            if sorted(package.namelist()) != ["Sonjoo.exe", "resources/Notices.zip", "resources/sonjoo.exe"]:
                raise ValueError("Unexpected portable ZIP layout")
            package.extractall(work)
        return work / "resources/sonjoo.exe", work / "Sonjoo.exe"
    if system == "Darwin":
        subprocess.run(["ditto", "-x", "-k", archive, work], check=True)
        app = work / "Sonjoo.app"
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
        return app / "Contents/Helpers/sonjoo", app / "Contents/MacOS/Sonjoo"
    image = work / archive.name
    shutil.copyfile(archive, image)
    image.chmod(0o755)
    subprocess.run([image, "--appimage-extract"], cwd=work, check=True, stdout=subprocess.DEVNULL)
    root = work / "squashfs-root"
    subprocess.run(["desktop-file-validate", root / "io.github.sajaddp.sonjoo.desktop"], check=True)
    with zipfile.ZipFile(root / "Notices.zip") as notices:
        if not notices.read("RUST-DEPENDENCIES.txt"):
            raise ValueError("Missing Rust notices")
    return root / "sonjoo", image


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


def smoke_launcher(launcher, binary, version, work, env, data):
    if launcher.suffix == ".AppImage":
        env = {**env, "APPIMAGE_EXTRACT_AND_RUN": "1"}
    try:
        previous = None
        for _ in range(2):
            subprocess.run([launcher], cwd=work, env=env, check=True, timeout=30)
            connection = json.loads((data / "desktop.json").read_bytes())
            if previous and connection != previous:
                raise ValueError("Reopening Sonjoo started another dashboard")
            previous = connection
            port = connection["port"]
            mime, body = request(port, "/")
            if mime != "text/html" or b"Sonjoo" not in body or b'src="/workbench/app.js"' not in body:
                raise ValueError("The launcher did not serve the dashboard")
            mime, script = request(port, "/workbench/app.js")
            if mime != "text/javascript" or not script:
                raise ValueError("Missing dashboard JavaScript")
            _, info = request(port, "/api/info", connection["token"])
            if json.loads(info).get("version") != version:
                raise ValueError("Unexpected dashboard version")
    finally:
        subprocess.run([binary, "desktop", "stop"], env=env, check=True, timeout=20)
    status = subprocess.check_output([binary, "desktop", "status"], env=env, timeout=15)
    if status.strip() != b"Sonjoo dashboard is stopped." or (data / "desktop.json").exists():
        raise ValueError("The portable dashboard did not stop")


def smoke_binary(binary, expected_version, work, timeout, launcher):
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
    tools = mcp_tools(binary, expected_version, work, env)
    if not tools:
        raise ValueError("The packaged MCP server reported no tools")
    smoke_audit(binary, work, env, timeout)
    smoke_launcher(launcher, binary, expected_version, work, env, data)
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
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--mcp-receipt", type=Path)
    parser.add_argument("--checksum-file", type=Path)
    args = parser.parse_args()
    if args.checksum_file:
        verify_checksum(args.archive, args.checksum_file)
    with tempfile.TemporaryDirectory(prefix="Sonjoo portable ") as temp:
        work = Path(temp).resolve()
        binary, launcher = unpack(args.archive.resolve(), args.version, work)
        tools = smoke_binary(binary, args.version, work, 30, launcher)
        if args.mcp_receipt:
            receipt = {"version": args.version, "tools": tools, "sha256": sha256_file(binary)}
            args.mcp_receipt.write_text(json.dumps(receipt), encoding="utf-8")
    print(f"Verified {args.archive.name} without Rust or Cargo on PATH")


if __name__ == "__main__":
    main()
