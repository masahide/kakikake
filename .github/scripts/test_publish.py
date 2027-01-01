"""No network or credentials. Simulate interruptions at the GitHub API boundary."""
from hashlib import sha256
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock

from publish import check_version, is_newer, publish


TAG = "v1.2.3"
COMMIT = "a" * 40


class Server:
    def __init__(self):
        self.tag = self.release = self.latest = None
        self.writes = []
        self.fail_at = None
        self.move_tag = False

    def __call__(self, method, path, data=None, *, missing=False):
        if method == "GET":
            if path.startswith("releases?"):
                return [self.release] if self.release else []
            if path.startswith("git/ref/tags/"):
                return self.tag
            if path == "releases/latest":
                return self.latest
            if path == "releases/11" or path.startswith("releases/tags/"):
                return self.release
        if self.fail_at == len(self.writes):
            self.fail_at = None
            raise ConnectionError(path)
        self.writes.append((method, path))
        if path == "git/refs":
            assert self.tag is None
            self.tag = {"object": {"type": "commit", "sha": data["sha"]}}
            return self.tag
        if path == "releases":
            assert data["draft"] and self.release is None
            self.release = dict(data, id=11, assets=[], html_url="https://example.org/release")
            return self.release
        if path.startswith("releases/11/assets?name="):
            assert self.release["draft"]
            name = path.split("=")[1]
            tag = self.release["tag_name"]
            self.release["assets"].append({
                "name": name, "state": "uploaded", "digest": "sha256:" + sha256(data).hexdigest(),
                "browser_download_url": f"https://example.org/releases/download/{tag}/{name}",
            })
            if self.move_tag:
                self.tag["object"]["sha"] = "b" * 40
            return {}
        if method == "PATCH" and path == "releases/11":
            assert self.release["draft"] and len(self.release["assets"]) == 6
            self.release.update(data)
            return self.release
        raise AssertionError((method, path, missing))


class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dist = Path(temp.name)
        self.api = Server()
        self.build(TAG)

    def build(self, tag):
        self.tag = tag
        for p in self.dist.iterdir():
            p.unlink()
        names = ["install.sh", "install.ps1"]
        names += [f"kakikake-{tag}-{t}" for t in (
            "windows-x64.zip", "macos-arm64.tar.gz", "ubuntu-x86_64.tar.gz"
        )]
        manifest = b""
        for name in sorted(names):
            (self.dist / name).write_bytes(name.encode())
            manifest += f"{sha256(name.encode()).hexdigest()}  {name}\n".encode()
        (self.dist / "SHA256SUMS").write_bytes(manifest)
        self.hash = sha256(manifest).hexdigest()

    def run_publish(self):
        return publish(self.api, self.dist, self.tag, COMMIT, self.hash)

    def test_publish_then_retry_is_read_only(self):
        self.run_publish()
        self.assertEqual(self.api.release["make_latest"], "true")
        self.assertEqual(self.api.writes[-1], ("PATCH", "releases/11"))
        self.api.writes.clear()
        self.run_publish()
        self.assertEqual(self.api.writes, [])

    def test_interrupted_upload_only_fills_missing_files(self):
        self.api.fail_at = 5
        with self.assertRaises(ConnectionError):
            self.run_publish()
        self.assertTrue(self.api.release["draft"])
        self.assertEqual(len(self.api.release["assets"]), 3)
        self.api.release["target_commitish"] = "main"
        self.api.release["body"] += "## What's changed"
        self.run_publish()
        self.assertEqual(len(self.api.writes), 9)
        self.assertFalse(self.api.release["draft"])

    def test_unrelated_or_rebuilt_draft_is_left_alone(self):
        self.api.fail_at = 2
        with self.assertRaises(ConnectionError):
            self.run_publish()
        original = self.api.release["body"]
        for body in [None, "manual draft", original.replace(self.hash, "0" * 64)]:
            self.api.release["body"] = body
            with self.assertRaisesRegex(ValueError, "draft"):
                self.run_publish()
            self.assertEqual(len(self.api.writes), 2)

    def test_mismatched_draft_is_never_overwritten(self):
        self.api.fail_at = 3
        with self.assertRaises(ConnectionError):
            self.run_publish()
        self.api.release["assets"][0]["digest"] = "wrong"
        with self.assertRaises(ValueError):
            self.run_publish()
        self.assertEqual(len(self.api.writes), 3)

    def test_if_tag_moves_draft_stays_private(self):
        self.api.move_tag = True
        with self.assertRaises(ValueError):
            self.run_publish()
        self.assertTrue(self.api.release["draft"])

    def test_no_writes_on_file_or_commit_mismatch(self):
        self.api.tag = {"object": {"type": "commit", "sha": "other"}}
        with self.assertRaises(ValueError):
            self.run_publish()
        self.assertEqual(self.api.writes, [])
        self.api = Mock()
        (self.dist / "install.sh").write_text("changed")
        with self.assertRaises(ValueError):
            self.run_publish()
        self.api.assert_not_called()

    def test_previews_and_late_builds_do_not_move_latest(self):
        self.api.latest = {"tag_name": "v1.10.0"}
        self.run_publish()
        self.assertEqual(self.api.release["make_latest"], "false")
        self.api = Server()
        self.build("v2.0.0-preview.1")
        self.run_publish()
        self.assertTrue(self.api.release["prerelease"])
        self.assertEqual(self.api.release["make_latest"], "false")
        self.assertTrue(is_newer("v1.10.0", {"tag_name": "v1.9.0"}))

    def test_version_inputs(self):
        for bad in ["", "1.2.3", "v1.2.3\n", "v1.02.3", "v1.2.3-../tag", "v1.2.3-0"]:
            with self.assertRaises(ValueError):
                check_version(bad)
