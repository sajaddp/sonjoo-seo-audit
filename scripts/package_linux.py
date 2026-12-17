"""Build the Debian package for Sonjoo."""

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
from pathlib import Path, PurePosixPath

from package_release import NOTICES, ROOT, atomic_output


TARGETS = {
    "x86_64-unknown-linux-gnu": ("amd64", 62),
    "aarch64-unknown-linux-gnu": ("arm64", 183),
}
APP_ID = "io.github.sajaddp.sonjoo"
DESKTOP_ENTRY = f"""\
[Desktop Entry]
Type=Application
Name=Sonjoo
Comment=Audit websites for technical SEO
Exec=/usr/bin/sonjoo desktop
TryExec=/usr/bin/sonjoo
Icon={APP_ID}
Terminal=false
Categories=Network;
"""


def copy_file(source, destination, mode):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(mode)


def install_notices(documentation, cli_archive, binary):
    copy_file(ROOT / "LICENSE", documentation / "copyright", 0o644)
    for name in NOTICES:
        if name != "LICENSE":
            copy_file(ROOT / name, documentation / name, 0o644)
    if cli_archive is None:
        return

    with tarfile.open(cli_archive, "r:gz") as archive:
        members = archive.getmembers()
        executables = [entry for entry in members if entry.name == "sonjoo"]
        if len(executables) != 1 or not executables[0].isfile() or not executables[0].mode & 0o100:
            raise ValueError(f"Expected one executable sonjoo in {cli_archive}")
        with binary.open("rb") as source, archive.extractfile(executables[0]) as portable:
            if hashlib.file_digest(source, "sha256").digest() != hashlib.file_digest(portable, "sha256").digest():
                raise ValueError("The CLI archive and the Debian package must use the same executable")

        for entry in members:
            if entry.name != "RUST-DEPENDENCIES.txt" and not entry.name.startswith("rust-licenses/"):
                continue
            relative = PurePosixPath(entry.name)
            if not entry.isfile() or ".." in relative.parts or entry.name != relative.as_posix():
                raise ValueError(f"Invalid license entry in {cli_archive}: {entry.name!r}")
            destination = documentation / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(entry) as source, destination.open("xb") as output:
                shutil.copyfileobj(source, output)
            destination.chmod(0o644)


def package(target, version, binary, output_dir, cli_archive):
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError(f"Expected an X.Y.Z version, got {version!r}")
    arch, machine = TARGETS[target]
    with binary.open("rb") as file:
        header = file.read(20)
    if len(header) != 20 or header[:6] != b"\x7fELF\x02\x01" or int.from_bytes(header[18:20], "little") != machine:
        raise ValueError(f"Expected a 64-bit {arch} Linux ELF binary: {binary}")

    output = output_dir / f"sonjoo-v{version}-{target}.deb"
    if output.resolve() == binary.resolve():
        raise ValueError("The Debian package cannot overwrite its input binary")
    with tempfile.TemporaryDirectory(prefix="sonjoo-deb-") as work, atomic_output(output) as temporary:
        root = Path(work) / "package"
        share = root / "usr/share"
        copy_file(binary, root / "usr/bin/sonjoo", 0o755)
        install_notices(share / "doc/sonjoo", cli_archive, binary)
        copy_file(ROOT / "ui/images/sonjoo-mark.png", share / f"pixmaps/{APP_ID}.png", 0o644)

        launcher = share / f"applications/{APP_ID}.desktop"
        launcher.parent.mkdir(parents=True)
        launcher.write_text(DESKTOP_ENTRY, encoding="utf-8", newline="\n")
        launcher.chmod(0o644)

        control = root / "DEBIAN/control"
        control.parent.mkdir()
        control.write_text(
            f"""\
Package: sonjoo
Version: {version}
Section: web
Priority: optional
Architecture: {arch}
Maintainer: Sonjoo Maintainers <sajaddp@users.noreply.github.com>
Depends: libc6 (>= 2.35), libgcc-s1, xdg-utils
Homepage: https://github.com/sajaddp/sonjoo-seo-audit
Description: Local website crawler and technical SEO audit tool
 Sonjoo audits websites and presents the findings in a local dashboard.
""",
            encoding="utf-8",
            newline="\n",
        )
        control.chmod(0o644)
        root.chmod(0o755)
        for directory in root.rglob("*"):
            if directory.is_dir():
                directory.chmod(0o755)
        subprocess.run(
            ["dpkg-deb", "--root-owner-group", "-Zgzip", "--build", root, temporary],
            env={**os.environ, "SOURCE_DATE_EPOCH": "0"},
            check=True,
        )
        temporary.chmod(0o644)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output-dir", required=True, type=Path)
    parser.add_argument("--cli-archive", type=Path, help="Include Rust dependency notices from the CLI archive")
    args = parser.parse_args()
    try:
        print(package(args.target, args.version, args.binary, args.output_dir, args.cli_archive))
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
