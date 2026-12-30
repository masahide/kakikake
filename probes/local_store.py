"""Crash probe for one serialized writer. Test fixtures use short opaque IDs."""
import hashlib
import os
import sqlite3
import uuid
from dataclasses import replace
from pathlib import Path

from model import Box, Graph, Stop, Version, b64, encode, scan, un64
from windows_io import guarded, write_checked

OPEN = "stage IN ('prepared','writing','blocked')"


def noop(_):
    pass


class Store:
    def __init__(self, home: Path, key: bytes, actor="A"):
        self.root = home / "work"
        self.root.mkdir(exist_ok=True)
        self.actor = actor
        self.box = Box(key)
        self.previews = {}
        self.db = sqlite3.connect(home / "state.db", isolation_level="IMMEDIATE")
        self.db.row_factory = sqlite3.Row
        self.db.executescript(Path(__file__).with_name("ledger.sql").read_text(encoding="utf8"))

    def close(self):
        self.db.close()

    def one(self, sql, *args):
        return self.db.execute(sql, args).fetchone()

    def live(self, fid):
        row = self.one("SELECT state FROM files WHERE fid=?", fid)
        if row is None or row[0] != "live":
            raise Stop("unavailable")

    @property
    def scope(self):
        return self.one("SELECT scope_epoch FROM settings")[0]

    def set_scope(self, fid, included):
        self.live(fid)
        with self.db:
            self.db.execute("UPDATE files SET included=? WHERE fid=?", (int(included), fid))
            self.db.execute("UPDATE settings SET scope_epoch=scope_epoch+1")

    def sendable(self, ref):
        graph = self.graph()
        if ref not in graph.nodes:
            raise Stop("unavailable")
        original = graph.nodes[ref]
        if not self.one("SELECT included FROM files WHERE fid=?", original.fid)[0]:
            raise Stop("excluded")
        if self.one("SELECT id FROM candidates WHERE fid=?", original.fid):
            raise Stop("unknown_identity")
        return original, graph.publish(ref, set(graph.nodes))

    def graph(self):
        sql = """SELECT ref,packet,policy FROM versions JOIN files USING(fid)
                 WHERE state='live' ORDER BY seq"""
        return Graph(replace(Version.unpack(self.box.open(["version", r], raw)), policy=policy)
                     for r, raw, policy in self.db.execute(sql))

    def _insert(self, v: Version, cloud="pending"):
        if v.policy != "ok":
            cloud = "held"
        packet = self.box.seal(["version", v.ref], v.pack())
        self.db.execute("INSERT INTO versions(ref,fid,packet,policy,cloud) VALUES(?,?,?,?,?)",
                        (v.ref, v.fid, packet, v.policy, cloud))
        self.db.executemany("INSERT INTO links VALUES(?,?,?,?)",
                            [(v.fid, v.ref, p, int(not v.gap)) for p in v.parents])

    def _bind(self, v, identity):
        binding = self.box.seal(["bind", v.fid], [v.name, identity, v.ref])
        self.db.execute("UPDATE files SET binding=? WHERE fid=?", (binding, v.fid))

    def binding(self, fid):
        self.live(fid)
        packet = self.one("SELECT binding FROM files WHERE fid=?", fid)[0]
        if packet is None:
            raise Stop("recovery_first")
        return self.box.open(["bind", fid], packet)

    def capture(self, fid, ref, name="memo.md"):
        """Observe an existing editor file. Ambiguous identity changes are held."""
        with guarded(self.root, name, readonly=True) as (f, identity):
            body = f.read()
            g = self.graph()
            parents = ()
            if self.one("SELECT fid FROM files WHERE fid=?", fid):
                old_name, old_id, prior = self.binding(fid)
                if (old_name != name or old_id != identity or
                        self.one("SELECT id FROM candidates WHERE fid=?", fid)):
                    candidate = {"identity": identity, "name": name, "base": prior,
                                 "body": b64(body), "policy": scan(body, name)}
                    latest = self.one("SELECT packet FROM candidates WHERE fid=? ORDER BY id DESC",
                                      fid)
                    if not latest or self.box.open(["candidate", fid], latest[0]) != candidate:
                        with self.db:
                            self.db.execute("INSERT INTO candidates(fid,packet) VALUES(?,?)",
                                            (fid, self.box.seal(["candidate", fid], candidate)))
                    raise Stop("unknown_identity")
                if self.one(f"SELECT request FROM writes WHERE fid=? AND {OPEN}", fid):
                    raise Stop("recovery_first")
                prev = g.nodes[prior]
                if body == prev.body:
                    return prior
                # An unrecorded edit descends from the disk base, not a new remote head.
                parents = next((rs for rs in g.current(fid).values() if prior in rs), (prior,))
            v = Version(ref, fid, body, parents, name, self.actor, policy=scan(body, name))
            with self.db:
                self.db.execute("INSERT OR IGNORE INTO files(fid) VALUES(?)", (fid,))
                self._insert(v)
                self._bind(v, identity)
            return ref

    def accept_continuation(self, fid, confirmed_id):
        """Explicit confirmation that the entire pending sequence continues this document."""
        name, _, prior = self.binding(fid)
        rows = list(self.db.execute("SELECT id,packet FROM candidates WHERE fid=? ORDER BY id",
                                    (fid,)))
        if (not rows or rows[-1]["id"] != confirmed_id or
                self.one("SELECT ref FROM announced WHERE fid=?", fid) or
                self.one(f"SELECT request FROM writes WHERE fid=? AND {OPEN}", fid)):
            raise Stop("stale_ref")
        drafts = [self.box.open(["candidate", fid], r["packet"]) for r in rows]
        graph = self.graph()
        parents, previous = graph.base(prior), graph.nodes[prior]
        with guarded(self.root, name, readonly=True) as (f, identity):
            if (identity != drafts[-1]["identity"] or f.read() != un64(drafts[-1]["body"]) or
                    any(d["name"] != name or d["base"] != prior for d in drafts)):
                raise Stop("stale_ref")
            with self.db:
                for draft in drafts:
                    body = un64(draft["body"])
                    if body != previous.body:
                        previous = Version(uuid.uuid4().hex, fid, body, parents, name, self.actor,
                                           policy=scan(body, name))
                        self._insert(previous)
                        parents = (previous.ref,)
                self._bind(previous, identity)
                self.db.execute("DELETE FROM candidates WHERE fid=?", (fid,))
        return previous.ref

    def install(self, v, hook=noop):
        """Materialize an incoming root version without replacing an existing file."""
        if v.parents or v.action == "deleted" or not v.visible or scan(v.body, v.name) != "ok":
            raise Stop("invalid_initial_version")
        request = "install-" + v.ref
        prior = self.one("SELECT * FROM writes WHERE request=?", request)
        if prior:
            self.live(prior["fid"])
            if prior["stage"] == "done":
                if self.graph().nodes[v.ref] != v:
                    raise Stop("id_collision")
                return v.ref
            if prior["stage"] not in ("prepared", "writing"):
                raise Stop("blocked")
            plan = self.box.open(["write", request], prior["plan"])
            if plan["next"] != v.pack():
                raise Stop("id_collision")
            creating = prior["stage"] == "prepared"
        else:
            if self.one("SELECT fid FROM versions WHERE ref=?", v.ref):
                raise Stop("id_collision")
            if self.one("SELECT fid FROM files WHERE fid=?", v.fid):
                raise Stop("already_exists")
            plan = {"next": v.pack()}
            with self.db:
                self.db.execute("INSERT INTO files(fid) VALUES(?)", (v.fid,))
                self.db.execute("INSERT INTO writes VALUES(?,?,?,'prepared',?)",
                                (request, v.fid, v.ref, self.box.seal(["write", request], plan)))
            creating = True
            hook("prepared")
        with guarded(self.root, v.name, new=creating) as (f, identity):
            if creating:
                plan["id"] = identity
                with self.db:
                    self.db.execute("UPDATE writes SET stage='writing',plan=? WHERE request=?",
                                    (self.box.seal(["write", request], plan), request))
                write_checked(f, b"", v.body, hook)
            elif plan["id"] != identity or f.read() != v.body:
                self._halt(request, "writing")
            else:
                os.fsync(f.fileno())
            with self.db:
                self._insert(v, "sent")
                self._bind(v, identity)
                self.db.execute("UPDATE writes SET stage='done',plan=? WHERE request=?",
                                (self.box.seal(["write", request], {}), request))
        return v.ref

    def confirm_sent(self, v):
        self.live(v.fid)
        if self.graph().nodes.get(v.ref) != v or not v.visible:
            raise Stop("not_verified")
        with self.db:
            self.db.execute("UPDATE versions SET cloud='sent' WHERE ref=?", (v.ref,))
            self.db.execute("DELETE FROM outbox WHERE ref=?", (v.ref,))

    def outbound(self, ref):
        row = self.one("SELECT reservation FROM outbox WHERE ref=?", ref)
        return None if row is None else self.box.open(["outbox", ref], row[0])

    def reserve_upload(self, ref, slot, empty):
        packet = self.box.seal(["outbox", ref], [slot, empty])
        with self.db:
            self.db.execute("INSERT INTO outbox VALUES(?,?) ON CONFLICT(ref) DO UPDATE "
                            "SET reservation=excluded.reservation", (ref, packet))
            self.db.execute("UPDATE versions SET cloud='unconfirmed' WHERE ref=?", (ref,))

    def drop_reservation(self, ref):
        with self.db:
            self.db.execute("DELETE FROM outbox WHERE ref=?", (ref,))
            self.db.execute("UPDATE versions SET cloud='excluded' WHERE ref=?", (ref,))

    def status(self, fid):
        name, stored, _ = self.binding(fid)
        g = self.graph()
        if self.one(f"SELECT request FROM writes WHERE fid=? AND {OPEN}", fid):
            return "unverifiable", None
        if self.one("SELECT ref FROM announced WHERE fid=?", fid):
            return "unverifiable", None
        if self.one("SELECT id FROM candidates WHERE fid=?", fid):
            return "unverifiable", None
        if len(g.current(fid)) > 1:
            return "conflict", None
        try:
            with guarded(self.root, name, readonly=True) as (f, identity):
                if stored != identity:
                    return "unverifiable", None
                ref = next(iter(g.current(fid)))
                if f.read() == g.nodes[ref].body:
                    return "matched", ref
                return "unrecorded", None
        except (OSError, Stop):
            return "unverifiable", None

    def announce(self, fid, ref):
        self.live(fid)
        with self.db:
            self.db.execute("INSERT OR IGNORE INTO announced VALUES(?,?)", (fid, ref))

    def _check_base(self, g, ref, *, applying=None):
        base = g.nodes[ref]
        if self.one("SELECT id FROM candidates WHERE fid=?", base.fid):
            raise Stop("unknown_identity")
        if self.one("SELECT ref FROM announced WHERE fid=? AND ref IS NOT ?", base.fid, applying):
            raise Stop("stale_ref")
        parents = g.base(ref)
        name, identity, disk_ref = self.binding(base.fid)
        if disk_ref not in parents or name != base.name:
            raise Stop("stale_ref")
        return parents, identity

    @staticmethod
    def _append(v, payload):
        if not payload:
            raise Stop("invalid_argument")
        if (not v.name.lower().endswith((".md", ".txt")) or b"\0" in v.body + payload):
            raise Stop("unsupported_text")
        try:
            v.body.decode("utf-8-sig")
            payload.decode("utf-8")
        except UnicodeDecodeError:
            raise Stop("unsupported_text") from None
        newline = b"\r\n" if b"\r\n" in v.body else b"\n"
        separator = b"" if not v.body or v.body.endswith(b"\n") else newline
        after = v.body + separator + payload
        if any(scan(data, v.name) != "ok" for data in (v.body, after)):
            raise Stop("content_withheld")
        return after

    def preview(self, base, payload):
        g = self.graph()
        if base not in g.nodes:
            raise Stop("unavailable")
        v = g.nodes[base]
        parents, identity = self._check_base(g, base)
        after = self._append(v, payload)
        with guarded(self.root, v.name, readonly=True) as (f, file_id):
            if file_id != identity or f.read() != v.body:
                raise Stop("stale_ref")
        token = uuid.uuid4().hex
        self.previews[token] = (base, parents, v.name, identity, payload, after, self.scope)
        return token

    def write(self, request, base, payload, *, restore=None, received=None, confirm=None, hook=noop):
        """Append, restore a known version, or apply an incoming successor."""
        args = [base, b64(payload), restore, received.pack() if received else None, confirm]
        prior = self.one("SELECT * FROM writes WHERE request=?", request)
        g = self.graph()
        if prior:
            self.live(prior["fid"])
            stage = prior["stage"]
            if stage == "cancelled":
                raise Stop("unavailable")
            plan = self.box.open(["write", request], prior["plan"])
            if base not in g.nodes or not g.nodes[base].visible:
                raise Stop("content_withheld")
            if stage == "done" and not g.nodes[prior["planned"]].visible:
                raise Stop("content_withheld")
            if stage == "done":
                if plan.get("input_digest") != hashlib.sha256(encode(args)).hexdigest():
                    raise Stop("request_id_reused")
                return prior["planned"]
            if plan["input"] != args:
                raise Stop("request_id_reused")
            if stage == "blocked":
                raise Stop("blocked")
            return self._resume(request, plan, stage, hook)

        if base not in g.nodes:
            raise Stop("unavailable")
        v = g.nodes[base]
        parents, identity = self._check_base(g, base, applying=received.ref if received else None)
        if received is not None:
            if (received.parents != parents or received.fid != v.fid or
                    received.name != v.name or received.action == "deleted" or
                    received.ref in g.nodes or not received.visible):
                raise Stop("conflict")
            proposed = received
        else:
            if restore is not None:
                old = g.nodes[restore]
                if old.fid != v.fid or not old.visible:
                    raise Stop("content_withheld")
                after = old.body
            else:
                after = self._append(v, payload)
            proposed = Version(uuid.uuid4().hex, v.fid, after, parents, v.name, self.actor,
                               "restored" if restore else "appended")
        if any(scan(data, v.name) != "ok" for data in (v.body, proposed.body)):
            raise Stop("content_withheld")
        if confirm is not None:
            expected = (base, parents, v.name, identity, payload, proposed.body, self.scope)
            if restore or received or self.previews.pop(confirm, None) != expected:
                raise Stop("confirmation_required")
        with guarded(self.root, v.name, readonly=True) as (f, file_id):
            if identity != file_id or f.read() != v.body:
                raise Stop("stale_ref")
        plan = {"input": args, "id": identity, "before": b64(v.body), "next": proposed.pack(),
                "scope": self.scope}
        with self.db:
            self.db.execute("INSERT INTO writes VALUES(?,?,?,'prepared',?)",
                            (request, v.fid, proposed.ref, self.box.seal(["write", request], plan)))
        hook("prepared")
        return self._resume(request, plan, "prepared", hook)

    def _resume(self, request, plan, stage, hook):
        v = Version.unpack(plan["next"])
        self.live(v.fid)
        before = un64(plan["before"])
        g = self.graph()
        base = plan["input"][0]
        if scan(v.body, v.name) != "ok" or not g.nodes[base].visible:
            raise Stop("content_withheld")
        if stage == "prepared" and plan["input"][4] and plan["scope"] != self.scope:
            self._halt(request, stage)
        try:
            parents, expected = self._check_base(g, base, applying=v.ref if plan["input"][3] else None)
            if v.parents != parents or expected != plan["id"]:
                raise Stop("stale_ref")
        except Stop:
            self._halt(request, stage)
        try:
            with guarded(self.root, v.name) as (f, identity):
                actual = f.read()
                if (identity != expected or
                        actual != (before if stage == "prepared" else v.body)):
                    self._halt(request, stage)
                if stage == "prepared":
                    hook("locked")
                    with self.db:
                        self.db.execute("UPDATE writes SET stage='writing' WHERE request=?",
                                        (request,))
                    hook("writing")
                    write_checked(f, before, v.body, hook)
                else:
                    # Never replay uncertain writes. We only accept an already complete result.
                    os.fsync(f.fileno())
                with self.db:
                    self._insert(v, "sent" if plan["input"][3] else "pending")
                    self._bind(v, identity)
                    self.db.execute("DELETE FROM announced WHERE fid=? AND ref=?", (v.fid, v.ref))
                    hook("db_in_progress")
                    receipt = {"input_digest": hashlib.sha256(encode(plan["input"])).hexdigest()}
                    self.db.execute("UPDATE writes SET stage='done',plan=? WHERE request=?",
                                    (self.box.seal(["write", request], receipt), request))
                hook("done")
                return v.ref
        except FileNotFoundError:
            self._halt(request, stage)

    def _halt(self, request, stage):
        with self.db:
            if stage == "prepared":
                self.db.execute("UPDATE writes SET stage='cancelled',plan=NULL WHERE request=?",
                                (request,))
                raise_after_commit = "stale_ref"
            else:
                self.db.execute("UPDATE writes SET stage='blocked' WHERE request=?", (request,))
                raise_after_commit = "blocked"
        raise Stop(raise_after_commit)

    def isolate(self, fid, hook=noop):
        """First close all access, then durably protect local-only bytes. No deletion here."""
        row = self.one("SELECT state,binding FROM files WHERE fid=?", fid)
        if row is None or row["state"] not in ("live", "stopped"):
            raise Stop("unavailable")
        name, _, _ = self.box.open(["bind", fid], row["binding"])
        self.previews.clear()
        with self.db:
            self.db.execute("UPDATE files SET state='stopped' WHERE fid=?", (fid,))
        hook("stopped")
        with guarded(self.root, name, readonly=True) as (f, _):
            private = {
                "disk": b64(f.read()),
                "candidates": [b64(r[0]) for r in self.db.execute(
                    "SELECT packet FROM candidates WHERE fid=? ORDER BY id", (fid,))],
                "versions": [b64(r[0]) for r in self.db.execute(
                    "SELECT packet FROM versions WHERE fid=? AND cloud!='sent'", (fid,))],
                "plans": [b64(r[0]) for r in self.db.execute(
                    f"SELECT plan FROM writes WHERE fid=? AND {OPEN}", (fid,))],
            }
            packet = self.box.seal(["quarantine", fid], private)
            with self.db:
                self.db.execute("INSERT OR IGNORE INTO quarantines VALUES(?,?)", (fid, packet))
                hook("quarantine_write")
            saved = self.one("SELECT packet FROM quarantines WHERE fid=?", fid)[0]
            if self.box.open(["quarantine", fid], saved) != private:
                raise Stop("verify_failed")
            with self.db:
                self.db.execute("UPDATE files SET state='isolated' WHERE fid=?", (fid,))
