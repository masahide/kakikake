"""Test packaging and verification together using inert executable headers."""
from io import BytesIO
import json
import os
from pathlib import Path
import re
import stat
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import Mock, patch
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import build_release
import package_release as package
import release_assets as release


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
                self.assertEqual(build_release.release_version(), value)
        for value in ("", "1.0.0", "v01.2.3", "v1.2.3\n", "v1.2.3-../test", "v1.2.3-$(date)",
                      "v1.2.3-'x'", "v1.2.3-" + "a" * 65):
            with self.subTest(value=value), patch.dict(os.environ, KAKIKAKE_RELEASE=value):
                with self.assertRaises(ValueError):
                    build_release.release_version()

    def test_native_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for target, (_, exe, suffix) in release.TARGETS.items():
                folder = root / ("build-" + target)
                folder.mkdir()
                binary = self.binaries[suffix]
                (folder / exe).write_bytes(binary)
                info = dict(**self.info, target=target, sha256=release.digest(binary),
                            dependencies={"lib-1": "N"})
                record = folder / "build.json"
                record.write_text(json.dumps(info))
            files, roles = package.read_builds(root, self.info)
            self.assertEqual(files, self.binaries)
            self.assertEqual(roles["lib-1"], {"W": "N", "U": "N", "M": "N"})
            for field in (*self.info, "target", "sha256", "dependencies"):
                record.write_text(json.dumps({**info, field: ""}))
                with self.subTest(field=field), self.assertRaises(ValueError):
                    package.read_builds(root, self.info)
            record.unlink()
            with self.assertRaises(FileNotFoundError):
                package.read_builds(root, self.info)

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
        files = package.assemble(self.info, self.binaries, b"licenses")
        self.assertEqual(len(files), 8)
        self.assertEqual(files.pop("SHA256SUMS"), release.checksums(files))
        manuals = package.guides(self.info)
        self.assertEqual(set(manuals), {"README.md", "README-ja.md"})
        for name, source, alternate in (("README.md", "help.txt", "README-ja.md"),
                                        ("README-ja.md", "help-ja.txt", "README.md")):
            manual = manuals[name].decode()
            self.assertIn(version, manual)
            self.assertIn(f"/blob/{self.info['commit']}/docs/guide/{name}", manual)
            self.assertIn(f"](./{alternate})", manual)
            help_text = (build_release.ROOT / "src/live" / source).read_text(encoding="utf-8")
            self.assertIn(help_text.strip(), manual)
        for _, exe, suffix in release.TARGETS.values():
            name = f"kakikake-{version}-{suffix}"
            archive = files[name]
            windows = suffix.endswith(".zip")
            contents = {exe: self.binaries[suffix], **manuals, release.NOTICES: b"licenses"}
            self.assertEqual(release.unpack(archive, contents, windows), contents)
            for op in ("install", "uninstall"):
                script = files[op + (".ps1" if windows else ".sh")].decode()
                self.assertNotIn("\r", script)
                self.assertIn(f"$version = '{version}'" if windows else f"version={version}\n", script)
                for data in contents.values():
                    self.assertIn(release.digest(data), script)
                if windows and op == "install":
                    self.assertIn(f"/releases/download/{version}/{name}'", script)
                    self.assertIn(f"$archiveHash = '{release.digest(archive)}'", script)
                if not windows:
                    self.assertIn(f"asset=kakikake-$version-{suffix}\n"
                                  f"            archive_sha={release.digest(archive)}\n"
                                  f"            binary_sha={release.digest(contents[exe])}", script)

    def test_template_changes_fail_closed(self):
        for script in ("", "setting\nsetting"):
            with self.assertRaises(ValueError):
                package.replace_one(script, "^setting$", "replacement")

    def test_reject_oversize(self):
        with self.assertRaisesRegex(ValueError, "installer limit"):
            package.assemble(self.info, self.binaries, bytes(16 * 1024**2 + 1))


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "download"
        self.folder.mkdir()
        self.manifest = self.folder / "SHA256SUMS"
        self.version = "v1.2.3"
        info = dict(version=self.version, commit="a" * 40)
        self.assets = package.assemble(info, sample_binaries(), b"license")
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

    def test_readme_uses_latest_but_scripts_pin_their_archives(self):
        for filename in release.GUIDES:
            readme = (build_release.ROOT / filename).read_text(encoding="utf-8")
            for name in release.scripts_for(True) + release.scripts_for(False):
                url = "https://github.com/masahide/kakikake/releases/latest/download/" + name
                with self.subTest(readme=filename, script=name):
                    self.assertNotIn(b"/releases/latest/", self.assets[name])
                    if name == "install.sh":
                        self.assertIn(f"curl -fsSL {url} | sh", readme.splitlines())
                    elif name.endswith(".sh"):
                        self.assertRegex(readme, rf"curl [^\n]*-\w*L\w* [^\n]*{re.escape(url)} \| sh")
                    else:
                        self.assertIn(f"irm -UseBasicParsing {url} | iex", readme)
        self.verify(self.expected)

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
        members = ["kakikake.exe", "README.md", "README-ja.md", release.NOTICES]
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
        files = release.unpack(self.assets[name], ["kakikake.exe", *release.GUIDES, release.NOTICES], True)
        for missing in (*release.GUIDES, release.NOTICES):
            incomplete = {key: data for key, data in files.items() if key != missing}
            with self.subTest(missing=missing), self.assertRaisesRegex(ValueError, "archive layout"):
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
