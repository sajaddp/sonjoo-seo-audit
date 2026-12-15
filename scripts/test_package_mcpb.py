"""Regression tests for the MCPB release inputs and checksum files."""

from pathlib import Path
import tempfile
import unittest

from package_mcpb import validate_notices
from package_release import INSTALLERS, NOTICES, TARGETS, archive_name, checksums
from smoke_release import verify_checksum


class BundleTests(unittest.TestCase):
    def test_only_expected_notices_are_accepted(self):
        names = [*NOTICES, "RUST-DEPENDENCIES.txt", "rust-licenses/example-1.0/LICENSE"]
        validate_notices(names)
        for extra in ("LICENSE", "report.json", "rust-licenses/../secret", "rust-licenses/a/..\\secret"):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                validate_notices([*names, extra])
        with self.assertRaises(ValueError):
            validate_notices(names[1:])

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
