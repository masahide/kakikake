import os
import tempfile
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from dataclasses import replace
from pathlib import Path
from threading import Barrier

from cryptography.exceptions import InvalidTag

from model import Graph, Stop, Version, encode
from objects import Changed, Missing, Objects
from sync import Peer


class ProtocolCases:
    """Run the very same schedules against both storage adapters."""
    def setUp(self):
        self.key = os.urandom(32)
        self.vault = uuid.uuid4().hex
        self.a = Peer(self.remote, self.key, "A", self.vault)
        self.b = Peer(self.remote, self.key, "B", self.vault)
        self.a.init()
        self.r2 = Version("r2", "f", "商品名を短くしてみよう".encode(),
                          name="パン屋/調査.md", recorded=1)
        self.r4 = replace(self.r2, ref="r4", parents=("r2",), actor="B",
                          body=self.r2.body + "\n280円が見えた".encode(), recorded=2)
        self.a.send(self.r2)

    @unittest.skipUnless(os.name == "nt", "Windows file sharing")
    def test_independent_workspaces_and_restart(self):
        from local_store import Store

        tmp = tempfile.TemporaryDirectory(prefix="two-devices-")
        self.addCleanup(tmp.cleanup)
        work = {}
        for actor in ("A", "B"):
            home = Path(tmp.name) / actor
            home.mkdir()
            work[actor] = Store(home, os.urandom(32), actor)
            self.addCleanup(work[actor].close)
        a, b = work.values()
        path = "調査.md"
        (a.root / path).write_bytes(self.r2.body)
        a.capture("story", "monday", path)
        proposed = a.graph().nodes["monday"]
        self.assertEqual("sent", self.a.send(proposed))
        a.confirm_sent(proposed)
        incoming = self.b.receive("story").nodes["monday"]
        b.install(incoming)
        self.b.acknowledge(b.graph().nodes["monday"])
        self.assertEqual([["monday"]], b.graph().rows(("商品名",)))
        actual = b.write("trip-01", "monday", "280円が見えた".encode())
        result = b.graph().nodes[actual]
        self.assertEqual("sent", self.b.send(result))
        b.confirm_sent(result)
        # New network session. It cannot use the previous client's in-memory graph.
        again = Peer(self.remote, self.key, "A", self.vault)
        g = again.receive("story")
        a.write("apply-01", "monday", b"", received=g.nodes[actual])
        again.acknowledge(a.graph().nodes[actual])
        for vault in (a, b):
            self.assertEqual(("matched", actual), vault.status("story"))
            self.assertEqual(self.r4.body, (vault.root / path).read_bytes())
            self.assertEqual(self.r2.body, vault.graph().nodes["monday"].body)
        self.assertEqual(["A"], self.b.read().data["files"]["story"][actual]["received"])

        (b.root / path).write_bytes(b"offline unrecorded")
        self.a.purge("story", again.read())
        with self.assertRaisesRegex(Stop, "purged"):
            self.b.send(result)
        b.isolate("story")
        self.assertFalse(b.graph().nodes)
        self.assertEqual(b"offline unrecorded", (b.root / path).read_bytes())
        self.assertTrue(self.a.sweep("story"))
        self.assertFalse(self.a.complete("story", retained_versions_cleared=True))

    @unittest.skipUnless(os.name == "nt", "Windows file sharing")
    def test_outbox_survives_all_three_transfer_boundaries(self):
        from local_store import Store

        for index, phase in enumerate(("placeholder", "uploaded", "published")):
            with self.subTest(phase=phase), tempfile.TemporaryDirectory() as path:
                home = Path(path)
                key = os.urandom(32)
                fid, ref = f"offline{index}", f"new{index}"
                local = Store(home, key)
                try:
                    (local.root / "memo.md").write_bytes(b"pending")
                    local.capture(fid, ref)

                    def interrupt(stage):
                        if phase == stage:
                            raise TimeoutError()

                    with self.assertRaises(TimeoutError):
                        self.a.send_durable(local, ref, interrupt)
                    original_slot = local.outbound(ref)[0]
                    self.assertEqual("unconfirmed", local.one("SELECT cloud FROM versions")[0])
                finally:
                    local.close()
                reopened = Store(home, key)
                try:
                    peer = Peer(self.remote, self.key, "A", self.vault)
                    if phase == "published":
                        with self.assertRaisesRegex(Stop, "already_published"):
                            peer.cancel_pending(reopened, ref)
                    peer.send_durable(reopened, ref)
                    self.assertEqual("sent", reopened.one("SELECT cloud FROM versions")[0])
                    self.assertIsNone(reopened.outbound(ref))
                    self.assertEqual([original_slot], [name for name, _ in
                                                       self.remote.list(peer.prefix(fid))])
                    self.assertEqual(b"pending", self.b.receive(fid).nodes[ref].body)
                finally:
                    reopened.close()

    @unittest.skipUnless(os.name == "nt", "Windows file sharing")
    def test_outbox_refuses_purged_file_on_restart(self):
        from local_store import Store

        with tempfile.TemporaryDirectory() as path:
            store = Store(Path(path), os.urandom(32), "B")
            try:
                (store.root / "パン屋").mkdir()
                store.install(self.r2)
                local_ref = store.write("trip-01", "r2", b"offline")

                def interrupt(stage):
                    if stage == "uploaded":
                        raise TimeoutError()

                with self.assertRaises(TimeoutError):
                    self.b.send_durable(store, local_ref, interrupt)
                self.a.purge("f", self.a.read())
                self.assertTrue(self.a.sweep("f"))
                with self.assertRaisesRegex(Stop, "purged"):
                    Peer(self.remote, self.key, "B", self.vault).send_durable(store, local_ref)
                self.assertFalse(self.remote.list(self.b.prefix("f")))
                store.isolate("f")
                self.assertFalse(store.graph().nodes)
            finally:
                store.close()

    def test_round_trip_and_receipt(self):
        g = self.b.receive("f")
        self.assertEqual(self.r2, g.nodes["r2"])
        self.assertEqual([], self.a.read().data["files"]["f"]["r2"]["received"])
        self.b.acknowledge(g.nodes["r2"])
        self.assertEqual(["B"], self.a.read().data["files"]["f"]["r2"]["received"])
        self.assertEqual("sent", self.b.send(self.r4))
        self.assertEqual("sent", self.b.send(self.r4))
        self.assertEqual(self.r4, self.a.receive("f").nodes["r4"])
        self.assertEqual(2, len(self.remote.list(self.a.prefix("f"))))
        for name, _ in self.remote.list(self.vault + "/"):
            raw = self.remote.read(name)[1]
            self.assertNotIn(self.r2.body, raw)
            self.assertNotIn(self.r2.name.encode(), raw)
            self.assertNotIn(self.r2.name, name)

    @unittest.skipUnless(os.name == "nt", "Windows file sharing")
    def test_scope_checked_at_both_transfer_boundaries(self):
        from local_store import Store

        for stage in ("placeholder", "uploaded"):
            with self.subTest(stage=stage), tempfile.TemporaryDirectory() as path:
                key = os.urandom(32)
                local = Store(Path(path), key)
                try:
                    (local.root / "memo.md").write_bytes(b"local data")
                    local.capture(stage, stage)

                    def exclude(phase):
                        if phase == stage:
                            local.set_scope(stage, False)

                    with self.assertRaisesRegex(Stop, "excluded"):
                        self.a.send_durable(local, stage, exclude)
                    slot = local.outbound(stage)[0]
                    if stage == "placeholder":
                        self.assertEqual(b"", self.remote.read(slot)[1])
                finally:
                    local.close()
                reopened = Store(Path(path), key)
                try:
                    with self.assertRaisesRegex(Stop, "excluded"):
                        self.a.send_durable(reopened, stage)
                    self.assertNotIn(stage, self.b.read().data["files"])
                    stale = self.b.read()
                    self.a.cancel_pending(reopened, stage)
                    with self.assertRaises(Changed):
                        self.b._commit(stale, dict(stale.data))
                    self.assertIsNone(reopened.outbound(stage))
                    self.assertFalse(self.remote.list(self.b.prefix(stage)))
                finally:
                    reopened.close()

    def test_offline_branches_and_rebase_only_control_record(self):
        ta = self.a.reserve(replace(self.r4, actor="A", ref="a1", body=b"different"))
        tb = self.b.reserve(self.r4)
        ga, gb = self.a.upload(ta), self.b.upload(tb)
        self.a.commit(ta, ga)
        with self.assertRaises(Changed):
            self.b.commit(tb, gb)
        self.b.commit(tb, gb, self.b.read())
        for p in (self.a, self.b):
            g = p.receive("f")
            self.assertEqual(("a1", "r4"), g.heads("f"))
            with self.assertRaisesRegex(Stop, "conflict"):
                g.base("a1")
        self.b.send(replace(self.r4, ref="merge", parents=("a1", "r4"), body=b"both"))
        self.assertEqual(("merge",), self.a.receive("f").heads("f"))

    def test_equal_offline_bytes_and_later_edit(self):
        self.a.send(replace(self.r4, ref="a1", actor="A"))
        self.b.send(self.r4)
        for p in (self.a, self.b):
            self.assertEqual({"a1": ("a1", "r4")}, p.receive("f").current("f"))
        parents = self.b.receive("f").base("a1")
        self.b.send(replace(self.r4, ref="later", parents=parents, body=b"next"))
        self.assertEqual(("later",), self.a.receive("f").heads("f"))
        self.assertEqual(self.r4, self.a.receive("f").nodes["r4"])

    def test_private_intermediate_does_not_cross(self):
        s1 = replace(self.r4, ref="secret-id", body=b"TEST_WITHHOLD", policy="held")
        s2 = replace(self.r4, parents=(s1.ref,))
        graph = Graph([self.r2, s1, s2])
        with self.assertRaisesRegex(Stop, "content_withheld"):
            self.b.send(s1)
        outgoing = graph.publish(s2.ref, set(graph.nodes))
        self.b.send(outgoing)
        replay = self.a.receive("f")
        self.assertEqual(("r2",), replay.nodes["r4"].parents)
        self.assertTrue(replay.nodes["r4"].gap)
        self.assertNotIn(b"secret-id", encode(self.a.read().data))
        self.assertNotIn("secret-id", replay.nodes)
        self.assertEqual([["r4"], ["r2"]], replay.rows(("商品名",)))

    def test_purge_wins_before_upload(self):
        t = self.b.reserve(self.r4)
        self.a.purge("f", self.a.read())
        self.assertTrue(self.a.sweep("f"))
        with self.assertRaises((Changed, Missing)):
            self.b.upload(t)
        with self.assertRaisesRegex(Stop, "purged"):
            self.b.send(self.r4)
        self.assertFalse(self.remote.list(self.a.prefix("f")))

    def test_purge_wins_between_upload_and_commit(self):
        t = self.b.reserve(self.r4)
        g = self.b.upload(t)
        self.a.purge("f", self.a.read())
        with self.assertRaises(Changed):
            self.b.commit(t, g)
        with self.assertRaisesRegex(Stop, "purged"):
            self.b.commit(t, g, self.b.read())
        self.assertTrue(self.a.sweep("f"))
        with self.assertRaisesRegex(Stop, "purged"):
            self.b.receive("f")

    def test_publication_wins_stale_purge_must_be_reconfirmed(self):
        preview = self.a.read()
        self.b.send(self.r4)
        with self.assertRaises(Changed):
            self.a.purge("f", preview)
        self.assertEqual(self.r4, self.a.receive("f").nodes["r4"])

    def test_registration_is_not_erasure(self):
        self.a.send(Version("unrelated", "g", b"still available"))
        self.a.purge("f", self.a.read())
        self.assertTrue(self.a.sweep("f"))
        self.a.confirm_erased("f", isolated=False, local_clean=True)
        self.assertFalse(self.a.complete("f", retained_versions_cleared=True))
        with self.assertRaisesRegex(Stop, "incomplete"):
            self.b.confirm_erased("f", isolated=True, local_clean=True)
        self.b.confirm_erased("f", isolated=False, local_clean=True)
        self.assertFalse(self.a.complete("f"))
        self.assertTrue(self.a.complete("f", retained_versions_cleared=True))
        self.assertEqual(("unrelated",), self.b.receive("g").heads("g"))

    def test_wrong_key_and_reused_ref_fail_closed(self):
        before = self.a.read()
        bad = Peer(self.remote, os.urandom(32), "B", self.vault)
        with self.assertRaises(InvalidTag):
            bad.read()
        with self.assertRaises(Changed):
            bad.init()
        with self.assertRaisesRegex(Stop, "id_collision"):
            self.b.send(replace(self.r2, body=b"changed"))
        self.assertEqual(before, self.a.read())

    def test_one_winner_for_simultaneous_writes(self):
        slot = self.vault + "/race"
        barrier = Barrier(2, timeout=10)

        def attempt(value):
            barrier.wait()
            try:
                return self.remote.put(slot, value, initial), value
            except Changed:
                return None

        with ThreadPoolExecutor(max_workers=2) as pool:
            initial = self.remote.put(slot, b"base", 0)
            for _ in range(20):
                won = [r for r in pool.map(attempt, [b"one", b"two"]) if r]
                self.assertEqual([self.remote.read(slot)], won)
                initial = won[0][0]

    def test_change_between_upload_and_publication(self):
        ticket = self.b.reserve(self.r4)
        gen = self.b.upload(ticket)
        self.remote.put(ticket.slot, b"unexpected", gen)
        with self.assertRaisesRegex(Stop, "wrong_generation"):
            self.b.commit(ticket, gen)
        self.assertEqual(("r2",), self.a.receive("f").heads("f"))

    def test_batch_control_update(self):
        versions = [self.r4, Version("note", "other", b"note")]
        seq = self.a.read().data["seq"]
        self.b.batch(versions)
        self.assertEqual(seq+1, self.a.read().data["seq"])
        self.assertEqual(("r4",), self.a.receive("f").heads("f"))
        self.assertEqual(("note",), self.a.receive("other").heads("other"))


