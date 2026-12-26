"""Build and verify the Sonjoo Finder app and drag-to-Applications disk image."""

import argparse
import base64
import hashlib
import json
import os
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path, PurePosixPath

from package_release import ROOT, release_version
from smoke_release import clean_environment, mcp_tools, request, sha256_file, smoke_audit


APP = "Sonjoo.app"
LAUNCHER = Path("Contents/MacOS/Sonjoo")
CLI = Path("Contents/Helpers/sonjoo")
ARCH = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}
MINIMUM_MACOS = "11.0"
SIZES = (16, 32, 128, 256, 512)
PACKAGING = ROOT / "scripts/packaging/macos"
INSTALL_HELP = PACKAGING / "Installation Help.html"
BACKGROUND = PACKAGING / "install-background.png"


def installation_guide():
    """Keep the guide readable offline, even if copied out of the disk image."""
    font = base64.b64encode((ROOT / "ui/fonts/vazirmatn.woff2").read_bytes())
    license_text = (ROOT / "ui/fonts/OFL-Vazirmatn.txt").read_bytes()
    return INSTALL_HELP.read_bytes().replace(
        b"../../../ui/fonts/vazirmatn.woff2", b"data:font/woff2;base64," + font
    ).replace(b"<style>", b"<style>/* " + license_text + b" */")


def run(*command, **options):
    return subprocess.run(command, check=True, text=True, **options).stdout


def app_icon(resources, scratch):
    iconset = scratch / "Sonjoo.iconset"
    iconset.mkdir()
    source = ROOT / "ui/images/sonjoo-mark.png"
    for size in SIZES:
        for scale, suffix in ((1, ""), (2, "@2x")):
            pixels = str(size * scale)
            run("sips", "-z", pixels, pixels, source, "--out",
                iconset / f"icon_{size}x{size}{suffix}.png", stdout=subprocess.DEVNULL)
    run("iconutil", "-c", "icns", "-o", resources / "Sonjoo.icns", iconset)


def copy_notices(archive, binary, output):
    with binary.open("rb") as executable:
        digest = hashlib.file_digest(executable, "sha256").digest()
    included = set()
    with tarfile.open(archive, "r:gz") as package:
        for member in package:
            path = PurePosixPath(member.name)
            if (
                not member.isfile() or path.is_absolute() or not path.parts
                or ".." in path.parts or path.as_posix() in included
            ):
                raise ValueError(f"Unexpected member in CLI archive: {member.name}")
            included.add(path.as_posix())
            with package.extractfile(member) as contents:
                if path.as_posix() == "sonjoo":
                    if hashlib.file_digest(contents, "sha256").digest() != digest:
                        raise ValueError("The CLI archive and the app's executable do not match")
                    continue
                destination = output.joinpath(*path.parts)
                destination.parent.mkdir(parents=True, exist_ok=True)
                with destination.open("xb") as file:
                    shutil.copyfileobj(contents, file)
    if not {"sonjoo", "LICENSE", "THIRD_PARTY_NOTICES.md"}.issubset(included):
        raise ValueError("The CLI archive is missing the executable or license notices")


def check_architecture(binary, arch):
    if run("xcrun", "lipo", "-archs", binary, capture_output=True).split() != [arch]:
        raise ValueError(f"Expected a single {arch} executable at {binary}")


def build_app(app, version, binary, archive, scratch, arch):
    for path in (LAUNCHER, CLI):
        (app / path).parent.mkdir(parents=True, exist_ok=True)
    resources = app / "Contents/Resources"
    resources.mkdir()
    shutil.copyfile(binary, app / CLI)
    (app / CLI).chmod(0o755)
    copy_notices(archive, binary, resources / "Notices")
    app_icon(resources, scratch)
    with (app / "Contents/Info.plist").open("wb") as plist:
        plistlib.dump({
            "CFBundleDisplayName": "Sonjoo",
            "CFBundleExecutable": LAUNCHER.name,
            "CFBundleIconFile": "Sonjoo.icns",
            "CFBundleIdentifier": "io.github.sajaddp.sonjoo",
            "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundleName": "Sonjoo",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version,
            "LSApplicationCategoryType": "public.app-category.developer-tools",
            "LSMinimumSystemVersion": MINIMUM_MACOS,
        }, plist)
    run("xcrun", "clang", "-arch", arch, "-Os", "-Wall", "-Wextra", "-Werror",
        f"-mmacosx-version-min={MINIMUM_MACOS}", "-fobjc-arc", "-framework", "AppKit",
        ROOT / "scripts/macos_launcher.m",
        "-o", app / LAUNCHER)
    check_architecture(app / LAUNCHER, arch)
    # Sign from the bundled helper outward so both signatures survive Finder copies.
    for path in (app / CLI, app):
        run("codesign", "--force", "--sign", "-", "--timestamp=none", path)
    run("codesign", "--verify", "--deep", "--strict", app)


