"""Fault and mixed-reader checks. Only disposable ledgers, bare Git and loopback HTTP."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import sqlite3
from tempfile import TemporaryDirectory
from threading import Barrier, Event

from live_packs import Trial
from pack_store import HEAD, store


def once(server, op, callback, after=False):
    slot = "after_write" if after else "intercept"

    def trigger(handler, operation, name, data):
        if op != operation:
            return False
        setattr(server, slot, None)
        callback(handler, name, data)
        return True

    setattr(server, slot, trigger)


def confirm(t, *args, expected=0):
    token = t.cli("A", *args, "--preview")["confirmation_id"]
    return t.cli("A", *args, "--confirm", token, expected=expected)


def damaged(handler, name, *_):
    gen, body = handler.server.objects.read(name)
    handler.reply(200, body[:-1] + bytes([body[-1] ^ 1]), gen)


def mixed(t, old):
    t.cli("A", "init", exe=old)
    first = t.cli("A", "add", "--new", "part.md", "initial", exe=old)["ref"]
    t.cli("A", "sync", exe=old)
    # A new reader can still publish loose data to a format 1 catalog.
    t.cli("A", "add", "--to", first, "loose")
    t.cli("A", "sync")
    t.cli("B", "join", exe=old)
    assert t.cli("B", "show", first, exe=old)["items"][0]["text"] == "initial"
    pending = t.cli("B", "add", "--new", "offline.md", "saved", exe=old)["ref"]
    x = t.cli("A", "add", "--new", "x.md", "x")["ref"]
    y = t.cli("A", "add", "--new", "y.md", "y")["ref"]
    assert t.cli("A", "sync")["sent"] == 2
    for step in range(2):
        before = t.snapshot()
        assert t.cli("B", "sync", exe=old, expected=4)["error"]["code"] == "verification_failed"
        assert before == t.snapshot()
        assert t.cli("B", "show", pending, exe=old)["items"][0]["text"] == "saved"
        if step == 0:
            # Removing the only pack must not permit a client to downgrade again.
            confirm(t, "vault", "purge", "--file", x)
    assert t.cli("B", "sync")["sent"] == 1
    assert t.cli("B", "show", y)["items"][0]["text"] == "y"
    assert t.cli("A", "sync")["received"] == 1
    print("Mixed readers, sticky format and pending edits OK")


def legacy_reservations(t, old):
    # The previous executable recorded reservations by version ID. Recover
    # both bodies into one pack and remove only the abandoned generations.
    server = t.server
    t.cli("A", "init", exe=old)
    for name in ("x.md", "y.md"):
        t.cli("A", "add", "--new", name, "draft", exe=old)
    once(server, "POST_head", lambda h, *_: h.reply(503))
    t.cli("A", "sync", exe=old, expected=7)
    before = t.snapshot()
    assert len(before) == 3
    assert t.cli("A", "sync")["sent"] == 2
    assert t.snapshot().keys() & before.keys() == {"head"}
    assert server.counts["DELETE_body"] == 2
    assert t.cli("B", "join")["recorded"] == 2
    print("Legacy reservations reclaimed after pack publication OK")


def failures(t):
    server = t.server
    objects = server.objects
    t.cli("A", "init")
    t.cli("B", "join")
    t.cli("A", "sync")
    base = objects.read(HEAD)
    x = t.cli("A", "add", "--new", "x.md", "original")["ref"]
    y = t.cli("A", "add", "--new", "y.md", "separate")["ref"]
    once(server, "POST_body", lambda h, *_: h.reply(507))
    assert t.cli("A", "sync", expected=7)["error"]["code"] == "quota_exceeded"
    assert objects.read(HEAD) == base and 0 in t.sizes().values()
    # Terminate our own CLI after the body PUT has committed but before the reply.
    written, resume = Event(), Event()

    def block(handler, *_):
        written.set()
        resume.wait(timeout=30)
        handler.close_connection = True

    once(server, "POST_body", block, after=True)
    with t.start("A", "sync") as p:
        try:
            assert written.wait(timeout=30)
        finally:
            p.kill()
            p.wait(timeout=10)
            resume.set()
    assert objects.read(HEAD) == base and 0 not in t.sizes().values()
    for ref in (x, y):
        assert t.cli("A", "status", ref)["cloud"]["state"] == "unconfirmed"
    server.counts.clear()
    once(server, "POST_head", lambda h, *_: h.reply(503), after=True)
    assert t.cli("A", "sync", expected=7)["error"]["code"] == "sync_unavailable"
    assert server.counts["POST_body"] == 0 and objects.read(HEAD) != base
    generation = objects.read(HEAD)
    assert t.cli("A", "sync")["sent"] == 0 and objects.read(HEAD) == generation
    local = t.cli("B", "add", "--new", "pending.md", "pending")["ref"]

    once(server, "GET_body", damaged)
    assert t.cli("B", "sync", expected=4)["error"]["code"] == "verification_failed"
    assert not (t.base / "B/x.md").exists() and not (t.base / "B/y.md").exists()
    assert objects.read(HEAD) == generation
    assert t.cli("B", "show", local)["items"][0]["text"] == "pending"
    server.counts.clear()
    result = t.cli("B", "sync")
    assert (result["received"], result["sent"]) == (2, 1)
    assert server.counts["GET_body"] == 2  # one pack and one upload readback
    t.cli("A", "sync")

    # Lose a body response, then change membership. The old body must not be published.
    a = t.cli("A", "add", "--new", "a.md", "visible")["ref"]
    b = t.cli("A", "add", "--new", "b.md", "excluded")["ref"]
    prior = t.sizes()
    once(server, "POST_body", lambda h, *_: setattr(h, "close_connection", True), after=True)
    assert t.cli("A", "sync", expected=7)["error"]["code"] == "sync_unavailable"
    orphan, = t.sizes().keys() - prior.keys()
    confirm(t, "vault", "scope", "--exclude", "b.md")
    assert t.cli("A", "sync")["sent"] == 1
    assert orphan not in t.sizes() and server.counts["DELETE_body"] == 1
    assert t.cli("B", "sync")["received"] == 1
    assert t.cli("B", "show", a)["items"][0]["text"] == "visible"
    assert t.cli("B", "show", b, expected=3)["error"]["code"] == "ref_not_found"
    print("Quota, forced exit, lost replies, corruption, scope change and reclamation OK")


def recheck(t):
    server = t.server
    t.cli("A", "init")
    x = t.cli("A", "add", "--new", "x.md", "original")["ref"]
    y = t.cli("A", "add", "--new", "y.md", "other")["ref"]
    # While the client is reading back the staged pack, a scan sees a replaced
    # working file. Its identity must be resolved before publication.
    def replace(handler, name, *_):
        tmp = t.base / "replacement"
        tmp.write_bytes(b"different")
        tmp.replace(t.base / "A/x.md")
        assert t.cli("A", "scan")["held"] == 1
        gen, data = server.objects.read(name)
        handler.reply(200, data, gen)

    once(server, "GET_body", replace)
    server.counts.clear()
    assert t.cli("A", "sync")["sent"] == 1
    assert server.counts["POST_body"] == 2 and server.counts["DELETE_body"] == 1
    assert server.counts["POST_head"] == 1 and len(t.sizes()) == 2
    t.cli("B", "join")
    assert not (t.base / "B/x.md").exists() and (t.base / "A/x.md").read_bytes() == b"different"
    assert t.cli("B", "show", x, expected=3)["error"]["code"] == "ref_not_found"
    assert t.cli("B", "show", y)["items"][0]["text"] == "other"
    print("Changed eligibility during readback, replanning and stale pack reclamation OK")


def maintenance(t):
    server = t.server
    t.cli("A", "init")
    keep = t.cli("A", "add", "--new", "keep.md", "keep")["ref"]
    old = t.cli("A", "add", "--new", "x.md", "original")["ref"]
    current = t.cli("A", "add", "--to", old, "new")["ref"]
    stop = t.cli("A", "add", "--new", "stop.md", "stop")["ref"]
    assert t.cli("A", "sync")["sent"] == 4
    server.read_sizes.clear()
    out = t.base / "current-only"
    selected = t.cli("D", "restore", "--from", "cloud", "--to", out,
                     "--key-file", t.base / "recovery.kr", *t.args)
    assert len(server.read_sizes) == 1
    assert {item["ref"] for item in selected["items"]} == {keep, current, stop}
    assert (out / "x.md").read_bytes() == b"original\nnew"
    assert not (out / ".history" / old).exists()
    t.cli("B", "join")
    t.cli("A", "sync")
    t.cli("B", "add", "--to", stop, "offline")
    # Fail a partial rewrite before CAS, then after CAS. Only one replacement is needed.
    before = server.objects.read(HEAD)
    args = ("vault", "prune", "--shared", "--text-days", "0")
    once(server, "GET_body", damaged)
    assert confirm(t, *args, expected=4)["error"]["code"] == "verification_failed"
    assert server.objects.read(HEAD) == before and len(t.sizes()) == 2
    once(server, "POST_head", lambda h, *_: h.reply(503))
    confirm(t, *args, expected=7)
    assert server.objects.read(HEAD) == before
    assert t.cli("A", "show", old)["items"][0]["text"] == "original"
    server.counts.clear()
    once(server, "POST_head", lambda h, *_: h.reply(503), after=True)
    confirm(t, *args, expected=7)
    assert server.counts["POST_body"] == 0
    t.cli("A", "sync")
    t.cli("A", "show", old, expected=3)
    once(server, "POST_head", lambda h, *_: h.reply(503), after=True)
    confirm(t, "vault", "purge", "--file", stop, expected=7)
    assert t.cli("A", "sync")["sent"] == t.cli("B", "sync")["sent"] == 0
    assert (t.base / "B/stop.md").read_bytes() == b"stop\noffline"
    assert t.cli("B", "status")["quarantines"]
    server.read_sizes.clear()
    t.cli("C", "join", "--exclude", "keep.md")
    assert len(server.read_sizes) == 1 and not (t.base / "C/stop.md").exists()
    assert not (t.base / "C/keep.md").exists()
    db, = (t.base / "home-C").glob("vaults-v1/*/ledger.db")
    with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as con:
        assert con.execute("SELECT id FROM body").fetchall() == [(current,)]
    con.close()
    assert t.cli("C", "show", keep, expected=3)["error"]["code"] == "not_downloaded"
    excluded = t.base / "excluded.md"
    assert t.cli("C", "restore", keep, "--to", excluded, expected=3)["error"]["code"] == "not_downloaded"
    assert not excluded.exists()
    assert t.cli("C", "show", old, expected=3)["error"]["code"] == "history_pruned"
    assert t.cli("C", "show", current)["items"][0]["text"] == "original\nnew"
    assert t.cli("C", "show", stop, expected=3)["error"]["code"] == "ref_not_found"
    state = server.objects.read(HEAD)
    damaged_out = t.base / "incomplete"
    once(server, "GET_body", damaged)
    t.cli("D", "restore", "--from", "cloud", "--to", damaged_out,
          "--key-file", t.base / "recovery.kr", *t.args, expected=4)
    assert not (damaged_out / "keep.md").exists() and not (damaged_out / "x.md").exists()
    server.read_sizes.clear()
    out = t.base / "detached"
    t.cli("D", "restore", "--from", "cloud", "--to", out, "--key-file",
          t.base / "recovery.kr", *t.args, "--history", expected=8)
    assert len(server.read_sizes) == 1 and server.objects.read(HEAD) == state
    assert not (out / "stop.md").exists() and (out / "keep.md").read_bytes() == b"keep"
    assert (out / "x.md").read_bytes() == b"original\nnew"
    print("Partial prune and stop, retained originals, excluded ledger and read-only restore OK")


def receiving_race(t):
    t.cli("A", "init")
    t.cli("B", "join")
    for i in range(257):
        (t.base / "A" / f"{i:03}.md").write_bytes(str(i).encode())
    assert t.cli("A", "sync")["sent"] == 257
    reads = []

    def advance(handler, op, name, data):
        if op == "GET_body":
            reads.append(name)
            if len(reads) == 2:
                t.server.intercept = None
                (t.base / "A/new.md").write_bytes(b"late")
                assert t.cli("A", "sync")["sent"] == 1
        return False

    t.server.intercept = advance
    result = t.cli("B", "sync")
    assert len(reads) == 2 and reads[0] != reads[1]
    assert result["received"] == result["applied"] == 258
    assert t.cli("B", "sync")["received"] == 0
    assert t.history("A", 258) == t.history("B", 258)
    print("Mid-download catalog change preserves the first batch and logical counts OK")


def competing(t):
    t.cli("A", "init")
    x = t.cli("A", "add", "--new", "x.md", "x")["ref"]
    y = t.cli("A", "add", "--new", "y.md", "y")["ref"]
    t.cli("A", "sync")
    t.cli("B", "join")
    t.cli("A", "sync")
    for pc in ("A", "B"):
        for ref in (x, y):
            t.cli(pc, "add", "--to", ref, pc)
    barrier = Barrier(2)

    def race(handler, op, *_):
        if op == "POST_head":
            barrier.wait(timeout=30)
            t.server.intercept = None
        return False

    t.server.intercept = race
    t.server.counts.clear()
    with ThreadPoolExecutor(2) as workers:
        results = list(workers.map(lambda pc: t.cli(pc, "sync"), ("A", "B")))
    assert sum(item["sent"] for item in results) == 4
    assert t.server.counts["POST_body"] == 2 and len(t.sizes()) == 4
    for pc in ("A", "B"):
        assert t.cli(pc, "sync")["conflicts"] == 2
        assert (t.base / pc / "x.md").read_text() == "x\n" + pc
    assert t.history("A", 6) == t.history("B", 6)
    print("Simultaneous conditional publication of two packs and conflict preservation OK")


def expanded_git(t):
    # This source batch fits in 32 MiB but its eight encrypted zlib streams do not.
    t.cli("A", "init")
    for i in range(64):
        (t.base / "A" / f"{i:02}.png").write_bytes(random.Random(i).randbytes(524250))
    assert t.cli("A", "sync")["sent"] == 64
    sizes = t.sizes()
    assert len(sizes) == 9 and sum(n for k, n in sizes.items() if k != "head") > 32 * 1024 * 1024
    assert t.cli("B", "join")["recorded"] == 64
    for i in range(64):
        assert (t.base / "B" / f"{i:02}.png").read_bytes() == random.Random(i).randbytes(524250)
    print("Git batch split after compression expanded the input OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--baseline", type=Path)
    opts = parser.parse_args()
    exe = opts.candidate.resolve(strict=True)
    for check in (failures, recheck, maintenance, competing, receiving_race):
        with TemporaryDirectory(prefix="kk-http-") as tmp, store() as s:
            check(Trial(exe, Path(tmp), s))
    if opts.baseline:
        with TemporaryDirectory(prefix="kk-batch-") as tmp:
            expanded_git(Trial(exe, Path(tmp)))
        with TemporaryDirectory(prefix="kk-legacy-") as tmp, store() as s:
            legacy_reservations(Trial(exe, Path(tmp), s), opts.baseline.resolve(strict=True))
        for git in (False, True):
            with TemporaryDirectory(prefix="kk-mixed-") as tmp, store() as s:
                mixed(Trial(exe, Path(tmp), None if git else s), opts.baseline.resolve(strict=True))