class MemoryTests(ProtocolCases, unittest.TestCase):
    def setUp(self):
        self.remote = Objects()
        super().setUp()

    def test_ack_lost_after_successful_write(self):
        store = self.remote
        put = store.put
        lost = {"upload", "head"}

        def lose_response(slot, data, expected):
            generation = put(slot, data, expected)
            cause = "head" if slot == self.a.head else "upload"
            if data and cause in lost:
                lost.remove(cause)
                raise TimeoutError()
            return generation

        store.put = lose_response
        self.assertEqual("sent", self.b.send(self.r4))
        self.assertFalse(lost)
        self.assertEqual(2, len(self.remote.list(self.a.prefix("f"))))
        self.assertEqual(self.r4, self.a.receive("f").nodes["r4"])

    def test_rollback_to_an_older_authenticated_head(self):
        gen, raw = self.remote.read(self.a.head)
        self.b.send(self.r4)
        new = self.a.read()
        self.assertNotEqual(gen, new.generation)
        self.remote.put(self.a.head, raw, new.generation)
        with self.assertRaisesRegex(Stop, "rollback"):
            self.a.read()

    def test_register_purge_during_empty_slot_creation(self):
        put = self.remote.put

        def delayed(slot, data, expected):
            if not data:
                self.a.purge("f", self.a.read())
                self.a.sweep("f")
            return put(slot, data, expected)

        self.remote.put = delayed
        with self.assertRaisesRegex(Stop, "purged"):
            self.b.reserve(self.r4)
        self.assertFalse(self.remote.list(self.a.prefix("f")))

    def test_substitution_and_damaged_payload(self):
        entry = self.a.read().data["files"]["f"]["r2"]
        gen, raw = self.remote.read(entry["slot"])
        with self.assertRaises(InvalidTag):
            self.a.box.open(["body", "f", "r2", "different"], raw)
        changed = raw[:-1] + bytes([raw[-1] ^ 1])
        self.remote.live[entry["slot"]] = gen, changed
        with self.assertRaises(InvalidTag):
            self.b.receive("f")
        self.assertEqual([], self.a.read().data["files"]["f"]["r2"]["received"])
