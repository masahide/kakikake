"""Local tests of new release packaging with inert executable headers."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from build_release import TARGETS, release_version
import package_release as release
from release_assets import NOTICES, checksums, digest, unpack


def sample_binaries():
    return {
        "windows-x64.zip": b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0\x64\x86",
        "ubuntu-x86_64.tar.gz": b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\0",
        "macos-arm64.tar.gz": b"\xcf\xfa\xed\xfe\x0c\0\0\x01" + bytes(12),
    }


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.info = dict(version="v0.1.0-preview.10", commit="a" * 40, rustc="b" * 40, lock="c" * 64)
        self.binaries = sample_binaries()

    def test_version(self):
        for value in ("v1.2.3", "v0.1.0-preview.4", "v0.1.0-ci.1", "v1.0.0-beta"):
            with patch.dict(os.environ, KAKIKAKE_RELEASE=value):
                self.assertEqual(release_version(), value)
        for value in ("", "1.0.0", "v01.2.3", "v1.2.3\n", "v1.2.3-../test", "v1.2.3-$(date)",
                      "v1.2.3-'x'", "v1.2.3-" + "a" * 65):
            with self.subTest(value=value), patch.dict(os.environ, KAKIKAKE_RELEASE=value):
                with self.assertRaises(ValueError):
                    release_version()

    def test_native_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for target, (_, exe, suffix) in TARGETS.items():
                folder = root / ("build-" + target)
                folder.mkdir()
                binary = self.binaries[suffix]
                (folder / exe).write_bytes(binary)
                info = dict(**self.info, target=target, sha256=digest(binary), dependencies={"lib-1": "N"})
                record = folder / "build.json"
                record.write_text(json.dumps(info))
            files, roles = release.read_builds(root, self.info)
            self.assertEqual(files, self.binaries)
            self.assertEqual(roles["lib-1"], {"W": "N", "U": "N", "M": "N"})
            for field in (*self.info, "target", "sha256", "dependencies"):
                record.write_text(json.dumps({**info, field: ""}))
                with self.subTest(field=field), self.assertRaises(ValueError):
                    release.read_builds(root, self.info)
            record.unlink()
            with self.assertRaises(FileNotFoundError):
                release.read_builds(root, self.info)

    def test_wrong_architecture(self):
        for suffix in self.binaries:
            for name, data in self.binaries.items():
                if name != suffix:
                    with self.subTest(suffix=suffix, name=name), self.assertRaises(ValueError):
                        release.check_binary(data, suffix)
        with self.assertRaises(ValueError):
            release.check_binary(self.binaries["windows-x64.zip"][:-2] + b"\x64\xaa", "windows-x64.zip")

    def test_archives_and_installers(self):
        version = self.info["version"]
        files = release.assemble(self.info, self.binaries, b"licenses")
        self.assertEqual(len(files), 8)
        self.assertEqual(files.pop("SHA256SUMS"), checksums(files))
        manual = release.guide(self.info)
        self.assertIn(version.encode(), manual)
        self.assertIn(self.info["commit"].encode(), manual)
        for _, exe, suffix in TARGETS.values():
            name = f"kakikake-{version}-{suffix}"
            archive = files[name]
            windows = suffix.endswith(".zip")
            contents = {exe: self.binaries[suffix], "README-ja.md": manual, NOTICES: b"licenses"}
            self.assertEqual(unpack(archive, contents, windows), contents)
            for op in ("install", "uninstall"):
                script = files[op + (".ps1" if windows else ".sh")].decode()
                self.assertNotIn("\r", script)
                self.assertIn(f"$version = '{version}'" if windows else f"version={version}\n", script)
                for data in contents.values():
                    self.assertIn(digest(data), script)
                if windows and op == "install":
                    self.assertIn(f"/releases/download/{version}/{name}'", script)
                    self.assertIn(f"$archiveHash = '{digest(archive)}'", script)
                if not windows:
                    self.assertIn(f"asset=kakikake-$version-{suffix}\n"
                                  f"            archive_sha={digest(archive)}\n"
                                  f"            binary_sha={digest(contents[exe])}", script)

    def test_template_changes_fail_closed(self):
        for script in ("", "setting\nsetting"):
            with self.assertRaises(ValueError):
                release.replace_one(script, "^setting$", "replacement")

    def test_reject_oversize(self):
        with self.assertRaisesRegex(ValueError, "installer limit"):
            release.assemble(self.info, self.binaries, bytes(16 * 1024**2 + 1))


if __name__ == "__main__":
    unittest.main()
