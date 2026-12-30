"""Tests run entirely in temporary directories, without contacting GitHub."""
import os
import subprocess
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

from cryptography.exceptions import InvalidTag

from git_storage import BRANCH, GitBranch, GitPeer, github_url
from model import Graph, Stop, Version, encode
from objects import Changed
from scale import example_versions


class GitTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="kakikake git ")
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.remote = self.home / "remote.git"
        subprocess.run(["git", "init", "--bare", "--quiet", "--template=", str(self.remote)],
                       cwd=self.home, check=True, capture_output=True)
        self.a = GitBranch(self.home / "A", self.remote)
        self.b = GitBranch(self.home / "B", self.remote)
        self.key = os.urandom(32)
        self.home_pc = GitPeer(self.a, self.key, "A")
        self.laptop = GitPeer(self.b, self.key, "B")
        self.r2 = Version("r2", "bakery", "商品名を短くしてみよう".encode(),
                          name="パン屋/調査.md", recorded=1)
        self.r4 = replace(self.r2, ref="r4", parents=("r2",), actor="B",
                          body=self.r2.body + "\n280円が見えた".encode(), recorded=2)

    def initial(self):
        self.home_pc.init()
        self.assertEqual("sent", self.home_pc.send(self.r2))

    def test_encrypted_round_trip(self):
        self.initial()
        self.assertEqual(self.r2, self.laptop.receive("bakery").nodes["r2"])
        self.laptop.acknowledge(self.r2)
        self.assertEqual("sent", self.laptop.send(self.r4))
        g = self.home_pc.receive("bakery")
        self.assertEqual(("r4",), g.heads("bakery"))
        self.assertEqual(self.r4, g.nodes["r4"])
        self.assertEqual(["B"], self.home_pc.read().data["files"]["bakery"]["r2"]["received"])

    def test_branch_round_trip(self):
        self.assertIsNone(self.a.known())
        self.assertIsNone(self.a.tip())
        first = self.a.commit(b"synthetic", {}, None)
        self.a.publish(first, None)
        self.assertEqual(first, self.b.fetch())
        later = self.b.commit(b"next", {}, first)
        self.b.publish(later, first)
        self.assertEqual(later, self.a.fetch())

    def fixture_git(self, *args, **kwargs):
        # Direct access only to this test's disposable server, including its old objects.
        return self.a.run(f"--git-dir={self.remote}", *args, init=True, **kwargs)

    def test_stale_push_preserves_both_edits(self):
        self.initial()
        base = self.laptop.read()
        other = replace(self.r4, actor="A", ref="a1", body=b"different")
        self.home_pc.send(other)
        with self.assertRaises(Changed):
            self.laptop.publish_batch(base, [self.r4])
        self.assertEqual(("a1",), self.home_pc.receive("bakery").heads("bakery"))
        self.laptop.send(self.r4)
        g = self.home_pc.receive("bakery")
        self.assertEqual(("a1", "r4"), g.heads("bakery"))
        self.assertEqual(other, g.nodes["a1"])
        self.assertEqual(self.r4, g.nodes["r4"])
        with self.assertRaisesRegex(Stop, "conflict"):
            g.base("r4")

    def test_equal_edits_stay_in_history(self):
        self.initial()
        other = replace(self.r4, actor="A", ref="a1")
        self.home_pc.send(other)
        self.laptop.send(self.r4)
        g = self.home_pc.receive("bakery")
        self.assertEqual({"a1": ("a1", "r4")}, g.current("bakery"))
        self.home_pc.send(replace(self.r2, ref="later", parents=g.base("a1"), body=b"later"))
        self.assertEqual(("later",), self.laptop.receive("bakery").heads("bakery"))

    def test_purge_during_push_rejects_stale_writes_but_old_commits_remain(self):
        self.initial()
        stale = self.laptop.read()
        old_blob = stale.data["files"]["bakery"]["r2"]["oid"]
        self.home_pc.purge("bakery", self.home_pc.read())
        with self.assertRaises(Changed):
            self.laptop.publish_batch(stale, [self.r4])
        with self.assertRaisesRegex(Stop, "purged"):
            self.laptop.send(self.r4)
        self.assertEqual(["head"], list(self.a.snapshot(self.a.tip())))
        self.assertNotEqual(b"", self.fixture_git("cat-file", "blob", old_blob))
        for peer in (self.home_pc, self.laptop):
            peer.confirm_erased("bakery", isolated=False, local_clean=True)
        self.assertFalse(self.home_pc.complete("bakery", retained_versions_cleared=True))
        fresh = GitBranch(self.home / "new", self.remote)
        with self.assertRaisesRegex(Stop, "purged"):
            GitPeer(fresh, self.key, "A").receive("bakery")
        with self.assertRaisesRegex(Stop, "git_failed"):
            fresh.blob(old_blob)

    def test_purge_requires_a_new_preview_after_edit(self):
        self.initial()
        preview = self.home_pc.read()
        self.laptop.send(self.r4)
        with self.assertRaises(Changed):
            self.home_pc.purge("bakery", preview)
        self.assertEqual(self.r4, self.home_pc.receive("bakery").nodes["r4"])

    def test_prune_preserves_current_and_blocks_republication(self):
        self.initial()
        self.laptop.send(self.r4)
        preview = self.home_pc.read()
        old_oid = preview.data["files"]["bakery"]["r2"]["oid"]
        with self.assertRaisesRegex(Stop, "protected"):
            self.home_pc.prune(preview, "bakery", "r4", {"r4"})
        with self.assertRaisesRegex(Stop, "protected"):
            self.home_pc.prune(preview, "bakery", "r2", set())
        self.home_pc.prune(preview, "bakery", "r2", {"r2"})
        g = self.laptop.receive("bakery")
        self.assertEqual(self.r4, g.nodes["r4"])
        self.assertEqual("pruned", g.nodes["r2"].policy)
        self.assertFalse(g.nodes["r2"].body)
        self.assertNotIn(old_oid, self.b.snapshot(self.b.tip()).values())
        self.assertTrue(self.fixture_git("cat-file", "blob", old_oid))
        with self.assertRaisesRegex(Stop, "history_pruned"):
            self.laptop.send(self.r2)

    def test_lost_reply_does_not_duplicate_commits(self):
        self.initial()
        original = self.b.publish

        def interrupted(commit, parent):
            original(commit, parent)
            raise TimeoutError()

        with patch.object(self.b, "publish", side_effect=interrupted):
            with self.assertRaises(TimeoutError):
                self.laptop.send(self.r4)
        published = self.a.tip()
        retry = GitPeer(GitBranch(self.home / "B", self.remote), self.key, "B")
        self.assertEqual("sent", retry.send(self.r4))
        self.assertEqual(published, self.a.tip())
        with self.assertRaisesRegex(Stop, "id_collision"):
            retry.send(replace(self.r4, body=b"changed"))
        self.assertEqual(published, self.a.tip())

    def test_removed_remote_branch_is_not_recreated(self):
        self.initial()
        known = self.laptop.read()
        self.fixture_git("update-ref", "-d", BRANCH, known.generation)
        with self.assertRaises(Changed):
            self.laptop.publish_batch(known, [self.r4])
        with self.assertRaisesRegex(Stop, "git_failed"):
            self.laptop.send(self.r4)
        with self.assertRaisesRegex(Stop, "already_initialized"):
            self.laptop.init()
        self.assertIsNone(self.a.tip())

    def test_rewound_branch_refused_after_restart(self):
        self.initial()
        previous = self.laptop.read()
        self.laptop.send(self.r4)
        self.fixture_git("update-ref", BRANCH, previous.generation, self.b.tip())
        fresh_process = GitPeer(GitBranch(self.home / "B", self.remote), self.key, "B")
        with self.assertRaisesRegex(Stop, "rollback"):
            fresh_process.read()

    def test_private_intermediate_absent_from_entire_remote(self):
        self.initial()
        hidden = replace(self.r4, ref="withheld-private-id", body=b"TEST_WITHHOLD", policy="held")
        visible = replace(self.r4, parents=(hidden.ref,))
        with self.assertRaisesRegex(Stop, "content_withheld"):
            self.laptop.send(hidden)
        graph = Graph([self.r2, hidden, visible])
        public = graph.publish("r4", set(graph.nodes))
        self.laptop.send(public)
        received = self.home_pc.receive("bakery")
        self.assertTrue(received.nodes["r4"].gap)
        self.assertEqual(("r2",), received.nodes["r4"].parents)
        self.assertNotIn(hidden.ref.encode(), encode(self.home_pc.read().data))
        objects = self.fixture_git("rev-list", "--objects", "--all").splitlines()
        dump = self.fixture_git("cat-file", "--batch",
                                data=b"".join(row.split()[0]+b"\n" for row in objects))
        for clear in [self.r2.name.encode(), self.r2.body, hidden.body,
                      hidden.ref.encode(), b"bakery", "280円が見えた".encode()]:
            self.assertNotIn(clear, dump)
        self.assertIn(b"Kakikake <sync@kakikake.invalid>", dump)

    def test_initialization_race_and_unrelated_main(self):
        other = self.a.commit(b"unrelated", {}, None)
        self.a.run("push", self.a.url, f"{other}:refs/heads/main")
        self.home_pc.init()
        before = self.a.tip()
        with self.assertRaisesRegex(Stop, "already_initialized"):
            self.laptop.init()
        with self.assertRaises(Changed):
            self.b.publish(self.b.commit(b"racing initialization", {}, None), None)
        self.home_pc.send(self.r2)
        self.assertNotEqual(before, self.a.tip())
        self.assertEqual(other, self.fixture_git("rev-parse", "refs/heads/main").decode().strip())
        self.assertEqual({BRANCH, "refs/heads/main"},
                         set(self.fixture_git("for-each-ref", "--format=%(refname)").decode().splitlines()))

    def test_wrong_key_and_unrelated_branch_cannot_be_adopted(self):
        self.initial()
        before = self.a.tip()
        with self.assertRaises(InvalidTag):
            GitPeer(self.b, os.urandom(32), "B").read()
        with self.assertRaises(InvalidTag):
            GitPeer(self.b, self.key, "B", "different").read()
        self.assertIsNone(self.b.known())
        self.assertEqual(before, self.b.tip())
        with self.assertRaisesRegex(Stop, "not_fast_forward"):
            self.a.publish(self.a.commit(b"unrelated", {}, None), before)

    def test_batch_and_size_guard(self):
        self.home_pc.init()
        view = self.home_pc.read()
        with patch("git_storage.MAX_BLOB", 100):
            with self.assertRaisesRegex(Stop, "blob_too_large"):
                self.home_pc.publish_batch(view, [self.r2])
        with patch("git_storage.MAX_PUSH", 200):
            with self.assertRaisesRegex(Stop, "push_too_large"):
                self.home_pc.publish_batch(view, [self.r2, self.r4])
        self.assertEqual(view.generation, self.a.tip())
        self.home_pc.publish_batch(view, [self.r2, self.r4])
        self.assertEqual(view.data["seq"] + 1, self.laptop.read().data["seq"])
        self.assertEqual(["r2", "r4"], list(self.laptop.receive("bakery").nodes))

    def test_1026_versions_use_one_branch_update(self):
        self.home_pc.init()
        view = self.home_pc.read()
        versions = example_versions()
        with patch.object(self.a, "run", wraps=self.a.run) as commands:
            self.home_pc.publish_batch(view, versions)
        names = [call.args[0] for call in commands.call_args_list]
        self.assertEqual(1, names.count("push"))
        self.assertEqual(1, names.count("fast-import"))
        self.assertLess(len(names), 20)
        self.assertEqual(1001, len(self.laptop.read().data["files"]))
        scratch = self.laptop.receive("scratch")
        self.assertEqual(versions[0], scratch.nodes["r2"])
        self.assertEqual(("v25",), scratch.heads("scratch"))
        self.assertEqual(1027, len(self.b.snapshot(self.b.known())))
        receipts = list(scratch.nodes.values())
        with patch.object(self.b, "publish", wraps=self.b.publish) as pushes:
            self.laptop.publish_batch(self.laptop.read(), [], receipts=receipts)
            self.laptop.publish_batch(self.laptop.read(), [], receipts=receipts)
            self.assertEqual(1, pushes.call_count)
        seen = self.home_pc.read().data["files"]["scratch"]
        self.assertTrue(all(e["received"] == ["B"] for e in seen.values()))

    def test_push_rejection_does_not_confirm_a_version(self):
        self.initial()
        before = self.a.tip()
        self.fixture_git("config", "receive.denyNonFastForwards", "true")
        self.fixture_git("config", "receive.hideRefs", BRANCH)
        with self.assertRaises((Changed, Stop)):
            self.laptop.send(self.r4)
        self.assertEqual(before, self.a.tip())
        self.assertEqual(("r2",), self.home_pc.receive("bakery").heads("bakery"))

    @unittest.skipUnless(os.name == "nt", "Windows working files")
    def test_two_local_vaults_and_scope_change_before_push(self):
        from local_store import Store

        sessions = []
        for label in ("A", "B"):
            home = self.home / ("work-" + label)
            home.mkdir()
            workspace = Store(home, os.urandom(32), label)
            sessions.append(workspace)
            self.addCleanup(workspace.close)
        a, b = sessions
        self.home_pc.init()
        filename = "調査.md"
        (a.root / filename).write_bytes(self.r2.body)
        a.capture("paper", "monday", filename)
        self.home_pc.send_durable(a, "monday")
        first = self.laptop.receive("paper").nodes["monday"]
        b.install(first)
        tuesday = b.write("trip-01", "monday", "280円が見えた".encode())
        commit = self.b.commit

        def pause_before_push(*args):
            candidate = commit(*args)
            b.set_scope("paper", False)
            return candidate

        with patch.object(self.b, "commit", side_effect=pause_before_push):
            with self.assertRaisesRegex(Stop, "excluded"):
                self.laptop.send_durable(b, tuesday)
        self.assertEqual(("monday",), self.home_pc.receive("paper").heads("paper"))
        b.set_scope("paper", True)
        self.laptop.send_durable(b, tuesday)
        latest = self.home_pc.receive("paper").nodes[tuesday]
        a.write("apply", "monday", b"", received=latest)
        self.assertEqual(("matched", tuesday), a.status("paper"))
        self.assertEqual(self.r4.body, (a.root / filename).read_bytes())
        for device in (a, b):
            self.assertFalse((device.root / ".git").exists())


class URLTests(unittest.TestCase):
    def test_only_github_repository_urls(self):
        for prefix in ("https://github.com/", "git@github.com:", "ssh://git@github.com/"):
            self.assertEqual(prefix+"owner/vault.git", github_url(prefix+"owner/vault"))
            self.assertEqual(prefix+"owner/vault.git", github_url(prefix+"owner/vault.git"))
        for url in ("https://account:token@github.com/u/r", "https://github.com/u/r?token=value",
                    "https://github.com/u/..", "https://github.com/u/repo/tree/main",
                    "git@other.example:u/r", "https://github.com/u/r\n", "--mirror",
                    "http://github.com/u/r", "file:///path", "ssh://github.com/u/r"):
            with self.subTest(url=url), self.assertRaisesRegex(Stop, "invalid_github_url"):
                github_url(url)
