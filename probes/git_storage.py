"""Git CLI transport for encrypted Vault snapshots. No working tree or GitHub API."""
from __future__ import annotations

import copy
import os
import re
import shutil
import subprocess
import uuid
from collections import defaultdict
from io import BytesIO
from pathlib import Path

from model import Box, Stop, Version
from objects import Changed
from sync import CatalogPeer, View, check_id, eligible

BRANCH = "refs/heads/kakikake-v1"
VERIFIED = "refs/kakikake/verified"
OID = re.compile(r"[0-9a-f]{40}")
SLOT = re.compile(r"[0-9a-f]{32}")
MAX_BLOB = 100_000_000
MAX_PUSH = 2_000_000_000


def github_url(url: str) -> str:
    """Allow canonical GitHub repository URLs, never shell commands or credentials."""
    match = re.fullmatch(
        r"(https://github\.com/|git@github\.com:|ssh://git@github\.com/)"
        r"([A-Za-z0-9][A-Za-z0-9-]{0,38})/([A-Za-z0-9_.-]+)", url
    )
    if not match:
        raise Stop("invalid_github_url")
    prefix, owner, repo = match.groups()
    repo = repo.removesuffix(".git")
    if not repo.strip(".") or len(repo) > 100:
        raise Stop("invalid_github_url")
    return f"{prefix}{owner}/{repo}.git"


def oid(value):
    if not OID.fullmatch(value):
        raise Stop("bad_git_object")
    return value


