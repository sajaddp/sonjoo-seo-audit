"""Assemble the native release CLIs and notices into one MCP bundle with Python 3.13+."""

import argparse
import json
from pathlib import Path, PurePosixPath
import shutil
import subprocess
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


def portable_entries(directory, version, scratch):
    # Read exactly the same native helpers that desktop users download.
    for platform, target, cli, license_path in (
        ("win32", "x86_64-pc-windows-msvc", "resources/sonjoo.exe", "resources/Notices.zip"),
        ("darwin", "aarch64-apple-darwin", "Sonjoo.app/Contents/Helpers/sonjoo", "Sonjoo.app/Contents/Resources/Notices.zip"),
        ("linux", "x86_64-unknown-linux-gnu", "sonjoo", "Notices.zip"),
    ):
        archive = directory / archive_name(version, target)
        if platform == "linux":
            image = scratch / archive.name
            shutil.copyfile(archive, image)
            image.chmod(0o755)
            subprocess.run([image, "--appimage-extract"], cwd=scratch, stdout=subprocess.DEVNULL, check=True)
            root = scratch / "squashfs-root"
        else:
            root = scratch / platform
            with zipfile.ZipFile(archive) as package:
                for member in (cli, license_path):
                    if package.namelist().count(member) != 1:
                        raise ValueError(f"Expected one {member} in {archive}")
                    package.extract(member, root)
        binary = root / cli
        if platform == "win32":
            check_executable(binary, target)
        with zipfile.ZipFile(root / license_path) as notices:
            validate_notices(notices.namelist())
            if notices.testzip() is not None:
                raise ValueError(f"Invalid {platform} notices ZIP")
        yield f"server/{platform}/{binary.name}", binary, 0o755
        yield f"notices/{platform}.zip", root / license_path, 0o644


def build(directory):
    version = release_version(None)
    output = directory / f"sonjoo-v{version}.mcpb"
    manifest = json.loads((ROOT / "scripts/packaging/mcpb/manifest.json").read_bytes())
    manifest["version"] = version
    tools = json.loads((ROOT / "assets/mcp/tools.json").read_bytes())
    manifest["tools"] = [{"name": t["name"], "description": t["description"]} for t in tools]

    with tempfile.TemporaryDirectory() as temp, atomic_output(output) as temporary:
        scratch = Path(temp)
        metadata = scratch / "manifest.json"
        metadata.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8", newline="\n")
        entries = [
            ("manifest.json", metadata, 0o644),
            ("icon.png", ROOT / "ui/images/sonjoo-mark.png", 0o644),
            ("LICENSE", ROOT / "LICENSE", 0o644),
            *portable_entries(directory, version, scratch),
        ]
        write_zip(temporary, sorted(entries), compress_level=9)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    print(build(args.directory))
