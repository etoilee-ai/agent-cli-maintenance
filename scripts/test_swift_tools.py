import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

from swift_tools import NAME, TARGETS, checksum, embed, filename, package


class SwiftTools(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.out = self.root / "Swift host.app/Contents/Helpers" / NAME
        self.index = self.root / "manifest.json"
        for target, cpu in TARGETS.values():
            directory = self.root / target
            directory.mkdir()
            (directory / NAME).write_bytes(struct.pack("<II", 0xFEEDFACF, cpu))
        self.version, self.revision = "1.2.3", "a" * 40
        package(self.root, self.version, self.revision, self.root)
        self.pin = checksum(self.index.read_bytes())

    def install(self, arch="arm64", version=None, revision=None):
        embed(self.root, version or self.version, revision or self.revision, self.pin, arch, self.out)

    @patch("swift_tools.subprocess.check_output")
    def test_round_trip(self, run):
        run.return_value = json.dumps(dict(name=NAME, version=self.version, protocol_version=2))
        for arch, (target, _) in TARGETS.items():
            self.install(arch)
            self.assertTrue(os.access(self.out, os.X_OK))
            self.assertEqual(self.out.read_bytes(), (self.root / target / NAME).read_bytes())

    def test_rejects_mismatch_before_copy(self):
        with self.assertRaisesRegex(ValueError, "revision"):
            self.install(revision="b" * 40)
        with self.assertRaisesRegex(ValueError, "version"):
            self.install(version="1.2.4")
        (self.root / filename("arm64")).write_bytes((self.root / filename("x86_64")).read_bytes())
        with self.assertRaisesRegex(ValueError, "Archive"):
            self.install()
        self.index.write_bytes(self.index.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "Manifest"):
            self.install()
        self.assertFalse(self.out.exists())

    @patch("swift_tools.os.uname")
    @patch("swift_tools.subprocess.check_output")
    def test_incompatible_runtime_preserves_existing_helper(self, run, uname):
        uname.return_value.sysname = "Darwin"
        uname.return_value.machine = "arm64"
        run.return_value = json.dumps(dict(name=NAME, version=self.version, protocol_version=1))
        self.out.parent.mkdir(parents=True)
        self.out.write_bytes(b"original")
        with self.assertRaisesRegex(ValueError, "protocol"):
            self.install()
        self.assertEqual(self.out.read_bytes(), b"original")

    def test_wrong_architecture(self):
        (self.root / "darwin-arm64" / NAME).write_bytes((self.root / "darwin-x64" / NAME).read_bytes())
        with self.assertRaisesRegex(ValueError, "Mach-O"):
            package(self.root, self.version, self.revision, self.root)


if __name__ == "__main__":
    unittest.main()
