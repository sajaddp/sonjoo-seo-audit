"""Build the Sonjoo Windows launcher and per-user MSI."""

import argparse
import ctypes
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import uuid

from package_release import ROOT, atomic_output, release_notices, write_zip


SOURCE = ROOT / "scripts" / "packaging" / "windows"
TARGETS = {
    "x86_64-pc-windows-msvc": ("x64", 0x8664),
    "aarch64-pc-windows-msvc": ("arm64", 0xAA64),
}
PRODUCT_NAMESPACE = uuid.UUID("b7d313f3-3379-488e-afb2-f433fbb4db60")
NOTICES = "Sonjoo Third-Party Notices.zip"


def check_executable(path, target, *, gui=False):
    arch, machine = TARGETS[target]
    with path.open("rb") as binary:
        header = binary.read(64)
        if len(header) == 64 and header[:2] == b"MZ":
            binary.seek(struct.unpack_from("<I", header, 60)[0])
            pe = binary.read(94)
            if (
                len(pe) == 94 and pe[:4] == b"PE\0\0" and struct.unpack_from("<H", pe, 4)[0] == machine
                and struct.unpack_from("<H", pe, 24)[0] == 0x20B
                and (not gui or struct.unpack_from("<H", pe, 92)[0] == 2)
            ):
                return
    raise ValueError(f"Expected a Windows {arch} {'GUI ' if gui else ''}executable at {path}")


def build_launcher(output, target):
    with tempfile.TemporaryDirectory(prefix="sonjoo-win-launcher-") as scratch:
        launcher = Path(scratch) / "sonjoo-launcher.exe"
        subprocess.run(
            ["cl.exe", "/nologo", "/std:c17", "/O2", "/W4", "/WX", "/MT",
             str(SOURCE / "launcher.c"), f"/Fe{launcher}", "ole32.lib", "shell32.lib", "user32.lib",
             "/link", "/SUBSYSTEM:WINDOWS", "/Brepro"],
            cwd=scratch, check=True,
        )
        check_executable(launcher, target, gui=True)
        with atomic_output(output) as temporary:
            shutil.copyfile(launcher, temporary)
    return output


def create_icon(output):
    icon = (ROOT / "ui" / "images" / "sonjoo-mark.png").read_bytes()
    width, height = struct.unpack_from(">II", icon, 16)
    if not 0 < width <= 256 or not 0 < height <= 256:
        raise ValueError("The Sonjoo PNG must fit within a 256×256 Windows icon")
    header = struct.pack("<HHHBBBBHHII", 0, 1, 1, width % 256, height % 256, 0, 0, 1, 32, len(icon), 22)
    output.write_bytes(header + icon)


def set_arm64_template(installer):
    # wixl 0.106 emits the same 64-bit components for both targets. Use Windows
    # Installer to persist PID_TEMPLATE (7, VT_LPSTR) before verifying the MSI.
    msi = ctypes.WinDLL("msi")
    handle = ctypes.c_uint()
    status = msi.MsiGetSummaryInformationW(0, str(installer), 1, ctypes.byref(handle))
    if status:
        raise ctypes.WinError(status)
    try:
        status = msi.MsiSummaryInfoSetPropertyW(handle, 7, 30, 0, None, "Arm64;1033")
        if status:
            raise ctypes.WinError(status)
        status = msi.MsiSummaryInfoPersist(handle)
        if status:
            raise ctypes.WinError(status)
    finally:
        msi.MsiCloseHandle(handle)


def product_code(arch, version):
    # Keep the existing x64 product identity and share the upgrade family.
    identity = version if arch == "x64" else f"{arch}-{version}"
    return "{" + str(uuid.uuid5(PRODUCT_NAMESPACE, identity)).upper() + "}"


def verify_upgrade(arch, previous, current):
    state = ctypes.WinDLL("msi").MsiQueryProductStateW
    old = state(product_code(arch, previous))
    new = state(product_code(arch, current))
    # INSTALLSTATE_UNKNOWN for the removed product, INSTALLSTATE_DEFAULT for the new one.
    if (old, new) != (-1, 5):
        raise ValueError(f"Unexpected MSI states after upgrade: {previous}={old}, {current}={new}")


