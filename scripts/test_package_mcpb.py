"""Regression tests for the MCPB release inputs and checksum files."""

import hashlib
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from package_mcpb import validate_notices
from package_release import INSTALLERS, NOTICES, TARGETS, archive_name, checksums
from package_windows import check_executable
from smoke_mcpb import verify
from smoke_release import PACKAGES, sha256_file, verified_tools, verify_checksum


class BundleTests(unittest.TestCase):
    def test_native_release_inventory(self):
        for arch in ("x86_64", "aarch64"):
            for platform, installer in (("apple-darwin", "dmg"), ("unknown-linux-gnu", "deb"),
                                        ("pc-windows-msvc", "msi")):
                target = f"{arch}-{platform}"
                self.assertEqual(INSTALLERS[target], installer)
                if installer != "msi":
                    self.assertEqual(TARGETS[target], ("sonjoo", "tar.gz"))
        self.assertEqual(PACKAGES.keys(), TARGETS.keys())

    def test_windows_launcher_must_match_the_msi(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "launcher.exe"
            header = bytearray(64 + 94)
            header[:2] = b"MZ"
            struct.pack_into("<I", header, 60, 64)
            struct.pack_into("<H", header, 64 + 24, 0x20B)
            struct.pack_into("<H", header, 64 + 92, 2)
            for arch, machine, other in (("x86_64", 0x8664, "aarch64"), ("aarch64", 0xAA64, "x86_64")):
                struct.pack_into("<4sH", header, 64, b"PE\0\0", machine)
                path.write_bytes(header)
                check_executable(path, f"{arch}-pc-windows-msvc", gui=True)
                with self.assertRaises(ValueError):
                    check_executable(path, f"{other}-pc-windows-msvc", gui=True)

    def test_only_expected_notices_are_accepted(self):
        names = [*NOTICES, "RUST-DEPENDENCIES.txt", "rust-licenses/example-1.0/LICENSE"]
        validate_notices(names)
        for extra in ("LICENSE", "report.json", "rust-licenses/../secret", "rust-licenses/a/..\\secret"):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                validate_notices([*names, extra])
        with self.assertRaises(ValueError):
            validate_notices(names[1:])

    def test_only_identical_executables_can_share_a_smoke(self):
        with tempfile.TemporaryDirectory() as temp, patch("smoke_release.smoke_audit") as audit, patch.dict(
            os.environ, SONJOO_CHROMIUM="",
        ):
            binary = Path(temp) / "sonjoo"
            binary.write_bytes(b"cli")
            receipt = Path(temp) / "portable.json"
            receipt.write_text(json.dumps(dict(sha256=sha256_file(binary), version="1", tools=["test"])))
            self.assertEqual(verified_tools(binary, "1", temp, {}, 20, receipt), ["test"])
            audit.assert_not_called()
            os.environ["SONJOO_CHROMIUM"] = "chromium"
            verified_tools(binary, "1", temp, {}, 20, receipt)
            audit.assert_called_once()
            binary.write_bytes(b"different")
            with self.assertRaisesRegex(ValueError, "Installed CLI"):
                verified_tools(binary, "1", temp, {}, 20, receipt)

    def test_final_servers_must_match_native_smoke_tests(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            manifest = json.loads((Path(__file__).parent / "packaging/mcpb/manifest.json").read_bytes())
            manifest.update(version="2.3.4", tools=[{"name": "example"}])
            bundle = root / "sonjoo-v2.3.4.mcpb"
            with zipfile.ZipFile(bundle, "w") as archive:
                archive.writestr("manifest.json", json.dumps(manifest))
                for platform, name in (("darwin", "sonjoo"), ("win32", "sonjoo.exe")):
                    info = zipfile.ZipInfo(f"server/{platform}/{name}")
                    info.external_attr = 0o100755 << 16
                    archive.writestr(info, platform.encode())
                    receipt = dict(version="2.3.4", tools=manifest["tools"],
                                   sha256=hashlib.sha256(platform.encode()).hexdigest())
                    (root / f"{platform}.json").write_text(json.dumps(receipt))
            for file in ("SHA256SUMS", bundle.name + ".sha256"):
                (root / file).write_text(f"{hashlib.sha256(bundle.read_bytes()).hexdigest()}  {bundle.name}\n")
            verify(root, "2.3.4", root / "good", root)
            for key in ("tools", "sha256", "version"):
                (root / "win32.json").write_text(json.dumps({**receipt, key: "changed"}))
                with self.assertRaisesRegex(ValueError, "native win32"):
                    verify(root, "2.3.4", root / key, root)

    def test_release_requires_bundle_and_binds_both_hash_files_to_it(self):
        version = "2.3.4"
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp)
            for target in TARGETS:
                (directory / archive_name(version, target)).write_bytes(b"cli")
            for target, suffix in INSTALLERS.items():
                (directory / f"sonjoo-v{version}-{target}.{suffix}").write_bytes(b"installer")
            bundle = directory / f"sonjoo-v{version}.mcpb"
            receipt = directory / f"{bundle.name}.sha256"
            with self.assertRaisesRegex(ValueError, "Missing or empty"):
                checksums(version, directory)
            bundle.write_bytes(b"bundle")
            receipt.write_bytes(b"stale")
            sums = checksums(version, directory)
            verify_checksum(receipt, sums)
            for source in (receipt, sums):
                verify_checksum(bundle, source)
            bundle.write_bytes(b"changed")
            for source in (receipt, sums):
                with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                    verify_checksum(bundle, source)
            (directory / "sonjoo.exe").write_bytes(b"unpackaged")
            with self.assertRaisesRegex(ValueError, "Unexpected files"):
                checksums(version, directory)


if __name__ == "__main__":
    unittest.main()
