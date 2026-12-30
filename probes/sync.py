"""Small executable publication protocol. No credentials, network retries or real bucket."""
from __future__ import annotations

import copy
import re
import uuid
from dataclasses import dataclass

from model import Box, Graph, Stop, Version, scan
from objects import Changed, Missing


@dataclass(frozen=True)
class View:
    generation: int | str
    data: dict


@dataclass(frozen=True)
class Ticket:
    version: Version
    slot: str
    empty: int
    snapshot: View


def check_id(value):
    if not re.fullmatch("[A-Za-z0-9_-]{1,96}", value):
        raise Stop("invalid_id")
    return value


def eligible(v):
    if not v.visible or scan(v.body, v.name) != "ok":
        raise Stop("content_withheld")
    check_id(v.fid)
    check_id(v.ref)


class CatalogPeer:
    """Rules shared by the object-store and Git publication protocols."""

    @staticmethod
    def initial():
        return {"schema": 1, "seq": 1, "devices": ["A", "B"], "files": {}, "purges": {}}

    @staticmethod
    def _entry(view, v):
        eligible(v)
        if v.fid in view.data["purges"]:
            raise Stop("purged")
        for fid, entries in view.data["files"].items():
            if v.ref in entries and fid != v.fid:
                raise Stop("id_collision")
        return view.data["files"].get(v.fid, {}).get(v.ref)

    def receive(self, fid):
        view = self.read()
        if fid in view.data["purges"]:
            raise Stop("purged")
        entries = view.data["files"].get(fid, {})
        waiting, graph = dict(entries), Graph()
        while waiting:
            ready = [r for r, e in waiting.items() if set(e["parents"]).issubset(graph.nodes)]
            if not ready:
                raise Stop("missing_or_cyclic_parent")
            for ref in ready:
                graph.add(self.fetch(fid, ref, waiting.pop(ref)))
        current = self.read()
        if current.generation != view.generation:
            raise Changed()
        return graph

    def _record_receipt(self, view, root, local: Version):
        entry = self._entry(view, local)
        if entry is None or self.fetch(local.fid, local.ref, entry) != local:
            raise Stop("not_verified")
        received = root["files"][local.fid][local.ref]["received"]
        if self.actor in received:
            return False
        received.append(self.actor)
        return True

    def acknowledge(self, local: Version):
        view = self.read()
        root = copy.deepcopy(view.data)
        if self._record_receipt(view, root, local):
            self._commit(view, root)

    def purge(self, fid, confirmed):
        root = copy.deepcopy(confirmed.data)
        if fid not in root["files"]:
            raise Stop("no_target")
        del root["files"][fid]
        root["purges"][fid] = {"id": uuid.uuid4().hex, "pending": list(root["devices"])}
        return self._commit(confirmed, root)

    def confirm_erased(self, fid, *, isolated, local_clean):
        if isolated or not local_clean:
            raise Stop("incomplete")
        view = self.read()
        root = copy.deepcopy(view.data)
        root["purges"][fid]["pending"].remove(self.actor)
        return self._commit(view, root)


