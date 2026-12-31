"""Local release verification tests. No downloaded files or build tree needed."""
from io import BytesIO
import os
from pathlib import Path
import stat
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import Mock
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import release_assets as release
from package_release import assemble
from test_package_release import sample_binaries


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "download"
        self.folder.mkdir()
        self.manifest = self.folder / "SHA256SUMS"
        self.version = "v1.2.3"
        info = dict(version=self.version, commit="a" * 40)
        self.assets = assemble(info, sample_binaries(), b"license")
        self.expected = release.digest(self.assets.pop("SHA256SUMS"))
        self.assertEqual(self.write_copy(self.assets), self.expected)

    def verify(self, checksum):
        release.verify(self.folder, checksum, self.version)

    def write_copy(self, assets):
        for name, data in assets.items():
            (self.folder / name).write_bytes(data)
        manifest = release.checksums(assets)
        self.manifest.write_bytes(manifest)
        return release.digest(manifest)

    def test_read_only_without_build_inputs(self):
        def snapshot():
            return {p.name: (p.stat().st_mtime_ns, p.read_bytes()) for p in self.folder.iterdir()}

        before = snapshot()
        self.verify(self.expected.upper())
        self.assertEqual(before, snapshot())
        with self.assertRaisesRegex(ValueError, "digest"):
            self.verify("0" * 64)

    def test_missing_extra_and_alias(self):
        path = self.folder / "install.sh"
        alternate = path.rename(self.folder / "install-copy.sh")
        with self.assertRaisesRegex(ValueError, "eight"):
            self.verify(self.expected)
        outside = alternate.rename(self.folder.parent / "other")
        with self.assertRaisesRegex(ValueError, "eight"):
            self.verify(self.expected)
        outside.rename(path)
        (self.folder / "extra").mkdir()
        with self.assertRaisesRegex(ValueError, "eight"):
            self.verify(self.expected)

    def test_wrong_version(self):
        with self.assertRaisesRegex(ValueError, "eight"):
            release.verify(self.folder, self.expected, "v1.2.4")
        with self.assertRaises(ValueError):
            release.verify(self.folder, self.expected, "../version")

    def test_scripts_must_match_the_archive(self):
        for script in ("install.sh", "install.ps1"):
            with self.subTest(script=script):
                for marker in (b"https://github.com/", self.version.encode()):
                    wrong = self.assets[script].replace(marker, b"wrong")
                    digest = self.write_copy({**self.assets, script: wrong})
                    with self.assertRaisesRegex(ValueError, "check " + script):
                        self.verify(digest)

    def test_hard_link(self):
        try:
            os.link(self.folder / "install.sh", self.folder.parent / "other")
        except PermissionError:
            self.skipTest("hard link creation denied")
        with self.assertRaisesRegex(ValueError, "regular"):
            self.verify(self.expected)

    def test_link_metadata(self):
        for directory, mode, attrs in [
            (True, stat.S_IFLNK, 0), (False, stat.S_IFLNK, 0),
            (True, stat.S_IFDIR, stat.FILE_ATTRIBUTE_REPARSE_POINT),
            (False, stat.S_IFREG, stat.FILE_ATTRIBUTE_REPARSE_POINT),
        ]:
            path = Mock()
            path.name = "link"
            path.lstat.return_value = Mock(st_mode=mode, st_file_attributes=attrs, st_nlink=1)
            with self.subTest(directory=directory, mode=mode), self.assertRaises(ValueError):
                release.check_path(path, directory=directory)

    def test_each_changed_payload(self):
        for name, data in self.assets.items():
            path = self.folder / name
            path.write_bytes(data + b"x")
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "changed release"):
                self.verify(self.expected)
            path.write_bytes(data)

    def test_invalid_manifest_even_with_matching_digest(self):
        data = self.manifest.read_bytes()
        for changed in (data[:-1], data + data.splitlines(True)[0],
                        data.replace(b"  ", b" "), data.replace(b"\n", b"\r\n"),
                        data.replace(b"install.sh", b"../install.sh"), b"\xff"):
            self.manifest.write_bytes(changed)
            with self.assertRaisesRegex(ValueError, "invalid SHA256SUMS"):
                self.verify(release.digest(changed))

    def test_changed_contents_even_with_matching_manifest(self):
        name = next(n for n in self.assets if n.endswith(".zip"))
        members = ["kakikake.exe", "README-ja.md", release.NOTICES]
        files = release.unpack(self.assets[name], members, True)
        for member in members:
            package = release.pack({**files, member: b"changed"}, True)
            digest = self.write_copy({**self.assets, name: package})
            with self.subTest(member=member), self.assertRaises(ValueError):
                self.verify(digest)
        for script in ("install.ps1", "uninstall.ps1", "install.sh", "uninstall.sh"):
            digest = self.write_copy({**self.assets, script: b"changed"})
            with self.subTest(script=script), self.assertRaisesRegex(ValueError, "check " + script):
                self.verify(digest)

    def test_windows_probes_require_the_full_package(self):
        binary = sample_binaries()["windows-x64.zip"]
        name = next(n for n in self.assets if n.endswith(".zip"))
        self.assertEqual(release.windows_executable(self.assets[name]), binary)
        incomplete = {"kakikake.exe": binary, "README-ja.md": b"readme"}
        with self.assertRaisesRegex(ValueError, "archive layout"):
            release.windows_executable(release.pack(incomplete, True))

    def test_archive_links(self):
        buf = BytesIO()
        with zipfile.ZipFile(buf, "w") as archive:
            member = zipfile.ZipInfo("link")
            member.external_attr = stat.S_IFLNK << 16
            archive.writestr(member, b"target")
        with self.assertRaisesRegex(ValueError, "ZIP metadata"):
            release.unpack(buf.getvalue(), ["link"], True)
        buf = BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as archive:
            member = tarfile.TarInfo("link")
            member.type = tarfile.SYMTYPE
            member.linkname = "target"
            archive.addfile(member)
        with self.assertRaisesRegex(ValueError, "tar metadata"):
            release.unpack(buf.getvalue(), ["link"], False)


if __name__ == "__main__":
    unittest.main()
