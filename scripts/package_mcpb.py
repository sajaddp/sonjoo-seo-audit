"""Assemble the native release CLIs and notices into one MCP bundle with Python 3.13+."""

import argparse
import json
from pathlib import Path, PurePosixPath
import shutil
import tarfile
import tempfile
import zipfile

from package_release import NOTICES, ROOT, archive_name, atomic_output, release_version, write_zip
from package_windows import check_executable


def validate_notices(names):
    required = {*NOTICES, "RUST-DEPENDENCIES.txt"}
    if not required.issubset(names) or len(names) != len(set(names)):
        raise ValueError("Missing or duplicate release notices")
    for name in names:
        path = PurePosixPath(name)
        if name not in required and not (
            name.startswith("rust-licenses/") and len(path.parts) >= 3
            and name == path.as_posix() and ".." not in path.parts and "\\" not in name
        ):
            raise ValueError(f"Unexpected release notice: {name!r}")


def portable_entries(archive, platform, scratch):
    with tarfile.open(archive, "r:gz") as package:
        members = package.getmembers()
        binaries = [m for m in members if m.name == "sonjoo"]
        if len(binaries) != 1 or not binaries[0].mode & 0o100 or not binaries[0].size:
            raise ValueError(f"Expected one executable sonjoo in {archive}")
        validate_notices([m.name for m in members if m.name != "sonjoo"])
        for index, member in enumerate(members):
            if not member.isfile():
                raise ValueError(f"Expected a regular file in {archive}: {member.name}")
            # Never extract to a path supplied by the input archive.
            source = scratch / f"{platform}-{index}"
            with package.extractfile(member) as stream, source.open("xb") as file:
                shutil.copyfileobj(stream, file)
            if member.name == "sonjoo":
                yield f"server/{platform}/sonjoo", source, 0o755
            else:
                yield f"notices/{platform}/{member.name}", source, 0o644


def build(directory, windows):
    version = release_version(None)
    output = directory / f"sonjoo-v{version}.mcpb"
    manifest = json.loads((ROOT / "scripts/packaging/mcpb/manifest.json").read_bytes())
    manifest["version"] = version
    tools = json.loads((ROOT / "assets/mcp/tools.json").read_bytes())
    manifest["tools"] = [{"name": t["name"], "description": t["description"]} for t in tools]

    check_executable(windows / "sonjoo.exe", "x86_64-pc-windows-msvc")
    with zipfile.ZipFile(windows / "win32.zip") as notices:
        validate_notices(notices.namelist())
        if notices.testzip() is not None:
            raise ValueError("Invalid Windows notices ZIP")
    with tempfile.TemporaryDirectory() as temp, atomic_output(output) as temporary:
        scratch = Path(temp)
        metadata = scratch / "manifest.json"
        metadata.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
        entries = [
            ("manifest.json", metadata, 0o644),
            ("icon.png", ROOT / "ui/images/sonjoo-mark.png", 0o644),
            ("LICENSE", ROOT / "LICENSE", 0o644),
            ("server/win32/sonjoo.exe", windows / "sonjoo.exe", 0o755),
            ("notices/win32.zip", windows / "win32.zip", 0o644),
        ]
        for platform, target in (("darwin", "aarch64-apple-darwin"), ("linux", "x86_64-unknown-linux-gnu")):
            entries.extend(portable_entries(directory / archive_name(version, target), platform, scratch))
        write_zip(temporary, sorted(entries), compress_level=9)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--windows", type=Path, required=True)
    args = parser.parse_args()
    print(build(args.directory, args.windows))
