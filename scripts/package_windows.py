"""Build the portable Windows GUI and its command-line helper."""

from pathlib import Path
import struct
import subprocess

from package_release import ROOT, write_zip


SOURCE = ROOT / "scripts" / "packaging" / "windows"
TARGETS = {
    "x86_64-pc-windows-msvc": ("x64", 0x8664),
    "aarch64-pc-windows-msvc": ("arm64", 0xAA64),
}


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


def create_icon(output):
    icon = (ROOT / "ui" / "images" / "sonjoo-mark.png").read_bytes()
    width, height = struct.unpack_from(">II", icon, 16)
    if not 0 < width <= 256 or not 0 < height <= 256:
        raise ValueError("The Sonjoo PNG must fit within a 256×256 Windows icon")
    header = struct.pack("<HHHBBBBHHII", 0, 1, 1, width % 256, height % 256, 0, 0, 1, 32, len(icon), 22)
    output.write_bytes(header + icon)


def build(target, version, binary, notices, output):
    check_executable(binary, target)
    scratch = notices.parent
    launcher = scratch / "Sonjoo.exe"
    create_icon(scratch / "sonjoo.ico")
    (scratch / "icon.rc").write_text('1 ICON "sonjoo.ico"\n', encoding="ascii")
    subprocess.run(["rc.exe", "/nologo", "icon.rc"], cwd=scratch, check=True)
    subprocess.run(
        ["cl.exe", "/nologo", "/std:c17", "/O2", "/W4", "/WX", "/MT",
         str(SOURCE / "launcher.c"), "icon.res", f"/Fe{launcher}", "ole32.lib", "shell32.lib", "user32.lib",
         "/link", "/SUBSYSTEM:WINDOWS", "/Brepro"],
        cwd=scratch, check=True,
    )
    check_executable(launcher, target, gui=True)
    write_zip(output, [
        ("Sonjoo.exe", launcher, 0o755),
        ("resources/sonjoo.exe", binary, 0o755),
        ("resources/Notices.zip", notices, 0o644),
    ])