class GitBranch:
    """One private, serialized bare cache. A Path remote is only for local tests."""
    def __init__(self, cache: Path, remote: Path | str):
        self.git = shutil.which("git")
        if not self.git:
            raise Stop("git_unavailable")
        self.directory = cache.absolute()
        self.directory.mkdir(exist_ok=True)
        self.repo = self.directory / "objects.git"
        self.empty = self.directory / "empty"
        self.empty.mkdir(exist_ok=True)
        self.local = isinstance(remote, Path)
        self.url = str(remote.resolve(strict=True)) if self.local else github_url(remote)
        self.env = {k: v for k, v in os.environ.items()
                    if not k.upper().startswith(("GIT_", "GCM_"))}
        protocol = "file" if self.local else ("https" if self.url.startswith("https:") else "ssh")
        self.env.update(
            GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0",
            GIT_ALLOW_PROTOCOL=protocol, GIT_NO_REPLACE_OBJECTS="1", GCM_INTERACTIVE="Never",
            GIT_SSH_COMMAND="ssh -o BatchMode=yes -o StrictHostKeyChecking=yes",
            GIT_AUTHOR_NAME="Kakikake", GIT_COMMITTER_NAME="Kakikake",
            GIT_AUTHOR_EMAIL="sync@kakikake.invalid", GIT_COMMITTER_EMAIL="sync@kakikake.invalid",
            LC_ALL="C",
        )
        if not self.repo.exists():
            self.run("init", "--bare", "--quiet", "--object-format=sha1",
                     f"--template={self.empty}", str(self.repo), init=True)
        if self.run("rev-parse", "--is-bare-repository") != b"true\n":
            raise Stop("invalid_cache")

    def run(self, *args, data=b"", init=False, allowed=(0,)):
        command = [self.git, "-c", f"core.hooksPath={self.empty}", "-c", "gc.auto=0",
                   "-c", "fetch.fsckObjects=true", "-c", "push.followTags=false"]
        if not self.local and self.url.startswith("https:"):
            command += ["-c", "credential.helper=manager", "-c", "http.followRedirects=false"]
        if not init:
            command += [f"--git-dir={self.repo}"]
        try:
            result = subprocess.run([*command, *args], cwd=self.directory, env=self.env, input=data,
                                    capture_output=True, shell=False, timeout=60,
                                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        except (OSError, subprocess.TimeoutExpired):
            raise Stop("git_unavailable") from None
        if result.returncode not in allowed:
            # Git diagnostics may contain remote input, paths or authentication information.
            raise Stop("git_failed")
        return result.stdout

    def tip(self):
        out = self.run("ls-remote", "--refs", "--exit-code", self.url, BRANCH, allowed=(0, 2))
        if not out:
            return None
        value, ref = out.decode("ascii").strip().split("\t")
        if ref != BRANCH:
            raise Stop("unexpected_ref")
        return oid(value)

    def known(self):
        out = self.run("rev-parse", "--verify", "--quiet", VERIFIED, allowed=(0, 1))
        return oid(out.strip().decode("ascii")) if out else None

    def fetch(self):
        self.run("fetch", "--depth=1", "--no-tags", "--no-recurse-submodules",
                 "--no-auto-maintenance", self.url, BRANCH)
        return oid(self.run("rev-parse", "--verify", "FETCH_HEAD^{commit}").strip().decode("ascii"))

    def pin(self, value, expected):
        self.run("update-ref", VERIFIED, oid(value), oid(expected) if expected else "0" * 40)

    def put_blob(self, data):
        if len(data) >= MAX_BLOB:
            raise Stop("blob_too_large")
        raw = self.run("hash-object", "-w", "--no-filters", "--stdin", data=data)
        return oid(raw.strip().decode("ascii"))

    def blob(self, value):
        return self.run("cat-file", "blob", oid(value))

    def put_blobs(self, payloads):
        if len(payloads) == 1:
            return [self.put_blob(payloads[0])]
        stream = BytesIO()
        for mark, data in enumerate(payloads, 1):
            if len(data) >= MAX_BLOB:
                raise Stop("blob_too_large")
            stream.write(f"blob\nmark :{mark}\ndata {len(data)}\n".encode("ascii"))
            stream.write(data)
            stream.write(f"\nget-mark :{mark}\n".encode("ascii"))
        stream.write(b"done\n")
        # Blob records only. No refs, commits, filenames or plaintext enter this stream.
        raw = self.run("fast-import", "--quiet", "--done", data=stream.getvalue())
        values = [oid(row.decode("ascii")) for row in raw.splitlines()]
        if len(values) != len(payloads):
            raise Stop("git_failed")
        return values

    def verify_blobs(self, values, payloads):
        query = b"".join(oid(v).encode("ascii") + b"\n" for v in values)
        stream = BytesIO(self.run("cat-file", "--batch", data=query))
        for value, raw in zip(values, payloads, strict=True):
            header = f"{value} blob {len(raw)}\n".encode("ascii")
            if (stream.readline() != header or stream.read(len(raw)) != raw or
                    stream.read(1) != b"\n"):
                raise Stop("upload_mismatch")
        if stream.read():
            raise Stop("upload_mismatch")

    def trees(self, groups):
        stream = BytesIO()
        for entries in groups:
            for name, (kind, value) in sorted(entries.items()):
                stream.write(f"{kind} {oid(value)}\t{name}\0".encode("ascii"))
            stream.write(b"\0")
        raw = self.run("mktree", "--batch", "-z", data=stream.getvalue())
        ids = [oid(s.decode("ascii")) for s in raw.replace(b"\0", b"\n").splitlines()]
        if len(ids) != len(groups):
            raise Stop("git_failed")
        return ids

    def snapshot(self, commit):
        rows = self.run("ls-tree", "-rz", "--full-tree", oid(commit))
        result = {}
        for row in rows.split(b"\0"):
            if not row:
                continue
            meta, name = row.decode("ascii").split("\t", 1)
            mode, kind, value = meta.split()
            if mode != "100644" or kind != "blob" or name in result:
                raise Stop("invalid_snapshot")
            result[name] = oid(value)
        return result

    def commit(self, head, blobs, parent):
        # Only the encrypted catalog and randomly named encrypted payloads are reachable.
        grouped = defaultdict(dict)
        for slot, value in blobs.items():
            if not SLOT.fullmatch(slot):
                raise Stop("bad_slot")
            grouped[slot[:2]][slot[2:]] = ("100644 blob", value)
        entries = {"head": ("100644 blob", self.put_blob(head))}
        if grouped:
            trees = self.trees(list(grouped.values()))
            for prefix, value in zip(grouped, trees, strict=True):
                entries[prefix] = ("040000 tree", value)
        args = ["commit-tree", self.trees([entries])[0]]
        if parent is not None:
            args.extend(["-p", oid(parent)])
        raw = self.run(*args, data=b"Kakikake sync\n")
        return oid(raw.strip().decode("ascii"))

    def parents(self, value):
        header = self.run("cat-file", "commit", oid(value)).split(b"\n\n", 1)[0]
        return [oid(line[7:].decode("ascii")) for line in header.splitlines()
                if line.startswith(b"parent ")]

    def publish(self, value, expected):
        if self.parents(value) != ([] if expected is None else [oid(expected)]):
            raise Stop("not_fast_forward")
        # A normal fast-forward alone could accidentally re-create a removed branch.
        lease = f"--force-with-lease={BRANCH}:{expected or ''}"
        try:
            self.run("push", "--porcelain", "--no-follow-tags", lease,
                     self.url, f"{oid(value)}:{BRANCH}")
        except Stop:
            actual = self.tip()
            if actual == value:
                return
            if actual != expected:
                raise Changed() from None
            raise Stop("push_unconfirmed") from None


class GitPeer(CatalogPeer):
    """The transaction is one branch update. Git never handles the plaintext."""
    def __init__(self, branch: GitBranch, key: bytes, actor: str, vault="trial"):
        self.branch = branch
        self.actor = actor
        self.box = Box(key, check_id(vault))

    def init(self):
        if self.branch.known() is not None or self.branch.tip() is not None:
            raise Stop("already_initialized")
        initial = self.initial()
        initial["seq"] = 0
        return self._commit(View("", initial), initial.copy())

    @staticmethod
    def _blobs(root):
        blobs, refs = {}, set()
        for fid, items in root["files"].items():
            check_id(fid)
            if fid in root["purges"]:
                raise Stop("purged")
            for ref, entry in items.items():
                check_id(ref)
                if (ref in refs or not set(entry["parents"]).issubset(items)
                        or ref in entry["parents"]):
                    raise Stop("missing_or_cyclic_parent")
                refs.add(ref)
                if entry.get("pruned"):
                    if set(entry) != {"pruned", "parents"}:
                        raise Stop("invalid_snapshot")
                    continue
                slot = entry["slot"]
                if slot in blobs or not SLOT.fullmatch(slot):
                    raise Stop("invalid_snapshot")
                blobs[slot] = oid(entry["oid"])
        return blobs

    def _open(self, value):
        entries = self.branch.snapshot(value)
        if "head" not in entries:
            raise Stop("foreign_branch")
        root = self.box.open(["git-head", BRANCH], self.branch.blob(entries.pop("head")))
        if (root["schema"] != 1 or self.actor not in root["devices"] or
                not isinstance(root["seq"], int) or root["seq"] < 1):
            raise Stop("unsupported_or_detached")
        parent = [] if root["seq"] == 1 else [oid(root["parent"])]
        if self.branch.parents(value) != parent:
            raise Stop("wrong_parent")
        wanted = {s[:2] + "/" + s[2:]: v for s, v in self._blobs(root).items()}
        if entries != wanted:
            raise Stop("invalid_snapshot")
        return root

    @staticmethod
    def _progress(previous, current, pinned):
        # A depth-one fetch deliberately omits old commits. Never lose a known tombstone.
        if current["seq"] <= previous["seq"]:
            raise Stop("rollback")
        if current["seq"] == previous["seq"] + 1 and current["parent"] != pinned:
            raise Stop("wrong_parent")
        for fid, marker in previous["purges"].items():
            if current["purges"].get(fid, {}).get("id") != marker["id"]:
                raise Stop("rollback")
        for fid, items in previous["files"].items():
            if fid in current["purges"]:
                continue
            for ref, prior in items.items():
                entry = current["files"].get(fid, {}).get(ref, {})
                if entry.get("pruned") and entry["parents"] == prior["parents"]:
                    continue
                if prior.get("pruned"):
                    raise Stop("rollback")
                if any(entry.get(k) != prior[k] for k in ("oid", "slot", "parents", "gap")):
                    raise Stop("rollback")

    def read(self):
        known = self.branch.known()
        value = self.branch.fetch()
        root = self._open(value)
        if value != known:
            if known:
                self._progress(self._open(known), root, known)
            self.branch.pin(value, known)
        return View(value, root)

    def fetch(self, fid, ref, entry):
        if entry.get("pruned"):
            return Version(ref, fid, b"", tuple(entry["parents"]), name="", actor="",
                           gap=True, policy="pruned")
        content = self.branch.blob(entry["oid"])
        context = ["git-body", fid, ref, entry["slot"]]
        v = Version.unpack(self.box.open(context, content))
        if (v.ref, v.fid, list(v.parents), v.gap) != (ref, fid, entry["parents"], entry["gap"]):
            raise Stop("inconsistent_manifest")
        eligible(v)
        return v

    @staticmethod
    def _entry(view, v):
        entry = CatalogPeer._entry(view, v)
        if entry and entry.get("pruned"):
            raise Stop("history_pruned")
        return entry

    def prune(self, confirmed, fid, ref, candidates):
        """Logical removal after the caller's retention, local safety and approval checks."""
        root = copy.deepcopy(confirmed.data)
        items = root["files"].get(fid, {})
        parents = {p for row in items.values() for p in row["parents"]}
        if (ref not in candidates or ref not in parents or len(set(items) - parents) != 1
                or items[ref].get("pruned")):
            raise Stop("protected")
        for other, entry in items.items():
            if other != ref and not entry.get("pruned"):
                self.fetch(fid, other, entry)
        items[ref] = {"pruned": True, "parents": items[ref]["parents"]}
        return self._commit(confirmed, root)

    def _commit(self, view, root, *, new_bytes=0, before_push=None):
        root["seq"] = view.data["seq"] + 1
        parent = view.generation or None
        root["parent"] = parent
        head = self.box.seal(["git-head", BRANCH], root)
        if len(head) + new_bytes >= MAX_PUSH:
            raise Stop("push_too_large")
        candidate = self.branch.commit(head, self._blobs(root), parent)
        if self._open(candidate) != root:
            raise Stop("invalid_snapshot")
        if before_push:
            before_push()
        self.branch.publish(candidate, parent)
        # If confirmation is lost, a fresh fetch on retry compares immutable version IDs.
        self.branch.pin(candidate, parent)
        return candidate

    def publish_batch(self, view, versions, *, receipts=(), before_push=None):
        root = copy.deepcopy(view.data)
        new_bytes, buffered = 0, 0
        pending, staged = [], {}
        updated = False
        for local in receipts:
            updated |= self._record_receipt(view, root, local)

        def flush():
            raw = [data for _, data in pending]
            values = self.branch.put_blobs(raw)
            self.branch.verify_blobs(values, raw)
            for (entry, _), value in zip(pending, values, strict=True):
                entry["oid"] = value
            pending.clear()

        for v in versions:
            if v.ref in staged:
                if staged[v.ref] != v:
                    raise Stop("id_collision")
                continue
            prior = self._entry(View(view.generation, root), v)
            if prior:
                if self.fetch(v.fid, v.ref, prior) != v:
                    raise Stop("id_collision")
                continue
            entries = root["files"].setdefault(v.fid, {})
            if not set(v.parents).issubset(entries):
                raise Stop("missing_parent")
            slot = uuid.uuid4().hex
            raw = self.box.seal(["git-body", v.fid, v.ref, slot], v.pack())
            entry = {"slot": slot, "parents": list(v.parents),
                     "gap": v.gap, "received": []}
            entries[v.ref] = entry
            staged[v.ref] = v
            if pending and buffered + len(raw) > 16 * 1024 * 1024:
                flush()
                buffered = 0
            pending.append((entry, raw))
            buffered += len(raw)
            new_bytes += len(raw)
        if pending:
            flush()
        elif not updated:
            return view.generation
        return self._commit(view, root, new_bytes=new_bytes, before_push=before_push)

    def send(self, v):
        for _ in range(3):
            view = self.read()
            try:
                self.publish_batch(view, [v])
                return "sent"
            except Changed:
                continue
        return "unconfirmed"

    def send_durable(self, local, ref):
        for _ in range(3):
            view = self.read()
            original, public = local.sendable(ref)

            def recheck():
                if local.sendable(ref) != (original, public):
                    raise Stop("changed")

            try:
                self.publish_batch(view, [public], before_push=recheck)
            except Changed:
                continue
            local.confirm_sent(original)
            return "sent"
        return "unconfirmed"

    def complete(self, fid, **_):
        # Prior commits contain encrypted payloads even after all devices acknowledge.
        return False
