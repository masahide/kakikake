import itertools
import unittest
from dataclasses import replace
from datetime import datetime, timedelta, timezone

from model import Graph, Reader, Stop, Version, encode, prune_candidate


class ModelTests(unittest.TestCase):
    def setUp(self):
        self.r2 = Version("r2", "f", "商品名と値段".encode(), recorded=2)

    def test_identical_branch_permutations_and_new_third_branch(self):
        peers = [Version(actor, "f", b"same", ("r2",), actor=actor) for actor in "ABC"]
        for order in itertools.permutations(peers):
            g = Graph([self.r2, *order])
            self.assertEqual({"A": ("A", "B", "C")}, g.current("f"))
            self.assertEqual([["A"]], g.rows(("same",), history=False))
            g.add(Version("next", "f", b"next", g.base("A")))
            for peer in order:
                g.add(peer)
            self.assertEqual(("next",), g.heads("f"))
            g.add(Version("earlier", "f", b"other", ("B",), recorded=-50))
            self.assertEqual(("earlier", "next"), g.heads("f"))

    def test_hidden_current_is_not_the_previous_visible_version(self):
        s1 = Version("s1", "f", b"TEST_WITHHOLD", ("r2",), policy="held")
        g = Graph([self.r2, s1])
        self.assertFalse(g.rows(("値段",), history=False))
        self.assertEqual([["r2"]], g.rows(("値段",)))
        with self.assertRaisesRegex(Stop, "stale_ref"):
            g.base("r2")
        g.add(Version("b", "f", b"safe", ("r2",)))
        with self.assertRaisesRegex(Stop, "conflict"):
            g.base("b")

    def test_private_content_and_partial_failure(self):
        s1 = Version("s1", "f", b"TEST_WITHHOLD", ("r2",), policy="pending")
        s2 = Version("s2", "f", b"fixed", ("s1",))
        reader = Reader(Graph([self.r2, s1, s2]))
        for state in ("pending", "held"):
            reader.apply_policy("s1", state)
            private = reader.search("TEST_WITHHOLD")
            self.assertEqual(reader.search("absent"), private)
            self.assertFalse(private["items"])
            self.assertEqual(0, private["exit"])
            self.assertNotIn(b"s1", encode(private))
            for pair in (("s1",), ("s1", "s2"), ("s2", "s1")):
                with self.assertRaisesRegex(Stop, "content_withheld"):
                    reader.show(*pair)
        self.assertEqual([b"fixed"], reader.show("s2"))
        reader.graph.add(Version("bad", "g", b"", policy="failed"))
        partial = reader.search("TEST_WITHHOLD")
        self.assertEqual(reader.search("absent"), partial)
        self.assertEqual(8, partial["exit"])
        self.assertEqual({"issues": ["unreadable"], "exclusions": ["content_withheld"]},
                         partial["coverage"])

    def test_1026_saved_versions_pagination_and_late_delivery(self):
        vs = [self.r2]
        for i in range(1, 26):
            vs.append(Version(f"v{i}", "f", f"review {i}".encode(), (vs[-1].ref,), recorded=2+i))
        vs.extend(Version(f"x{i}", f"f{i}", b"", recorded=30+i)
                  for i in range(1, 1001))
        reader = Reader(Graph(vs))
        pages, token = [], None
        while True:
            batch, token = reader.page(0, 1100, 20, token)
            pages.append(batch)
            if len(pages) == 1:
                reader.graph.add(Version("late", "g", b"later", recorded=30))
            if token is None:
                break
        self.assertEqual(52, len(pages))
        self.assertIn("r2", pages[51])
        seen = list(itertools.chain.from_iterable(pages))
        self.assertCountEqual([v.ref for v in vs], seen)

    def test_revoke_after_first_page(self):
        g = Graph([self.r2, Version("new", "g", b"new", recorded=3)])
        reader = Reader(g)
        _, token = reader.page(0, 10, 1)
        with self.assertRaisesRegex(Stop, "invalid_cursor"):
            reader.page(0, 9, 1, token)
        reader.apply_policy("r2", "held")
        with self.assertRaisesRegex(Stop, "invalid_cursor"):
            reader.page(0, 10, 1, token)
        self.assertFalse(reader.search("値段")["items"])

    def test_midnight_and_different_timezones(self):
        jst = timezone(timedelta(hours=9))
        start = int(datetime(2026, 12, 29, tzinfo=jst).timestamp())
        vs = [replace(self.r2, saved=start-2, recorded=start+3),
              Version("fallback", "g", b"other", recorded=start+3)]
        reader = Reader(Graph(vs))
        self.assertEqual(["r2"], reader.page(start-86400, start, 10)[0])
        self.assertEqual(["fallback"], reader.page(start, start+86400, 10)[0])
        utc_midnight = int(datetime(2026, 12, 29, tzinfo=timezone.utc).timestamp())
        self.assertEqual(["r2", "fallback"], reader.page(utc_midnight-86400, utc_midnight, 10)[0])

    def test_group_matching_lines_not_whole_versions(self):
        g = Graph([replace(self.r2, ref="r0", fid="other", recorded=-1)])
        for i in range(20):
            body = f"{i}\n商品名と値段\n".encode()
            g.add(Version(str(i), "f", body, (str(i-1),) if i else (), recorded=i))
        rows = g.rows(("値段", "商品名"))
        self.assertEqual([list(map(str, range(20))), ["r0"]], rows)
        g.add(Version("twice", "f", self.r2.body + b"\n" + self.r2.body, ("19",), recorded=21))
        self.assertEqual(["twice"], g.rows(("値段", "商品名"))[0])
        Reader(g).apply_policy("10", "held")
        self.assertEqual([1, 9, 10, 1], list(map(len, g.rows(("値段", "商品名")))))

    def test_delete_and_edit(self):
        deleted = Version("delete", "f", b"", ("r2",), action="deleted")
        g = Graph([self.r2, deleted])
        self.assertFalse(g.rows(("商品名",)))
        self.assertEqual([["r2"]], g.rows(("商品名",), history=False, deleted=True))
        g.add(Version("edit", "f", b"keep", ("r2",)))
        self.assertEqual(("delete", "edit"), g.heads("f"))
        with self.assertRaisesRegex(Stop, "conflict"):
            g.base("edit")

    def test_foreign_parent_and_replay(self):
        g = Graph([self.r2])
        with self.assertRaisesRegex(Stop, "missing_or_foreign_parent"):
            g.add(Version("oops", "different", b"", ("r2",)))
        with self.assertRaisesRegex(Stop, "id_collision"):
            g.add(replace(self.r2, body=b"another"))

    def test_prune_boundaries(self):
        for binary, days in ((False, 180), (True, 30)):
            now = days * 86400
            self.assertFalse(prune_candidate(now=now-1, superseded=0, binary=binary))
            self.assertTrue(prune_candidate(now=now, superseded=0, binary=binary))
            self.assertFalse(prune_candidate(now=now, superseded=0, binary=binary, protected=True))
            self.assertFalse(prune_candidate(now=now, superseded=None, binary=binary))