def build_installer(target, version, binary, launcher, metadata, directory, mcpb_dir=None):
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError("Windows installer version must be X.Y.Z")
    if any(int(value) > maximum for value, maximum in zip(version.split("."), (255, 255, 65535))):
        raise ValueError("Windows installer version fields exceed the MSI ProductVersion limits")
    arch, _ = TARGETS[target]
    check_executable(binary, target)
    check_executable(launcher, target, gui=True)
    name = f"sonjoo-v{version}-{target}"
    output = directory / f"{name}.msi"
    with tempfile.TemporaryDirectory(prefix="sonjoo-win-msi-") as scratch:
        staging = Path(scratch)
        shutil.copyfile(binary, staging / "sonjoo.exe")
        shutil.copyfile(launcher, staging / "sonjoo-launcher.exe")
        write_zip(staging / NOTICES, release_notices(metadata, staging))
        create_icon(staging / "sonjoo.ico")
        installer = staging / f"{name}.msi"
        subprocess.run(
            ["wixl", "-a", "x64", "-D", f"Version={version}", "-D", f"ProductCode={product_code(arch, version)}",
             "-o", installer.name, str(SOURCE / "Sonjoo.wxs")],
            cwd=staging, check=True,
        )
        if arch == "arm64":
            set_arm64_template(installer)
        summary = subprocess.check_output(["msiinfo", "suminfo", installer.name], cwd=staging, text=True)
        if not re.search(rf"^Template:\s*{arch};", summary, re.I | re.M):
            raise ValueError(f"Expected {arch} MSI template, got {summary}")
        # Removing the old version after InstallInitialize leaves it eligible for rollback.
        rows = subprocess.check_output(
            ["msiinfo", "export", installer.name, "InstallExecuteSequence"], cwd=staging, text=True,
        ).splitlines()[3:]
        sequence = {action: position for action, _, position in (row.split("\t") for row in rows)}
        if sequence.get("InstallInitialize") != "1500" or sequence.get("RemoveExistingProducts") != "1501":
            raise ValueError("The MSI upgrade must remove the old version inside the install transaction")
        with atomic_output(output) as temporary:
            shutil.copyfile(installer, temporary)
        if mcpb_dir is not None:
            mcpb_dir.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(staging / "sonjoo.exe", mcpb_dir / "sonjoo.exe")
            shutil.copyfile(staging / NOTICES, mcpb_dir / "win32.zip")
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    launcher = commands.add_parser("launcher", help="Compile the launcher in Developer PowerShell")
    launcher.add_argument("--output", type=Path, required=True)
    package = commands.add_parser("package", help="Build and verify the Windows installer")
    upgrade = commands.add_parser("verify-upgrade", help="Check installed and removed MSI products")
    upgrade.add_argument("--previous", required=True)
    upgrade.add_argument("--version", required=True)
    for command in (launcher, package, upgrade):
        command.add_argument("--target", choices=TARGETS, required=True)
    package.add_argument("--version", required=True)
    package.add_argument("--binary", type=Path, required=True)
    package.add_argument("--launcher", type=Path, required=True)
    package.add_argument("--cargo-metadata", type=Path, required=True)
    package.add_argument("--output-dir", type=Path, required=True)
    package.add_argument("--mcpb-dir", type=Path, help="Stage the CLI and MSI notices for MCPB assembly")
    args = parser.parse_args()
    try:
        if args.command == "verify-upgrade":
            verify_upgrade(TARGETS[args.target][0], args.previous, args.version)
            return
        if args.command == "launcher":
            result = build_launcher(args.output, args.target)
        else:
            result = build_installer(args.target, args.version, args.binary, args.launcher, args.cargo_metadata,
                                     args.output_dir, args.mcpb_dir)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    print(result)


if __name__ == "__main__":
    main()
