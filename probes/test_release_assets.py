"""Local release verification tests. No downloaded files or build tree needed."""
from io import BytesIO
import os
from pathlib import Path
import stat
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import Mock, patch
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import release_assets as release


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        work = HERE.parent / "target" / "inner-release" / "implementation-check"
        work.mkdir(parents=True, exist_ok=True)
        tmp = tempfile.TemporaryDirectory(dir=work)
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "download"
        self.folder.mkdir()
        self.manifest = self.folder / "SHA256SUMS"

        # Use small, inert substitutes to exercise all three archive layouts.
        sources = []
        self.assets = {}
        for label, suffix, *_ in release.SOURCES:
            windows = suffix.endswith(".zip")
            binary = "kakikake.exe" if windows else "kakikake"
            files = {binary: suffix.encode(), "README-ja.md": b"guide", release.NOTICES: b"notice"}
            package = release.pack(files, windows)
            self.assets[f"kakikake-{release.VERSION}-{suffix}"] = package
            exe, guide, notice = map(release.digest, files.values())
            sources.append((label, suffix, "", exe, guide))
            for op in ("install", "uninstall"):
                script = op + (".ps1" if windows else ".sh")
                line = f"{release.VERSION} {exe} {guide} {notice} {suffix} {release.digest(package)}\n"
                self.assets[script] = self.assets.get(script, b"") + line.encode()
        fixture = patch.multiple(release, SOURCES=sources, NOTICES_DIGEST=notice)
        fixture.start()
        self.addCleanup(fixture.stop)
        self.expected = self.write_copy(self.assets)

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
        release.verify(self.folder, self.expected.upper())
        self.assertEqual(before, snapshot())
        with self.assertRaisesRegex(ValueError, "digest"):
            release.verify(self.folder, "0" * 64)

    def test_missing_extra_and_alias(self):
        path = self.folder / "install.sh"
        alternate = path.rename(self.folder / "install-copy.sh")
        with self.assertRaisesRegex(ValueError, "eight"):
            release.verify(self.folder, self.expected)
        outside = alternate.rename(self.folder.parent / "other")
        with self.assertRaisesRegex(ValueError, "eight"):
            release.verify(self.folder, self.expected)
        outside.rename(path)
        (self.folder / "extra").mkdir()
        with self.assertRaisesRegex(ValueError, "eight"):
            release.verify(self.folder, self.expected)

    def test_windows_script_update_does_not_mix_versions(self):
        original = next(n for n in self.assets if n.endswith(".zip"))
        digest = release.digest(self.assets[original])
        version = release.VERSION
        release_url = f"https://github.com/masahide/kakikake/releases/download/{version}/{original}"
        package = f"{release.WINDOWS_UPDATE}\n$version = '{version}'\n".encode()
        folder = self.folder.parent / "update"
        folder.mkdir()
        for name in ("install.ps1", "uninstall.ps1"):
            data = package + self.assets[name]
            if name == "install.ps1":
                data += release_url.encode()
            (folder / name).write_bytes(data)
        with patch.object(release, "WINDOWS_ZIP", digest):
            files = release.script_update(folder)
            self.assertEqual(set(files), {"install.ps1", "uninstall.ps1", "SHA256SUMS"})
            expected = release.digest(files["SHA256SUMS"])
            (folder / "SHA256SUMS").write_bytes(files["SHA256SUMS"])
            release.verify(folder, expected, windows_scripts=True)
            with self.assertRaisesRegex(ValueError, "eight"):
                release.verify(folder, expected)
            with self.assertRaisesRegex(ValueError, "three"):
                release.verify(self.folder, self.expected, windows_scripts=True)
            for name, data in (
                ("install.ps1", files["install.ps1"].replace(b"/download/", b"/wrong/")),
                ("install.ps1", files["install.ps1"].replace(digest.encode(), b"other")),
                ("uninstall.ps1", files["uninstall.ps1"].replace(package, b"")),
                ("uninstall.ps1", files["uninstall.ps1"].replace(b"$version =", b"$other =")),
            ):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    release.check_windows_update({**files, name: data})
            (folder / "install.ps1").write_bytes(files["install.ps1"] + b"x")
            with self.assertRaisesRegex(ValueError, "changed release"):
                release.verify(folder, expected, windows_scripts=True)

    def test_path_update_keeps_original_packages(self):
        folder = self.folder.parent / "path-update"
        folder.mkdir()
        version = release.VERSION
        packages = {suffix: release.digest(self.assets[f"kakikake-{version}-{suffix}"])
                    for _, suffix, *_ in release.SOURCES}
        windows = packages.pop("windows-x64.zip")
        base = "https://github.com/masahide/kakikake/releases/download/"
        urls = {"ps1": f"{base}{version}/kakikake-{version}-windows-x64.zip",
                "sh": base + "$version/$asset"}
        for ext, url in urls.items():
            package = f"$version = '{version}'" if ext == "ps1" else f"version={version}"
            for action in ("install", "uninstall"):
                name = f"{action}.{ext}"
                data = f"# {release.PATH_UPDATE}\n{package}\n".encode() + self.assets[name]
                (folder / name).write_bytes(data + (url.encode() if action == "install" else b""))
        with patch.multiple(release, WINDOWS_ZIP=windows, UNIX_ARCHIVES=packages):
            files = release.script_update(folder, path_scripts=True)
            self.assertEqual(set(files), {"install.ps1", "uninstall.ps1", "install.sh",
                                          "uninstall.sh", "SHA256SUMS"})
            expected = release.digest(files["SHA256SUMS"])
            (folder / "SHA256SUMS").write_bytes(files["SHA256SUMS"])
            release.verify(folder, expected, path_scripts=True)
            with self.assertRaisesRegex(ValueError, "five"):
                release.verify(self.folder, self.expected, path_scripts=True)
            with self.assertRaisesRegex(ValueError, "three"):
                release.verify(folder, expected, windows_scripts=True)
            for name in sorted(files.keys() - {"SHA256SUMS"}):
                stale = files[name].replace(release.PATH_UPDATE.encode(), release.WINDOWS_UPDATE.encode())
                with self.subTest(name=name), self.assertRaises(ValueError):
                    release.check_path_update({**files, name: stale})
            for value in [urls["sh"], *packages.values()]:
                wrong = files["install.sh"].replace(value.encode(), b"wrong")
                with self.subTest(value=value), self.assertRaises(ValueError):
                    release.check_path_update({**files, "install.sh": wrong})

    def test_hard_link(self):
        try:
            os.link(self.folder / "install.sh", self.folder.parent / "other")
        except PermissionError:
            self.skipTest("hard link creation denied")
        with self.assertRaisesRegex(ValueError, "regular"):
            release.verify(self.folder, self.expected)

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
                release.verify(self.folder, self.expected)
            path.write_bytes(data)

    def test_invalid_manifest_even_with_matching_digest(self):
        data = self.manifest.read_bytes()
        for changed in (data[:-1], data + data.splitlines(True)[0],
                        data.replace(b"  ", b" "), data.replace(b"\n", b"\r\n"),
                        data.replace(b"install.sh", b"../install.sh"), b"\xff"):
            self.manifest.write_bytes(changed)
            with self.assertRaisesRegex(ValueError, "invalid SHA256SUMS"):
                release.verify(self.folder, release.digest(changed))

    def test_changed_contents_even_with_matching_manifest(self):
        name = next(n for n in self.assets if n.endswith(".zip"))
        members = ["kakikake.exe", "README-ja.md", release.NOTICES]
        files = release.unpack(self.assets[name], members, True)
        for member, reason in zip(members, ["executable", "guide", "notices"]):
            package = release.pack({**files, member: b"changed"}, True)
            digest = self.write_copy({**self.assets, name: package})
            with self.subTest(member=member), self.assertRaisesRegex(ValueError, reason):
                release.verify(self.folder, digest)
        for script in ("install.ps1", "uninstall.ps1", "install.sh", "uninstall.sh"):
            digest = self.write_copy({**self.assets, script: b"changed"})
            with self.subTest(script=script), self.assertRaisesRegex(ValueError, "check " + script):
                release.verify(self.folder, digest)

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
