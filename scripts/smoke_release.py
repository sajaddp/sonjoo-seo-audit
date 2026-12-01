"""Verify and run a portable or installed Sonjoo release with a system-only PATH."""

import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import time
import zipfile


PACKAGES = {
    "aarch64-apple-darwin": (".tar.gz", "sonjoo", "Darwin", {"arm64", "aarch64"}),
    "x86_64-unknown-linux-gnu": (".tar.gz", "sonjoo", "Linux", {"x86_64", "amd64"}),
    "x86_64-pc-windows-msvc": (".zip", "sonjoo.exe", "Windows", {"x86_64", "amd64"}),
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
    sha256 = hashlib.sha256()
    with archive.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha256.update(chunk)
    if sha256.hexdigest() != matches[0]:
        raise ValueError(f"SHA-256 mismatch for {archive.name}")


def extract_binary(archive, binary):
    # Copy just the expected file to a path we own. Archive paths never set the destination.
    with binary.open("xb") as destination:
        if archive.suffix == ".zip":
            with zipfile.ZipFile(archive) as package:
                matches = [member for member in package.infolist() if member.filename == binary.name]
                if len(matches) != 1 or stat.S_ISLNK(matches[0].external_attr >> 16):
                    raise ValueError(f"Expected one regular {binary.name} in {archive.name}")
                with package.open(matches[0]) as source:
                    shutil.copyfileobj(source, destination)
        else:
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


def smoke_binary(binary, expected_version, work, timeout):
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--archive", type=Path)
    source.add_argument("--installed-binary", type=Path)
    parser.add_argument("--version", help="Expected version for --installed-binary")
    parser.add_argument("--checksum-file", type=Path)
    parser.add_argument("--checksum-only", action="store_true")
    parser.add_argument("--timeout", type=int, default=20)
    args = parser.parse_args()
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
            smoke_binary(binary, version, work, args.timeout)
    except (
        OSError, ValueError, RuntimeError, http.client.HTTPException,
        tarfile.TarError, zipfile.BadZipFile, subprocess.SubprocessError,
    ) as error:
        parser.exit(1, f"Release smoke failed: {error}\n")
    source_name = (args.archive or args.installed_binary).name
    print(f"Verified {source_name} on a system-only PATH without Rust or Cargo")


if __name__ == "__main__":
    main()
