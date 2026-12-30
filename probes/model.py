"""Executable rules, with synthetic inputs only. Not the public CLI."""
from __future__ import annotations

import base64
import json
import os
from dataclasses import asdict, dataclass, replace
from typing import Iterable

from cryptography.hazmat.primitives.ciphers.aead import AESGCM


class Stop(Exception):
    """Only stable error codes cross the boundary of the probes."""


def encode(value) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def b64(value: bytes) -> str:
    return base64.b64encode(value).decode("ascii")


def un64(value: str) -> bytes:
    return base64.b64decode(value, validate=True)


class Box:
    def __init__(self, key: bytes, vault="test-vault"):
        self.aead = AESGCM(key)
        self.vault = vault

    def seal(self, context: list, value) -> bytes:
        nonce = os.urandom(12)
        aad = encode([1, self.vault, *context])
        return nonce + self.aead.encrypt(nonce, encode(value), aad)

    def open(self, context: list, data: bytes):
        aad = encode([1, self.vault, *context])
        return json.loads(self.aead.decrypt(data[:12], data[12:], aad))


# A deterministic stub so the tests exercise policy, not a particular detector.
def scan(body: bytes, name: str) -> str:
    return "held" if b"TEST_WITHHOLD" in body + name.encode() else "ok"


@dataclass(frozen=True)
class Version:
    ref: str
    fid: str
    body: bytes
    parents: tuple[str, ...] = ()
    name: str = "memo.md"
    actor: str = "A"
    action: str = "modified"
    recorded: int = 0
    saved: int | None = None
    gap: bool = False
    policy: str = "ok"

    @property
    def visible(self):
        return self.policy == "ok"

    @property
    def clock(self):
        return (self.recorded if self.saved is None else self.saved, self.ref)

    @property
    def outcome(self):
        return (self.name, self.action == "deleted", self.body) if self.visible else (self.ref,)

    def pack(self):
        return {**asdict(self), "body": b64(self.body), "parents": list(self.parents)}

    @classmethod
    def unpack(cls, row):
        return cls(**{**row, "body": un64(row["body"]), "parents": tuple(row["parents"])})


