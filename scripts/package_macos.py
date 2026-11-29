"""Build and verify the Sonjoo Finder app and drag-to-Applications disk image."""

import argparse
import hashlib
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path, PurePosixPath

from package_release import ROOT, release_version
from smoke_release import clean_environment, request


APP = "Sonjoo.app"
LAUNCHER = Path("Contents/MacOS/Sonjoo")
CLI = Path("Contents/Helpers/sonjoo")
TARGET = "aarch64-apple-darwin"
MINIMUM_MACOS = "11.0"
SIZES = (16, 32, 128, 256, 512)
PACKAGING = ROOT / "scripts/packaging/macos"
INSTALL_HELP = PACKAGING / "Installation Help.html"
BACKGROUND = PACKAGING / "install-background.png"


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


def build_app(app, version, binary, archive, scratch):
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
    run("xcrun", "clang", "-arch", "arm64", "-Os", "-Wall", "-Wextra", "-Werror",
        f"-mmacosx-version-min={MINIMUM_MACOS}", "-fobjc-arc", "-framework", "AppKit",
        ROOT / "scripts/macos_launcher.m",
        "-o", app / LAUNCHER)
    # Sign from the bundled helper outward so both signatures survive Finder copies.
    for path in (app / CLI, app):
        run("codesign", "--force", "--sign", "-", "--timestamp=none", path)
    run("codesign", "--verify", "--deep", "--strict", app)


def build(version, binary, archive, output):
    try:
        from dmgbuild import build_dmg
        from dmgbuild.core import DMGError
    except ImportError as error:
        raise ValueError("Install the macOS build requirements from scripts/packaging/macos/requirements.txt") from error

    release_version(f"v{version}")
    architectures = run("xcrun", "lipo", "-archs", binary, capture_output=True)
    if architectures.split() != ["arm64"]:
        raise ValueError("The macOS installer requires an Apple Silicon arm64 binary")
    output.mkdir(parents=True, exist_ok=True)
    destination = output / f"sonjoo-v{version}-{TARGET}.dmg"
    with tempfile.TemporaryDirectory(prefix=".sonjoo-macos-", dir=output) as tmp:
        scratch = Path(tmp)
        app = scratch / APP
        build_app(app, version, binary, archive, scratch)
        image = scratch / destination.name
        # Match these points to the title, arrow, and help area in the background image.
        settings = {
            "format": "UDZO",
            "filesystem": "HFS+",
            "files": [str(app), str(INSTALL_HELP)],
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


def launch_installed_app(app, version, work):
    env, data = clean_environment(work)
    cli = app / CLI
    installed_version = run(cli, "--version", env=env, capture_output=True, timeout=15)
    if installed_version.strip() != f"sonjoo {version}":
        raise ValueError(f"Unexpected installed version: {installed_version.strip()}")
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


def verify(dmg, version):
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
            if not help_file.is_file() or help_file.read_bytes() != INSTALL_HELP.read_bytes():
                raise ValueError("The disk image is missing the current installation guide")
            background = mount / ".background.png"
            if not (mount / ".DS_Store").is_file():
                raise ValueError("The disk image is missing the custom Finder layout")
            if not background.is_file() or background.read_bytes() != BACKGROUND.read_bytes():
                raise ValueError("The disk image is missing the current Finder background")
            run("ditto", mount / APP, installed)
        finally:
            run("hdiutil", "detach", "-quiet", mount)
        run("codesign", "--verify", "--deep", "--strict", installed)
        with (installed / "Contents/Info.plist").open("rb") as plist:
            info = plistlib.load(plist)
        if info["CFBundleShortVersionString"] != version or info["CFBundleExecutable"] != LAUNCHER.name:
            raise ValueError("The installed app has unexpected bundle metadata")
        launch_installed_app(installed, version, work)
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
    arguments = sys.argv[1:]
    if arguments and arguments[0].startswith("--") and arguments[0] != "--help":
        arguments.insert(0, "build")
    args = parser.parse_args(arguments)
    if sys.platform != "darwin":
        parser.error("The macOS installer must be built and verified on macOS")
    try:
        if args.command == "build":
            build(args.version, args.binary, args.cli_archive, args.output_dir)
        else:
            verify(args.dmg, args.version)
    except (OSError, ValueError, subprocess.SubprocessError, tarfile.TarError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
