import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from model import Stop, Version, un64

if os.name == "nt":
    from local_store import Store
    from windows_io import components, guarded


def fail_at(point):
    def hook(stage):
        if stage == point:
            raise OSError("simulated_io_failure")
    return hook


@unittest.skipUnless(os.name == "nt", "Windows file sharing")
class LocalTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="kakikake-")
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.key = os.urandom(32)
        self.store = Store(self.home, self.key)
        self.addCleanup(lambda: self.store.close())
        self.file = self.store.root / "memo.md"
        self.file.write_bytes(b"base")
        self.store.capture("f", "r2")

    def crash(self, point):
        self.store.close()
        child = subprocess.run([sys.executable, "-B", __file__, "--crash", point],
                               cwd=self.home, input=self.key, capture_output=True, timeout=20)
        self.assertEqual(86, child.returncode, child.stderr)
        self.store = Store(self.home, self.key)
        self.assertEqual("ok", self.store.one("PRAGMA integrity_check")[0])
        self.assertEqual([], self.store.db.execute("PRAGMA foreign_key_check").fetchall())
        return self.store.one("SELECT planned FROM writes WHERE request='q1'")[0]

    def replay(self):
        return self.store.write("q1", "r2", b"result")

    def test_retry_after_crash(self):
        planned = self.crash(self.stage)
        self.assertEqual(planned, self.replay())
        self.assertEqual(planned, self.replay())
        self.assertEqual(b"base\nresult", self.file.read_bytes())
        self.assertEqual(("matched", planned), self.store.status("f"))
        self.assertEqual(2, len(self.store.graph().nodes))

    def test_incomplete_write_fails_closed(self):
        self.crash(self.stage)
        before = self.file.read_bytes()
        self.assertNotEqual(b"base\nresult", before)
        with self.assertRaisesRegex(Stop, "blocked"):
            self.replay()
        self.assertEqual(before, self.file.read_bytes())
        self.assertEqual(("unverifiable", None), self.store.status("f"))
        with self.assertRaisesRegex(Stop, "recovery_first"):
            self.store.capture("f", "oops")
        row = self.store.one("SELECT plan FROM writes WHERE request='q1'")
        plan = self.store.box.open(["write", "q1"], row[0])
        self.assertEqual(b"base", un64(plan["before"]))
        self.assertEqual(b"base\nresult", un64(plan["next"]["body"]))

    def test_edit_before_restart(self):
        self.crash("flushed")
        self.file.write_bytes(b"different edit")
        with self.assertRaisesRegex(Stop, "blocked"):
            self.replay()
        self.assertEqual(b"different edit", self.file.read_bytes())

    def test_interrupted_response_then_new_save(self):
        planned = self.crash("done")
        self.file.write_bytes(b"later")
        self.store.capture("f", "later")
        self.assertEqual(planned, self.replay())
        self.assertEqual(b"later", self.file.read_bytes())
        with self.assertRaisesRegex(Stop, "request_id_reused"):
            self.store.write("q1", "r2", b"changed")

    def test_race_before_open(self):
        def other_writer(stage):
            if stage == "prepared":
                self.file.write_bytes(b"edit")
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.store.write("q1", "r2", b"result", hook=other_writer)
        self.assertEqual(b"edit", self.file.read_bytes())
        self.assertEqual("edited", self.store.capture("f", "edited"))

    def test_race_after_open_separate_process(self):
        def other_writer(stage):
            if stage != "locked":
                return
            child = subprocess.run(
                [sys.executable, "-B", "-c", """
import os
from pathlib import Path
for op in ("in_place", "replacement"):
    try:
        if op == "in_place":
            Path("memo.md").write_bytes(b"other")
        else:
            Path("new.txt").write_bytes(b"other")
            os.replace("new.txt", "memo.md")
    except PermissionError:
        print(op, "denied")
"""], cwd=self.file.parent, capture_output=True, timeout=10)
            self.assertEqual(0, child.returncode, child.stderr)
            self.assertEqual([b"in_place denied", b"replacement denied"], child.stdout.splitlines())
        self.store.write("q1", "r2", b"result", hook=other_writer)
        self.assertEqual(b"base\nresult", self.file.read_bytes())
        self.assertEqual(b"other", (self.file.parent / "new.txt").read_bytes())
        # Check that our fixture permits both operations after the handle is closed.
        self.file.write_bytes(b"after unlock")
        os.replace(self.file.parent / "new.txt", self.file)
        self.assertEqual(b"other", self.file.read_bytes())

    def test_same_size_same_timestamp(self):
        initial = self.file.stat()
        self.file.write_bytes(b"edit")
        os.utime(self.file, ns=(initial.st_atime_ns, initial.st_mtime_ns))
        self.assertEqual(initial.st_mtime_ns, self.file.stat().st_mtime_ns)
        self.assertEqual(("unrecorded", None), self.store.status("f"))
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.replay()

    def test_replacement_same_bytes(self):
        tmp = self.file.with_suffix(".tmp")
        tmp.write_bytes(self.file.read_bytes())
        os.replace(tmp, self.file)
        self.assertEqual(("unverifiable", None), self.store.status("f"))
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.replay()
        with self.assertRaisesRegex(Stop, "unknown_identity"):
            self.store.capture("f", "r3")
        last = self.store.one("SELECT max(id) FROM candidates")[0]
        self.assertEqual("r2", self.store.accept_continuation("f", last))
        self.assertEqual(("matched", "r2"), self.store.status("f"))
        self.assertEqual(1, len(self.store.graph().nodes))

    def test_multiple_ambiguous_replacements(self):
        for body in (b"earlier", b"later"):
            tmp = self.file.with_suffix(".tmp")
            tmp.write_bytes(body)
            os.replace(tmp, self.file)
            with self.assertRaisesRegex(Stop, "unknown_identity"):
                self.store.capture("f", "not-committed")
        self.assertEqual(["r2"], list(self.store.graph().nodes))
        with self.assertRaisesRegex(Stop, "unknown_identity"):
            self.replay()
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.store.accept_continuation("f", 1)
        ref = self.store.accept_continuation("f", 2)
        self.assertEqual(("matched", ref), self.store.status("f"))
        self.assertEqual([b"base", b"earlier", b"later"],
                         [v.body for v in self.store.graph().nodes.values()])

    def test_invalid_paths_and_aliases(self):
        for name in ("../escape", r"C:\outside", r"\\host\path", "a:stream", "aux.txt",
                     "tail.", "trailing ", "a/./x", "/x", "a//x", "nul", "a\x00b"):
            with self.subTest(name=name), self.assertRaisesRegex(Stop, "invalid_path"):
                components(name)
        with self.assertRaisesRegex(Stop, "already_exists"):
            with guarded(self.store.root, "memo.md", new=True):
                self.fail()

    def test_hard_link_refused(self):
        try:
            os.link(self.file, self.file.with_suffix(".alias"))
        except PermissionError:
            self.skipTest("environment prevents creating a hard link")
        with self.assertRaisesRegex(Stop, "multiple_links"):
            self.replay()
        self.assertEqual(b"base", self.file.read_bytes())

    def test_restore_undo_and_received(self):
        self.store.write("receive", "r2", b"", received=Version(
            "r4", "f", b"remote", ("r2",), actor="B"))
        self.assertEqual(("matched", "r4"), self.store.status("f"))
        restored = self.store.write("restore", "r4", b"", restore="r2")
        self.assertEqual(b"base", self.file.read_bytes())
        undo = self.store.write("undo", restored, b"", restore="r4")
        self.assertEqual(b"remote", self.file.read_bytes())
        self.assertEqual((restored,), self.store.graph().nodes[undo].parents)
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.store.write("undo-late", restored, b"", restore="r4")

    def test_quarantine(self):
        self.file.write_bytes(b"offline edit")
        self.store.isolate("f")
        self.assertFalse(self.store.graph().nodes)
        packet = self.store.one("SELECT packet FROM quarantines WHERE fid='f'")[0]
        self.assertEqual(b"offline edit", un64(self.store.box.open(["quarantine", "f"], packet)["disk"]))
        with self.assertRaisesRegex(Stop, "unavailable"):
            self.store.capture("f", "resurrect")

    def test_quarantine_failure_keeps_original(self):
        self.file.write_bytes(b"offline edit")
        with self.assertRaises(OSError):
            self.store.isolate("f", fail_at("quarantine_write"))
        self.assertEqual(b"offline edit", self.file.read_bytes())
        self.assertFalse(self.store.graph().nodes)
        self.assertEqual("stopped", self.store.one("SELECT state FROM files")[0])
        self.store.isolate("f")
        self.assertEqual("isolated", self.store.one("SELECT state FROM files")[0])

    def test_full_database_does_not_start_the_file_write(self):
        before = self.store.one("PRAGMA page_count")[0]
        self.store.db.execute(f"PRAGMA max_page_count={before}")
        with self.assertRaises(sqlite3.OperationalError) as caught:
            self.store.write("full", "r2", b"x" * 65536)
        self.assertEqual(sqlite3.SQLITE_FULL, caught.exception.sqlite_errorcode)
        self.assertIsNone(self.store.one("SELECT request FROM writes"))
        self.assertEqual(b"base", self.file.read_bytes())
        self.assertEqual(("matched", "r2"), self.store.status("f"))

    def test_reject_known_newer_even_when_payload_missing(self):
        token = self.store.preview("r2", b"result")
        self.store.announce("f", "r4")
        with self.assertRaisesRegex(Stop, "stale_ref"):
            self.store.write("old", "r2", b"result", confirm=token)
        self.assertEqual(b"base", self.file.read_bytes())
        self.store.write("receive", "r2", b"", received=Version(
            "r4", "f", b"remote", ("r2",), actor="B"))
        self.assertEqual(("matched", "r4"), self.store.status("f"))

    def test_confirm_intent_and_replay(self):
        with self.assertRaisesRegex(Stop, "content_withheld"):
            self.store.preview("r2", b"TEST_WITHHOLD")
        self.assertFalse(self.store.previews)
        token = self.store.preview("r2", b"result")
        self.assertIsNone(self.store.one("SELECT plan FROM writes"))
        with self.assertRaisesRegex(Stop, "confirmation_required"):
            self.store.write("changed", "r2", b"other", confirm=token)
        token = self.store.preview("r2", b"result")
        self.store.set_scope("f", False)
        with self.assertRaisesRegex(Stop, "confirmation_required"):
            self.store.write("stale", "r2", b"result", confirm=token)
        self.assertEqual(b"base", self.file.read_bytes())
        token = self.store.preview("r2", b"result")
        first = self.store.write("user", "r2", b"result", confirm=token)
        self.assertEqual(first, self.store.write("user", "r2", b"result", confirm=token))
        self.assertEqual(b"base\nresult", self.file.read_bytes())

    def test_initial_receive_never_replaces(self):
        with self.assertRaisesRegex(Stop, "already_exists"):
            self.store.install(Version("new", "other", b"remote"))
        self.assertEqual(b"base", self.file.read_bytes())

    def test_reused_id_never_creates_another_file(self):
        with self.assertRaisesRegex(Stop, "id_collision"):
            self.store.install(Version("r2", "other", b"different", name="other.md"))
        self.assertFalse((self.store.root / "other.md").exists())
        self.assertIsNone(self.store.one("SELECT request FROM writes"))

    def test_only_text_can_be_appended(self):
        for text in (b"\x80", b"\0"):
            with self.assertRaisesRegex(Stop, "unsupported_text"):
                self.store.write("bad", "r2", text)
        self.file.write_bytes(b"\xef\xbb\xbfline\r\nnext")
        self.store.capture("f", "crlf")
        self.store.write("crlf", "crlf", b"new")
        self.assertEqual(b"\xef\xbb\xbfline\r\nnext\r\nnew", self.file.read_bytes())
        image = self.store.root / "image.png"
        image.write_bytes(b"image")
        self.store.capture("img", "x", image.name)
        with self.assertRaisesRegex(Stop, "unsupported_text"):
            self.store.write("wrong", "x", b"new")
        self.assertEqual(b"image", image.read_bytes())

    def test_initial_receive_retry(self):
        v = Version("new", "other", b"remote", name="new.md")
        with self.assertRaises(OSError):
            self.store.install(v, fail_at("flushed"))
        self.assertEqual("new", self.store.install(v))
        self.assertEqual("new", self.store.install(v))
        self.assertEqual(b"remote", (self.store.root / "new.md").read_bytes())

    def test_scan_before_write_and_after_detection(self):
        with self.assertRaisesRegex(Stop, "content_withheld"):
            self.store.write("bad", "r2", b"TEST_WITHHOLD")
        self.assertIsNone(self.store.one("SELECT plan FROM writes"))
        self.assertEqual(b"base", self.file.read_bytes())
        ref = self.replay()
        with self.store.db:
            self.store.db.execute("UPDATE versions SET policy='held' WHERE ref=?", (ref,))
        with self.assertRaisesRegex(Stop, "content_withheld"):
            self.replay()


def at_stage(method, point):
    def test(self):
        self.stage = point
        method(self)
    return test


for case, phases in [
    ("test_retry_after_crash", ("prepared", "flushed", "db_in_progress", "done")),
    ("test_incomplete_write_fails_closed", ("writing", "partial")),
]:
    for phase in phases:
        setattr(LocalTests, case + "_" + phase, at_stage(getattr(LocalTests, case), phase))
    delattr(LocalTests, case)


if __name__ == "__main__" and sys.argv[1:2] == ["--crash"]:
    def crash_hook(stage):
        if stage == sys.argv[2]:
            os._exit(86)  # No close(), context manager exit or interpreter shutdown.

    writer = Store(Path.cwd(), sys.stdin.buffer.read(32))
    writer.write("q1", "r2", b"result", hook=crash_hook)