def build(target, version, binary, archive, output):
    try:
        from dmgbuild import build_dmg
        from dmgbuild.core import DMGError
    except ImportError as error:
        raise ValueError("Install the macOS build requirements from scripts/packaging/macos/requirements.txt") from error

    release_version(f"v{version}")
    arch = ARCH[target]
    check_architecture(binary, arch)
    output.mkdir(parents=True, exist_ok=True)
    destination = output / f"sonjoo-v{version}-{target}.dmg"
    with tempfile.TemporaryDirectory(prefix=".sonjoo-macos-", dir=output) as tmp:
        scratch = Path(tmp)
        app = scratch / APP
        build_app(app, version, binary, archive, scratch, arch)
        help_file = scratch / INSTALL_HELP.name
        help_file.write_bytes(installation_guide())
        image = scratch / destination.name
        # Match these points to the title, arrow, and help area in the background image.
        settings = {
            "format": "UDZO",
            "filesystem": "HFS+",
            "files": [str(app), str(help_file)],
            "symlinks": {"Applications": "/Applications"},
            "background": str(BACKGROUND),
            "window_rect": ((120, 120), (640, 480)),
            "icon_size": 96,
            "text_size": 13,
            "hide_extensions": [INSTALL_HELP.name],
            "icon_locations": {
                APP: (180, 167),
                "Applications": (460, 167),
                INSTALL_HELP.name: (103, 316),
            },
        }
        try:
            build_dmg(str(image), "Sonjoo", settings=settings)
        except DMGError as error:
            raise ValueError(f"Could not build the macOS disk image: {error}") from error
        run("hdiutil", "verify", "-quiet", image)
        image.replace(destination)
    print(destination)


def launch_installed_app(app, version, work, *, check_cli=True):
    env, data = clean_environment(work)
    cli = app / CLI
    installed_version = run(cli, "--version", env=env, capture_output=True, timeout=15)
    if installed_version.strip() != f"sonjoo {version}":
        raise ValueError(f"Unexpected installed version: {installed_version.strip()}")
    if check_cli:
        if not mcp_tools(cli, version, work, env):
            raise ValueError("The installed app reported no MCP tools")
        smoke_audit(cli, work, env, 30)
    try:
        run(app / LAUNCHER, env=env, timeout=30)
        connection = json.loads((data / "desktop.json").read_text(encoding="utf-8"))
        port, token = connection["port"], connection["token"]
        mime, body = request(port, "/")
        if mime != "text/html" or b"Sonjoo" not in body:
            raise ValueError("The installed app did not serve the Sonjoo dashboard")
        _, info = request(port, "/api/info", token)
        if json.loads(info).get("version") != version:
            raise ValueError("The installed app did not serve the expected API")
    finally:
        run(cli, "desktop", "stop", env=env, timeout=20)
    stopped = run(cli, "desktop", "status", env=env, capture_output=True, timeout=15)
    if stopped.strip() != "Sonjoo dashboard is stopped.":
        raise ValueError("The installed dashboard did not stop")


def verify(target, dmg, version):
    arch = ARCH[target]
    if platform.machine() != arch or run("sysctl", "-in", "sysctl.proc_translated", capture_output=True).strip() == "1":
        raise ValueError(f"Verification requires native macOS {arch}")
    print(f"Verifying macOS {platform.mac_ver()[0]} on {arch}")
    run("hdiutil", "verify", "-quiet", dmg)
    with tempfile.TemporaryDirectory(prefix="sonjoo-macos-verify-") as tmp:
        work = Path(tmp)
        mount = work / "mounted"
        mount.mkdir()
        applications = work / "Applications"
        applications.mkdir()
        installed = applications / APP
        run("hdiutil", "attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint", mount, dmg)
        try:
            shortcut = mount / "Applications"
            if not shortcut.is_symlink() or os.readlink(shortcut) != "/Applications":
                raise ValueError("The disk image has no Applications install shortcut")
            help_file = mount / INSTALL_HELP.name
            if not help_file.is_file() or help_file.read_bytes() != installation_guide():
                raise ValueError("The disk image is missing the current installation guide")
            background = mount / ".background.png"
            if not (mount / ".DS_Store").is_file():
                raise ValueError("The disk image is missing the custom Finder layout")
            if not background.is_file() or background.read_bytes() != BACKGROUND.read_bytes():
                raise ValueError("The disk image is missing the current Finder background")
            run("ditto", mount / APP, installed)
            if arch == "x86_64":
                # Exercise Finder's Replace operation with an existing stopped app.
                first = work / "first-launch"
                first.mkdir()
                original = sha256_file(installed / CLI)
                launch_installed_app(installed, version, first, check_cli=False)
                shutil.rmtree(installed)
                run("ditto", mount / APP, installed)
                if sha256_file(installed / CLI) != original:
                    raise ValueError("Replacing the app changed the CLI")
        finally:
            run("hdiutil", "detach", "-quiet", mount)
        for executable in (CLI, LAUNCHER):
            check_architecture(installed / executable, arch)
        run("codesign", "--verify", "--deep", "--strict", installed)
        with (installed / "Contents/Info.plist").open("rb") as plist:
            info = plistlib.load(plist)
        if info["CFBundleShortVersionString"] != version or info["CFBundleExecutable"] != LAUNCHER.name:
            raise ValueError("The installed app has unexpected bundle metadata")
        launch_installed_app(installed, version, work)
        shutil.rmtree(installed)
    print(f"Verified {dmg.name} and its installed Finder app without Rust or Cargo on PATH")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    package = commands.add_parser("build", help="Build the disk image")
    package.add_argument("--version", required=True)
    package.add_argument("--binary", type=Path, required=True)
    package.add_argument("--cli-archive", type=Path, required=True)
    package.add_argument("--output-dir", type=Path, required=True)
    smoke = commands.add_parser("verify", help="Install in a temporary directory and test the app")
    smoke.add_argument("--dmg", type=Path, required=True)
    smoke.add_argument("--version", required=True)
    for command in (package, smoke):
        command.add_argument("--target", choices=ARCH, required=True)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("The macOS installer must be built and verified on macOS")
    try:
        if args.command == "build":
            build(args.target, args.version, args.binary, args.cli_archive, args.output_dir)
        else:
            verify(args.target, args.dmg, args.version)
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