class Graph:
    def __init__(self, versions: Iterable[Version] = ()):
        self.nodes: dict[str, Version] = {}
        self.children: dict[str, set[str]] = {}
        for v in versions:
            self.add(v)

    def add(self, v: Version):
        if v.ref in self.nodes:
            if self.nodes[v.ref] != v:
                raise Stop("id_collision")
            return
        if len(v.parents) != len(set(v.parents)) or v.ref in v.parents:
            raise Stop("bad_parent")
        for p in v.parents:
            if p not in self.nodes or self.nodes[p].fid != v.fid:
                raise Stop("missing_or_foreign_parent")
        self.nodes[v.ref] = v
        self.children[v.ref] = set()
        for p in v.parents:
            self.children[p].add(v.ref)

    def heads(self, fid: str) -> tuple[str, ...]:
        # Calculate ancestry before filtering withheld, pruned or pending versions.
        return tuple(sorted(r for r, v in self.nodes.items()
                            if v.fid == fid and not self.children[r]))

    def current(self, fid: str) -> dict[str, tuple[str, ...]]:
        groups = {}
        for r in self.heads(fid):
            v = self.nodes[r]
            groups.setdefault(v.outcome, []).append(r)
        return {group[0]: tuple(group) for group in groups.values()}

    def base(self, ref: str) -> tuple[str, ...]:
        v = self.nodes[ref]
        groups = self.current(v.fid)
        if not v.visible:
            raise Stop("content_withheld")
        if len(groups) != 1:
            raise Stop("conflict")
        if ref not in groups or v.action == "deleted":
            raise Stop("stale_ref")
        return groups[ref]

    def publish(self, ref: str, shareable: set[str]) -> Version:
        """Bridge a private parent without exporting its ID, body or diff."""
        v = self.nodes[ref]
        if not v.visible or ref not in shareable:
            raise Stop("content_withheld")
        todo, seen, parents = list(v.parents), set(), set()
        gap = v.gap
        while todo:
            p = todo.pop()
            if p in seen:
                continue
            seen.add(p)
            if self.nodes[p].visible and p in shareable:
                parents.add(p)
            else:
                gap = True
                todo.extend(self.nodes[p].parents)
        return replace(v, parents=tuple(sorted(parents)), gap=gap)

    def rows(self, words: tuple[str, ...], history=True, deleted=False):
        """Groups by matching lines on direct, uninterrupted edges."""
        current, seen = {}, set()
        for r in sorted(self.nodes):
            v = self.nodes[r]
            if self.children[r]:
                continue
            if v.action == "deleted":
                if deleted and v.visible and not v.gap:
                    current.setdefault(v.fid, set()).update(v.parents)
            elif (v.fid, v.outcome) not in seen:
                current.setdefault(v.fid, set()).add(r)
                seen.add((v.fid, v.outcome))
        groups, last = [], {}
        for r, v in self.nodes.items():
            if (not v.visible or v.action == "deleted" or v.fid not in current or
                    (not history and r not in current[v.fid])):
                continue
            lines = [] if v.name.lower().endswith((".jpg", ".png", ".pdf")) else v.body.decode().splitlines()
            if not all(w in v.name or any(w in line for line in lines) for w in words):
                continue
            hits = (v.name if any(w in v.name for w in words) else None,
                    tuple(line for line in lines if any(w in line for w in words)))
            p = v.parents[0] if len(v.parents) == 1 and not v.gap else None
            if history and p in last and len(self.children[p]) == 1 and last[p][0] == hits:
                group = last[p][1]
            else:
                group = []
                groups.append(group)
            group.append(r)
            last[r] = hits, group
        return sorted(groups, key=lambda g: self.nodes[g[-1]].clock, reverse=True)


class Reader:
    """Read-model probe. Cursor data is kept in memory, separately from immutable bytes."""
    def __init__(self, graph: Graph):
        self.graph = graph
        self.cursors = {}

    def page(self, start, end, size, cursor=None):
        key = (start, end, size)
        if cursor is None:
            ordered = sorted((v for v in self.graph.nodes.values() if v.visible and
                              start <= v.clock[0] < end), key=lambda v: v.clock, reverse=True)
            ids = tuple(v.ref for v in ordered)
        else:
            if cursor not in self.cursors or self.cursors[cursor][0] != key:
                raise Stop("invalid_cursor")
            ids = self.cursors[cursor][1]
        if any(r not in self.graph.nodes or not self.graph.nodes[r].visible for r in ids):
            raise Stop("invalid_cursor")
        token = None
        if len(ids) > size:
            token = os.urandom(16).hex()
            self.cursors[token] = key, ids[size:]
        return list(reversed(ids[:size])), token

    def apply_policy(self, ref, policy):
        g = self.graph
        g.nodes[ref] = replace(g.nodes[ref], policy=policy)
        self.cursors.clear()

    def search(self, *words):
        states = {v.policy for v in self.graph.nodes.values()}
        reasons = {"held": "content_withheld", "pending": "scan_pending", "pruned": "history_pruned"}
        exclusions = sorted(reasons[s] for s in states if s in reasons)
        issues = ["unreadable"] if "failed" in states else []
        return {"coverage": {"exclusions": exclusions, "issues": issues},
                "items": self.graph.rows(words), "exit": 8 if issues else 0}

    def show(self, ref, compare=None):
        rows = [self.graph.nodes[k] for k in (ref, compare) if k is not None]
        if any(not v.visible for v in rows):
            raise Stop("content_withheld")
        return [v.body for v in rows]


def prune_candidate(*, now, superseded, binary=False, protected=False):
    if superseded is None or protected:
        return False
    return now - superseded >= (30 if binary else 180) * 86400
