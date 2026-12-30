import os
import tempfile
import unittest
from pathlib import Path

from cryptography.exceptions import InvalidTag

from archive import backup, restore_flat, verify
from model import Box, Graph, Stop, Version, encode


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="kakikake-backup-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "detached.ka"
        self.out = self.root / "restore"
        self.out.mkdir()
        self.key = os.urandom(32)
        self.box = Box(self.key)
        self.versions = [Version("a", "f", "前の一行".encode(), name="手元.md"),
                         Version("b", "f", "今日の結果".encode(), ("a",), name="手元.md"),
                         Version("r1", "image", b"\x89PNG\r\n\xff", name="sample.png")]

    def test_detached_copy_and_wrong_key(self):
        self.assertFalse(backup(Graph(self.versions), self.box, self.path))
        packet = self.path.read_bytes()
        for v in self.versions:
            self.assertNotIn(v.body, packet)
            self.assertNotIn(v.name.encode(), packet)
        with self.assertRaises(InvalidTag):
            verify(Box(os.urandom(32)), self.path)
        with self.assertRaises(InvalidTag):
            verify(Box(self.key, "another-vault"), self.path)
        with self.assertRaises(FileExistsError):
            backup(Graph(self.versions), self.box, self.path)
        archive, _ = verify(Box(self.key), self.path)
        self.assertEqual(self.versions, list(archive.nodes.values()))

    @unittest.skipUnless(os.name == "nt", "Windows file creation")
    def test_verify_before_restore_and_do_not_overwrite(self):
        backup(Graph(self.versions), self.box, self.path)
        packet = self.path.read_bytes()
        self.path.write_bytes(packet[:-1])
        with self.assertRaises(InvalidTag):
            restore_flat(self.box, self.path, self.out)
        self.assertFalse(list(self.out.iterdir()))
        self.path.write_bytes(packet)
        self.assertEqual({"手元.md": "b", "sample.png": "r1"},
                         restore_flat(Box(self.key), self.path, self.out))
        for v in self.versions[1:]:
            self.assertEqual(v.body, (self.out / v.name).read_bytes())
        (self.out / "手元.md").write_bytes(b"newer")
        with self.assertRaisesRegex(Stop, "not_empty"):
            restore_flat(self.box, self.path, self.out)
        self.assertEqual(b"newer", (self.out / "手元.md").read_bytes())

    def test_private_intermediate_not_in_archive(self):
        private = Version("secret-id", "f", b"TEST_WITHHOLD", ("b",), policy="held")
        later = Version("d", "f", b"fixed", ("secret-id",))
        self.assertTrue(backup(Graph([*self.versions, private, later]), self.box, self.path))
        graph, incomplete = verify(self.box, self.path)
        self.assertTrue(incomplete)
        payload = encode([v.pack() for v in graph.nodes.values()])
        self.assertNotIn(b"secret-id", payload)
        self.assertNotIn(private.body, [v.body for v in graph.nodes.values()])
        self.assertTrue(graph.nodes["d"].gap)
        self.assertEqual(("b",), graph.nodes["d"].parents)
