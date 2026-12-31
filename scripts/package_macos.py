"""Build and verify the portable Apple silicon application."""

import plistlib
import shutil
import subprocess
from pathlib import Path

from package_release import ROOT


APP = "Sonjoo.app"
LAUNCHER = Path("Contents/MacOS/Sonjoo")
CLI = Path("Contents/Helpers/sonjoo")
ARCH = {"aarch64-apple-darwin": "arm64"}
MINIMUM_MACOS = "11.0"
SIZES = (16, 32, 128, 256, 512)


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


def check_architecture(binary, arch):
    if run("xcrun", "lipo", "-archs", binary, capture_output=True).split() != [arch]:
        raise ValueError(f"Expected a single {arch} executable at {binary}")


def build(target, version, binary, notices, output):
    arch = ARCH[target]
    check_architecture(binary, arch)
    scratch = notices.parent
    app = scratch / APP
    for path in (LAUNCHER, CLI):
        (app / path).parent.mkdir(parents=True, exist_ok=True)
    resources = app / "Contents/Resources"
    resources.mkdir()
    shutil.copyfile(binary, app / CLI)
    (app / CLI).chmod(0o755)
    shutil.copyfile(notices, resources / "Notices.zip")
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
    run("ditto", "-c", "-k", "--keepParent", "--norsrc", "--noextattr", app, output)
    unpacked = scratch / "unpacked"
    run("ditto", "-x", "-k", output, unpacked)
    restored = unpacked / APP
    for executable in (CLI, LAUNCHER):
        check_architecture(restored / executable, arch)
    run("codesign", "--verify", "--deep", "--strict", restored)
    with (restored / "Contents/Info.plist").open("rb") as plist:
        info = plistlib.load(plist)
    if info["CFBundleShortVersionString"] != version or info["CFBundleExecutable"] != LAUNCHER.name:
        raise ValueError("Unexpected bundle metadata")
