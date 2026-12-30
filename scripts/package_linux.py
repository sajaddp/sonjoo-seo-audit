"""Build a portable AppImage using the digest-pinned upstream Type 2 runtime."""

import hashlib
import shutil
import subprocess
import urllib.request

from package_release import ROOT


TARGETS = {
    "x86_64-unknown-linux-gnu": (62, "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"),
    "aarch64-unknown-linux-gnu": (183, "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"),
}
APP_ID = "io.github.sajaddp.sonjoo"
DESKTOP_ENTRY = f"""\
[Desktop Entry]
Type=Application
Name=Sonjoo
Comment=Audit websites for technical SEO
Exec=sonjoo
Icon={APP_ID}
Terminal=false
Categories=Network;
"""


def build(target, version, binary, notices, output):
    machine, digest = TARGETS[target]
    arch = target.split("-")[0]
    with binary.open("rb") as file:
        header = file.read(20)
    if len(header) != 20 or header[:6] != b"\x7fELF\x02\x01" or int.from_bytes(header[18:20], "little") != machine:
        raise ValueError(f"Expected a 64-bit {arch} Linux ELF binary: {binary}")

    url = f"https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-{arch}"
    with urllib.request.urlopen(url, timeout=60) as response:
        runtime = response.read(4 * 1024 * 1024)
    if hashlib.sha256(runtime).hexdigest() != digest:
        raise ValueError("Unexpected AppImage runtime checksum")

    root = notices.parent / "AppDir"
    root.mkdir(mode=0o755)
    shutil.copyfile(binary, root / "sonjoo")
    shutil.copyfile(notices, root / notices.name)
    shutil.copyfile(ROOT / "ui/images/sonjoo-mark.png", root / f"{APP_ID}.png")
    (root / ".DirIcon").symlink_to(f"{APP_ID}.png")
    (root / f"{APP_ID}.desktop").write_text(DESKTOP_ENTRY, encoding="utf-8")
    launcher = root / "AppRun"
    launcher.write_text('''#!/bin/sh
if [ "$#" -gt 0 ]; then exec "$APPDIR/sonjoo" "$@"; fi
if message=$("$APPDIR/sonjoo" desktop 2>&1); then
    echo "$message"
    exit 0
fi
echo "$message" >&2
if command -v zenity >/dev/null; then
    zenity --error --no-markup --title=Sonjoo --text="$message"
elif command -v notify-send >/dev/null; then
    notify-send Sonjoo "$message"
fi
exit 1
''', encoding="utf-8")
    for path in (root, *root.iterdir()):
        if not path.is_symlink():
            path.chmod(0o755 if path in (root, launcher, root / "sonjoo") else 0o644)
    image = notices.parent / "filesystem"
    subprocess.run(["mksquashfs", root, image, "-noappend", "-all-root", "-no-xattrs", "-no-progress"],
                   check=True, stdout=subprocess.DEVNULL)
    with output.open("wb") as package, image.open("rb") as filesystem:
        package.write(runtime)
        shutil.copyfileobj(filesystem, package)
    output.chmod(0o755)
