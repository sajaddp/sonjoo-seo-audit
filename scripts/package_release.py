"""Package Sonjoo release binaries and generate SHA-256 checksums."""

import argparse
import gzip
import hashlib
import json
import re
import shutil
import stat
import tarfile
import tempfile
import tomllib
import zipfile
from contextlib import contextmanager
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
TARGETS = {
    "aarch64-apple-darwin": ("sonjoo", "tar.gz"),
    "x86_64-apple-darwin": ("sonjoo", "tar.gz"),
    "x86_64-unknown-linux-gnu": ("sonjoo", "tar.gz"),
    "aarch64-unknown-linux-gnu": ("sonjoo", "tar.gz"),
}
INSTALLERS = {
    "aarch64-apple-darwin": "dmg",
    "x86_64-apple-darwin": "dmg",
    "x86_64-unknown-linux-gnu": "deb",
    "aarch64-unknown-linux-gnu": "deb",
    "x86_64-pc-windows-msvc": "msi",
    "aarch64-pc-windows-msvc": "msi",
}
NOTICES = (
    "LICENSE",
    "LICENSES/tailwindcss.txt",
    "LICENSES/upstream-mit.txt",
    "THIRD_PARTY_NOTICES.md",
    "assets/browser/AXE_LICENSE",
    "assets/browser/NOTICE.md",
    "assets/browser/WEB_VITALS_LICENSE",
    "assets/browser/axe.source.js",
    "ui/fonts/OFL-Bricolage-Grotesque.txt",
    "ui/fonts/OFL-DM-Sans.txt",
    "ui/fonts/OFL-Vazirmatn.txt",
)


def release_version(tag):
    with (ROOT / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]
    if not isinstance(version, str) or not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError(f"Cargo.toml must declare an X.Y.Z release version, got {version!r}")
    expected = f"v{version}"
    if tag is not None and tag != expected:
        raise ValueError(f"Tag {tag!r} must match Cargo.toml version {expected!r}")
    return version


def archive_name(version, target):
    return f"sonjoo-v{version}-{target}.{TARGETS[target][1]}"