class Peer(CatalogPeer):
    def __init__(self, objects, key, actor, vault="trial"):
        self.store, self.actor = objects, actor
        self.box = Box(key, check_id(vault))
        self.head = vault + "/head"
        self.last = None

    def init(self):
        root = self.initial()
        return self.store.put(self.head, self.box.seal(["head"], root), 0)

    def read(self):
        generation, raw = self.store.read(self.head)
        root = self.box.open(["head"], raw)
        if root["schema"] != 1 or self.actor not in root["devices"]:
            raise Stop("unsupported_or_detached")
        if self.last is not None:
            seq, prior = self.last
            if root["seq"] < seq or (root["seq"] == seq and raw != prior):
                raise Stop("rollback")
        self.last = root["seq"], raw
        return View(generation, root)

    def _commit(self, view, root):
        root["seq"] = view.data["seq"] + 1
        raw = self.box.seal(["head"], root)
        updated = self.store.put(self.head, raw, view.generation)
        self.last = root["seq"], raw
        return updated

    def prefix(self, fid):
        return self.box.vault + "/data/" + check_id(fid) + "/"

    def reserve(self, v):
        if self._entry(self.read(), v):
            raise Stop("already_published")
        slot = self.prefix(v.fid) + uuid.uuid4().hex
        empty = self.store.put(slot, b"", 0)
        # Required AFTER creating the placeholder: a concurrent purge may already have swept.
        snapshot = self.read()
        try:
            if self._entry(snapshot, v):
                raise Stop("already_published")
        except Stop:
            try:
                self.store.delete(slot, empty)
            except (Missing, Changed):
                pass
            raise
        return Ticket(v, slot, empty, snapshot)

    def upload(self, t):
        v = t.version
        eligible(v)
        context = ["body", v.fid, v.ref, t.slot]
        raw = self.box.seal(context, v.pack())
        try:
            gen = self.store.put(t.slot, raw, t.empty)
        except (Changed, TimeoutError):
            # A lost response may already have stored the payload.
            gen, _ = self.store.read(t.slot)
            if gen == t.empty:
                raise
        # Verification is mandatory in _add immediately before building a publishable entry.
        return gen

    def _add(self, root, t, generation):
        v = t.version
        existing = self._entry(View(0, root), v)
        if existing:
            if self.fetch(v.fid, v.ref, existing) != v:
                raise Stop("id_collision")
            return False
        entries = root["files"].setdefault(v.fid, {})
        if not set(v.parents).issubset(entries):
            raise Stop("missing_parent")
        if not t.slot.startswith(self.prefix(v.fid)) or generation == t.empty:
            raise Stop("bad_slot")
        entry = {"slot": t.slot, "generation": generation, "parents": list(v.parents),
                 "gap": v.gap, "received": []}
        if self.fetch(v.fid, v.ref, entry) != v:
            raise Stop("upload_mismatch")
        entries[v.ref] = entry
        return True

    def commit(self, t, generation, snapshot=None):
        view = snapshot or t.snapshot
        root = copy.deepcopy(view.data)
        if not self._add(root, t, generation):
            return view.generation
        return self._commit(view, root)

    def batch(self, versions):
        """Measure one head update over a fresh topologically ordered batch."""
        before = self.read()
        pending = []
        for v in versions:
            if self._entry(before, v):
                raise Stop("already_published")
            slot = self.prefix(v.fid) + uuid.uuid4().hex
            pending.append((v, slot, self.store.put(slot, b"", 0)))
        snapshot = self.read()
        root = copy.deepcopy(snapshot.data)
        for v, slot, empty in pending:
            if self._entry(snapshot, v):
                raise Changed()
            t = Ticket(v, slot, empty, snapshot)
            self._add(root, t, self.upload(t))
        return self._commit(snapshot, root)

    def send(self, v):
        view = self.read()
        existing = self._entry(view, v)
        if existing:
            if self.fetch(v.fid, v.ref, existing) != v:
                raise Stop("id_collision")
            return "sent"
        t = self.reserve(v)
        gen = self.upload(t)
        snapshot = t.snapshot
        for _ in range(4):
            try:
                self.commit(t, gen, snapshot)
                return "sent"
            except (Changed, TimeoutError):
                snapshot = self.read()
        return "unconfirmed"

    def send_durable(self, local, ref, hook=lambda _: None):
        """Restartable single-version transfer. The local writer serializes this operation."""
        original, v = local.sendable(ref)
        view = self.read()
        if self._entry(view, v):
            if self.fetch(v.fid, ref, view.data["files"][v.fid][ref]) != v:
                raise Stop("id_collision")
            local.confirm_sent(original)
            return
        if not set(v.parents).issubset(view.data["files"].get(v.fid, {})):
            raise Stop("missing_parent")
        reservation = local.outbound(ref)
        if reservation is None:
            slot, empty = self.prefix(v.fid) + uuid.uuid4().hex, None
            local.reserve_upload(ref, slot, empty)
        else:
            slot, empty = reservation
        if empty is None:
            try:
                empty = self.store.put(slot, b"", 0)
                hook("placeholder")
            except Changed:
                empty, raw = self.store.read(slot)
                if raw:
                    raise Stop("unknown_reservation")
            local.reserve_upload(ref, slot, empty)
        snapshot = self.read()
        self._entry(snapshot, v)
        ticket = Ticket(v, slot, empty, snapshot)
        generation, _ = self.store.read(slot)
        if generation == empty:
            if local.sendable(ref) != (original, v):
                raise Stop("changed")
            generation = self.upload(ticket)
            hook("uploaded")
        if local.sendable(ref) != (original, v):
            raise Stop("changed")
        self.commit(ticket, generation)
        hook("published")
        local.confirm_sent(original)

    def cancel_pending(self, local, ref):
        """Retire a staged upload only after ruling out a late publish on an older head."""
        reservation = local.outbound(ref)
        if reservation is None:
            return
        slot, _ = reservation
        v = local.graph().nodes[ref]
        if not slot.startswith(self.prefix(v.fid)):
            raise Stop("bad_slot")
        view = self.read()
        entry = view.data["files"].get(v.fid, {}).get(ref)
        if entry:
            raise Stop("already_published")
        # Change the precondition of any still-in-flight publication before cleaning up.
        self._commit(view, copy.deepcopy(view.data))
        try:
            gen, _ = self.store.read(slot)
            self.store.delete(slot, gen)
        except Missing:
            if self.store.list(slot):
                raise Changed()
        local.drop_reservation(ref)

    def fetch(self, fid, ref, entry):
        slot = entry["slot"]
        if not slot.startswith(self.prefix(fid)):
            raise Stop("bad_slot")
        generation, content = self.store.read(slot)
        if generation != entry["generation"]:
            raise Stop("wrong_generation")
        v = Version.unpack(self.box.open(["body", fid, ref, slot], content))
        if (v.ref, v.fid, list(v.parents), v.gap) != (ref, fid, entry["parents"], entry["gap"]):
            raise Stop("inconsistent_manifest")
        eligible(v)
        return v

    def sweep(self, fid):
        if fid not in self.read().data["purges"]:
            raise Stop("not_purged")
        for name, gen in self.store.list(self.prefix(fid)):
            try:
                self.store.delete(name, gen)
            except (Changed, Missing):
                pass
        # Empty live namespace is necessary but does not prove erasure.
        return not self.store.list(self.prefix(fid))

    def complete(self, fid, *, retained_versions_cleared=False):
        purge = self.read().data["purges"][fid]
        return (not purge["pending"] and retained_versions_cleared
                and not self.store.list(self.prefix(fid)))
