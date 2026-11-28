"""Build the Sonjoo x64 Windows launcher and per-user MSI."""

import argparse
import hashlib
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import struct
import subprocess
import tempfile
import uuid
import zipfile

from package_release import ROOT, atomic_output


SOURCE = ROOT / "scripts" / "packaging" / "windows"
TARGET = "x86_64-pc-windows-msvc"
PRODUCT_NAMESPACE = uuid.UUID("b7d313f3-3379-488e-afb2-f433fbb4db60")
NOTICES = "Sonjoo Third-Party Notices.zip"


def check_executable(path, *, gui=False):
    with path.open("rb") as binary:
        header = binary.read(64)
        if len(header) == 64 and header[:2] == b"MZ":
            binary.seek(struct.unpack_from("<I", header, 60)[0])
            pe = binary.read(94)
            if (
                len(pe) == 94 and pe[:6] == b"PE\0\0\x64\x86"
                and struct.unpack_from("<H", pe, 24)[0] == 0x20B
                and (not gui or struct.unpack_from("<H", pe, 92)[0] == 2)
            ):
                return
    raise ValueError(f"Expected a Windows x64 {'GUI ' if gui else ''}executable at {path}")


def build_launcher(output):
    with tempfile.TemporaryDirectory(prefix="sonjoo-win-launcher-") as scratch:
        launcher = Path(scratch) / "sonjoo-launcher.exe"
        subprocess.run(
            ["cl.exe", "/nologo", "/std:c17", "/O2", "/W4", "/WX", "/MT",
             str(SOURCE / "launcher.c"), f"/Fe{launcher}", "ole32.lib", "shell32.lib", "user32.lib",
             "/link", "/SUBSYSTEM:WINDOWS", "/Brepro"],
            cwd=scratch, check=True,
        )
        check_executable(launcher, gui=True)
        with atomic_output(output) as temporary:
            shutil.copyfile(launcher, temporary)
    return output


def extract_notices(portable, binary, output):
    with binary.open("rb") as stream:
        cli_digest = hashlib.file_digest(stream, "sha256").digest()
    with zipfile.ZipFile(portable) as archive:
        seen = set()
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as notices:
            for member in archive.infolist():
                name = member.filename
                key = name.casefold()
                if (
                    key in seen or member.is_dir() or stat.S_ISLNK(member.external_attr >> 16)
                    or "\\" in name or ":" in name or name.startswith("/")
                    or ".." in PurePosixPath(name).parts
                ):
                    raise ValueError(f"Unexpected entry in {portable.name}: {name}")
                seen.add(key)
                with archive.open(member) as source:
                    if key == "sonjoo.exe":
                        if hashlib.file_digest(source, "sha256").digest() != cli_digest:
                            raise ValueError("Portable archive and installer must use the same sonjoo.exe")
                    else:
                        with notices.open(name, "w") as destination:
                            shutil.copyfileobj(source, destination)
    if not {"sonjoo.exe", "license", "third_party_notices.md"} <= seen:
        raise ValueError(f"{portable.name} must contain sonjoo.exe and its license notices")


def create_icon(output):
    icon = (ROOT / "ui" / "images" / "sonjoo-mark.png").read_bytes()
    width, height = struct.unpack_from(">II", icon, 16)
    if not 0 < width <= 256 or not 0 < height <= 256:
        raise ValueError("The Sonjoo PNG must fit within a 256×256 Windows icon")
    header = struct.pack("<HHHBBBBHHII", 0, 1, 1, width % 256, height % 256, 0, 0, 1, 32, len(icon), 22)
    output.write_bytes(header + icon)


def build_installer(version, binary, launcher, portable, directory):
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError("Windows installer version must be X.Y.Z")
    if any(int(value) > maximum for value, maximum in zip(version.split("."), (255, 255, 65535))):
        raise ValueError("Windows installer version fields exceed the MSI ProductVersion limits")
    check_executable(binary)
    check_executable(launcher, gui=True)
    name = f"sonjoo-v{version}-{TARGET}"
    output = directory / f"{name}.msi"
    product_code = "{" + str(uuid.uuid5(PRODUCT_NAMESPACE, version)).upper() + "}"
    with tempfile.TemporaryDirectory(prefix="sonjoo-win-msi-") as scratch:
        staging = Path(scratch)
        shutil.copyfile(binary, staging / "sonjoo.exe")
        shutil.copyfile(launcher, staging / "sonjoo-launcher.exe")
        extract_notices(portable, binary, staging / NOTICES)
        create_icon(staging / "sonjoo.ico")
        installer = staging / f"{name}.msi"
        subprocess.run(
            ["wixl", "-a", "x64", "-D", f"Version={version}", "-D", f"ProductCode={product_code}",
             "-o", installer.name, str(SOURCE / "Sonjoo.wxs")],
            cwd=staging, check=True,
        )
        # Run the major upgrade within the install transaction so rollback can restore the old version.
        subprocess.run(
            ["msibuild", installer.name,
             "-i", *(str(SOURCE / table) for table in ("Dialog.idt", "Control.idt", "ControlEvent.idt")),
             "-q", "UPDATE `InstallExecuteSequence` SET `Sequence`=1501 WHERE `Action`='RemoveExistingProducts'",
             "-q", "INSERT INTO `InstallUISequence` (`Action`, `Condition`, `Sequence`) "
                    "VALUES ('ConfirmInstall', 'NOT Installed', 1290)",
             "-q", "INSERT INTO `InstallUISequence` (`Action`, `Condition`, `Sequence`) "
                    "VALUES ('InstallComplete', 'NOT Installed', -1)"],
            cwd=staging, check=True,
        )
        with atomic_output(output) as temporary:
            shutil.copyfile(installer, temporary)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    launcher = commands.add_parser("launcher", help="Compile the launcher in an x64 Developer PowerShell")
    launcher.add_argument("--output", type=Path, required=True)
    package = commands.add_parser("package", help="Build the installer with wixl and msibuild")
    package.add_argument("--version", required=True)
    package.add_argument("--binary", type=Path, required=True)
    package.add_argument("--launcher", type=Path, required=True)
    package.add_argument("--cli-archive", type=Path, required=True)
    package.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.command == "launcher":
            result = build_launcher(args.output)
        else:
            result = build_installer(args.version, args.binary, args.launcher, args.cli_archive, args.output_dir)
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    print(result)


if __name__ == "__main__":
    main()