@contextmanager
def atomic_output(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    # Close the placeholder before writing or replacing it so this also works on Windows.
    with tempfile.NamedTemporaryFile(prefix=f".{path.name}.", dir=path.parent, delete=False) as file:
        temporary = Path(file.name)
    try:
        yield temporary
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def write_tarball(path, entries):
    with path.open("wb") as output:
        with gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as archive:
                for name, source, mode in entries:
                    info = tarfile.TarInfo(name)
                    info.mode = mode
                    info.size = source.stat().st_size
                    with source.open("rb") as file:
                        archive.addfile(info, file)


def write_zip(path, entries, *, compress_level=None):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, source, mode in entries:
            info = zipfile.ZipInfo(name)
            info.create_system = 3  # Store Unix file types and modes on all build hosts.
            info.external_attr = (stat.S_IFREG | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            if compress_level is not None:
                info.compress_level = compress_level
            with source.open("rb") as file, archive.open(info, "w") as member:
                shutil.copyfileobj(file, member)


def cargo_notices(path, scratch):
    metadata = json.loads(path.read_text(encoding="utf-8"))
    resolution = metadata["resolve"]
    if not resolution or not resolution["root"]:
        raise ValueError("Cargo metadata must include the root package and dependency resolution")
    root = resolution["root"]
    nodes = {node["id"]: node["deps"] for node in resolution["nodes"]}
    pending = [root]
    dependencies = set()
    # Follow normal dependencies from the executable rather than bundling dev-only crates.
    while pending:
        id_ = pending.pop()
        if id_ in dependencies:
            continue
        dependencies.add(id_)
        pending.extend(
            dep["pkg"]
            for dep in nodes[id_]
            if any(kind["kind"] is None for kind in dep["dep_kinds"])
        )

    entries = []
    index = [
        "Sonjoo Rust dependencies",
        "",
        "License information declared by each crate.",
        "The versioned crate links provide the matching source.",
        "",
    ]
    packages = sorted(metadata["packages"], key=lambda package: (package["name"], package["version"]))
    for package in packages:
        if package["id"] not in dependencies or package["id"] == root:
            continue
        name, version = package["name"], package["version"]
        crate = f"{name}-{version}"
        if not re.fullmatch(r"[A-Za-z0-9_+.\-]+", crate):
            raise ValueError(f"Invalid Cargo package name or version {crate!r}")
        directory = Path(package["manifest_path"]).parent.resolve()
        notices = {
            file
            for file in directory.iterdir()
            if file.is_file()
            and file.name.lower().startswith(("license", "notice", "copying", "copyright", "unlicense"))
        }
        if package["license_file"]:
            notices.add(directory / package["license_file"])
        if name == "rquickjs-sys":
            notices.add(directory / "quickjs" / "LICENSE")
        index.extend((
            crate,
            f"  License: {package['license'] or 'See license file'}",
            f"  Source: https://crates.io/crates/{name}/{version}",
        ))
        for file in sorted(notices):
            relative = file.resolve().relative_to(directory).as_posix()
            member = f"rust-licenses/{crate}/{relative}"
            index.append(f"  Notice: {member}")
            entries.append((member, file, 0o644))
        index.append("")
    index_file = scratch / "RUST-DEPENDENCIES.txt"
    index_file.write_text("\n".join(index), encoding="utf-8", newline="\n")
    return [(index_file.name, index_file, 0o644), *entries]


def release_notices(metadata, scratch):
    entries = [(name, ROOT / name, 0o644) for name in sorted(NOTICES)]
    if metadata is not None:
        entries.extend(cargo_notices(metadata, scratch))
    return entries


def package(version, target, binary, output, metadata):
    filename, _ = TARGETS[target]
    path = output / archive_name(version, target)
    if not binary.is_file() or binary.stat().st_size == 0:
        raise ValueError(f"Missing or empty Sonjoo binary at {binary}")
    if binary.resolve() == path.resolve():
        raise ValueError("The archive cannot overwrite its input binary")
    with tempfile.TemporaryDirectory() as scratch, atomic_output(path) as temporary:
        entries = [(filename, binary, 0o755), *release_notices(metadata, Path(scratch))]
        write_tarball(temporary, entries)
    return path


def checksums(version, directory):
    bundle = f"sonjoo-v{version}.mcpb"
    names = sorted([
        *(archive_name(version, target) for target in TARGETS),
        *(f"sonjoo-v{version}-{target}.{suffix}" for target, suffix in INSTALLERS.items()),
        bundle, f"{bundle}.sha256",
    ])
    allowed = {*names, "SHA256SUMS"}
    extra = sorted(path.name for path in directory.iterdir() if path.name not in allowed)
    if extra:
        raise ValueError(f"Unexpected files in release directory: {', '.join(extra)}")
    entries = []
    for name in names:
        path = directory / name
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty release package at {path}")
        with path.open("rb") as archive:
            digest = hashlib.file_digest(archive, "sha256").hexdigest()
        entries.append(f"{digest}  {path.name}\n")
        if name == bundle:
            with atomic_output(directory / f"{bundle}.sha256") as temporary:
                temporary.write_text(entries[-1], encoding="ascii", newline="\n")
    output = directory / "SHA256SUMS"
    with atomic_output(output) as temporary:
        temporary.write_text("".join(entries), encoding="ascii", newline="\n")
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    version = commands.add_parser("version", help="Print the Cargo version and optionally check a tag")
    version.add_argument("--tag")
    pack = commands.add_parser("package", help="Create the archive for one build target")
    pack.add_argument("--target", choices=TARGETS, required=True)
    pack.add_argument("--binary", type=Path, required=True)
    pack.add_argument("--output", type=Path, required=True)
    pack.add_argument("--cargo-metadata", type=Path, help="Include license notices from target-filtered Cargo metadata")
    checksum = commands.add_parser("checksums", help="Write checksums for the complete release set")
    checksum.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()

    try:
        version = release_version(getattr(args, "tag", None))
        if args.command == "version":
            result = version
        elif args.command == "package":
            result = package(version, args.target, args.binary, args.output, args.cargo_metadata)
        else:
            result = checksums(version, args.directory)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(result)


if __name__ == "__main__":
    main()
