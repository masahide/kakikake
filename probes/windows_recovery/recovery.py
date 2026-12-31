"""Windows only. --check does not build, launch, stop, or create any file."""
import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).absolute().parent))
from instrument import (REQUEST, STOPS, build, guarded, instrument, local_directory,
                        require, revision, sha, snapshot)

SEED = b"seed"
TAIL = b"tail-data"
MEMO = "memo.md"
UNCHANGED = object()
PENDING = {"prepared", "writing", "blocked"}
LOCKS = ("busy", "exclusive")
STAGING = ("stage", "saved")
PUBLISHED = ("published", "created")
ERRORS = {"io_error": 1, "request_id_reused": 6, "stale_ref": 6, "already_exists": 6}
RETRY = {"done": None, "cancelled": "stale_ref", "blocked": "io_error"}


@dataclass(frozen=True)
class Case:
    mode: str
    stage: str
    first: str
    outcome: str
    change: str = "none"
    hold: bool = False

    @property
    def name(self):
        return "-".join((self.mode, self.stage, self.first, self.change)) + ("-hold" if self.hold else "")

    @property
    def existing(self):
        return self.mode == "to"

    @property
    def planned(self):
        return SEED + b"\n" + TAIL if self.existing else TAIL

    @property
    def durable(self):
        if self.stage in ("prepared", *STAGING, *PUBLISHED):
            return "prepared"
        return "done" if self.stage == "done" else "writing"

    @property
    def stopped(self):
        if self.stage in ("prepared", *STAGING):
            return SEED if self.existing else None
        if self.stage in (*PUBLISHED, "writing"):
            return SEED if self.existing else b""
        if self.stage == "partial":
            return b"seed\ntail" if self.existing else b"tail"
        return self.planned

    @property
    def restart(self):
        if self.change == "edit":
            return b"edit" if self.stage == "prepared" else b"seed\ntail-edit"
        if self.change == "restore":
            return SEED
        if self.change == "delete":
            return None
        if self.change == "occupy" or (self.change in LOCKS and self.stopped is None):
            return b"other"
        if self.change in ("identical", "recreate"):
            return self.planned
        return self.stopped

    @property
    def resumable(self):
        return self.stage in ("prepared", "stage") and self.change == "none"

    @property
    def independent_save(self):
        return self.change == "edit" and self.outcome != "blocked"

    @property
    def held_replacement(self):
        return self.hold and self.change == "replace" and self.outcome != "blocked"


def cases():
    # Each existing probe boundary is tested through BOTH first recovery routes.
    for mode in ("new", "to"):
        for first in ("scan", "add"):
            for stage in STOPS:
                outcome = "blocked" if stage in ("writing", "partial") else "done"
                yield Case(mode, stage, first, outcome)
    yield Case("to", "prepared", "scan", "cancelled", "edit")
    # An identical editor replacement has no new revision. Only an explicit
    # hold should require a decision before that path can be used again.
    for hold in (False, True):
        yield Case("to", "prepared", "add", "cancelled", "replace", hold=hold)
        yield Case("to", "done", "scan", "done", "replace", hold=hold)
    for first in ("scan", "add"):
        yield Case("new", "prepared", first, "blocked", "occupy")
        yield Case("new", "prepared", first, "blocked", "identical")
    yield Case("to", "writing", "scan", "blocked", "edit")
    yield Case("to", "partial", "add", "blocked", "edit")
    yield Case("to", "flushed", "add", "blocked", "edit")
    yield Case("to", "flushed", "scan", "blocked", "restore")
    yield Case("to", "flushed", "scan", "blocked", "delete")
    yield Case("to", "flushed", "add", "blocked", "replace")
    yield Case("new", "db_in_progress", "scan", "blocked", "replace")
    yield Case("to", "done", "scan", "done", "edit")
    # The final name exists and has a durable identity, but Writing did not commit.
    yield Case("new", "created", "add", "blocked")
    yield Case("new", "created", "scan", "blocked")
    yield Case("new", "created", "scan", "blocked", "edit")
    yield Case("new", "created", "scan", "blocked", "identical")
    yield Case("new", "created", "add", "blocked", "replace")
    for lock in LOCKS:
        for first in ("scan", "add"):
            yield Case("new", "created", first, "blocked", lock)
            yield Case("new", "prepared", first, "blocked", lock)
            yield Case("to", "flushed", first, "done", lock)
    for when in ("immediate", "held"):
        for mode, stage in (("new", "created"), ("new", "writing"), ("new", "partial"),
                            ("to", "writing"), ("to", "partial")):
            yield Case(mode, stage, when, "blocked", "move")
    yield Case("new", "created", "locked", "blocked", "move")
    yield Case("to", "done", "candidate", "done", "move", hold=True)
    for mode in ("new", "to"):
        for stage, terminal in (("prepared", "cancelled"), ("partial", "blocked"),
                                ("flushed", "done"), ("done", "done")):
            yield Case(mode, stage, "scope", terminal, "exclude")
    for first in ("scan", "add"):
        yield Case("new", "stage", first, "done")
        yield Case("new", "saved", first, "blocked")
        yield Case("new", "published", first, "blocked")
        yield Case("new", "published", first, "blocked", "delete")
    for when in ("immediate", "held", "locked", "recent", "recreated"):
        yield Case("new", "published", when, "blocked", "move")
    for mode, stage in (("new", "published"), ("new", "flushed"), ("to", "partial"), ("to", "flushed")):
        yield Case(mode, stage, "scan", "blocked", "recreate")
    for stage, terminal in (("published", "blocked"), ("flushed", "done"), ("done", "done")):
        yield Case("new", stage, "scan", terminal, "recent")


def check_cases(matrix):
    require(len(matrix) == len({c.name for c in matrix}) == 98, "case matrix")
    for c in matrix:
        if c.change == "move":
            require(c.stopped is not None and (c.first == "candidate") == (c.outcome == "done"),
                    "rename expectation")
            continue
        if c.change == "exclude":
            require(c.outcome == {"prepared":"cancelled", "partial":"blocked",
                                  "flushed":"done", "done":"done"}[c.stage], "scope expectation")
            continue
        if c.durable == "prepared" and not c.existing:
            expected = "done" if c.restart is None and c.stage in ("stage", "prepared") else "blocked"
        elif c.durable == "prepared":
            expected = "done" if c.restart == (SEED if c.existing else None) and c.change != "replace" else "cancelled"
        elif c.durable == "writing":
            expected = "done" if c.restart == c.planned and c.change not in ("replace", "recreate") else "blocked"
        else:
            expected = "done"
        require(c.outcome == expected, "expected state " + c.name)
        if c.stage == "partial":
            before = SEED if c.existing else b""
            data = c.planned[len(before):]
            require(c.stopped == before + data[:len(data)//2] != c.planned, "partial bytes")
        if c.change == "replace":
            require(c.restart == c.stopped, "replacement must match original bytes")
    require({(c.mode, c.first, c.stage) for c in matrix if c.change == "none" and c.stage in STOPS}
            == {(m, f, s) for m in ("new", "to") for f in ("scan", "add") for s in STOPS},
            "base coverage")


@dataclass(frozen=True)
class Disk:
    data: bytes | None
    identity: tuple | None
    modified: int | None

    def number(self):
        require(self.identity is not None, "missing file number")
        volume, ino, _ = self.identity
        return sha(f"{volume:016x}:{ino:032x}".encode("ascii"))


def exclusive(path):
    import ctypes as c
    import msvcrt
    guarded(path)
    api = c.WinDLL("kernel32", use_last_error=True)
    create = api.CreateFileW
    create.restype = c.c_void_p
    create.argtypes = (c.c_wchar_p, c.c_uint32, c.c_uint32, c.c_void_p, c.c_uint32, c.c_uint32, c.c_void_p)
    # GENERIC_READ | GENERIC_WRITE, no sharing, OPEN_EXISTING, OPEN_REPARSE_POINT
    handle = create(str(path), 0xC0000000, 0, None, 3, 0x00200000, None)
    if handle == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_RDWR | os.O_BINARY | os.O_NOINHERIT)
    except Exception:
        api.CloseHandle(c.c_void_p(handle))
        raise
    return os.fdopen(fd, "r+b", buffering=0)


def disk(path, handle=None):
    guarded(path.parent, directory=True)
    try:
        s = os.fstat(handle.fileno()) if handle else guarded(path).stat()
    except FileNotFoundError:
        return Disk(None, None, None)
    require(s.st_ino and s.st_size <= 4096, "test file unavailable or unexpectedly large")
    if handle:
        handle.seek(0)
    data = handle.read() if handle else path.read_bytes()
    return Disk(data, (s.st_dev, s.st_ino, s.st_birthtime_ns), s.st_mtime_ns)


def valid_ref(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{32}", value) is not None


def terminate_at_marker(cmd, directory, env, payload, stage):
    # Popen owns the actual test exe, not a wrapper. Do not search by PID or name.
    marker = directory / "marker"
    require(not marker.exists(), "old marker")
    with tempfile.TemporaryFile(dir=directory) as data:
        data.write(payload)
        data.seek(0)
        with subprocess.Popen(cmd, env={**env, "LAB_STOP": stage}, cwd=directory,
                              stdin=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                deadline = time.monotonic() + 30
                while True:
                    require(child.poll() is None, "child exited before marker")
                    require(time.monotonic() < deadline, "marker timeout")
                    try:
                        value = guarded(marker).read_text("ascii")
                        break
                    except (FileNotFoundError, PermissionError):
                        # The rename can be visible just before Windows releases
                        # the marker handle. Never retry the CLI or a Vault read.
                        time.sleep(0.01)
                require(value == stage, "wrong marker")
                require(child.poll() is None, "not alive at marker")
                child.kill()  # Windows TerminateProcess, not a Rust panic or normal exit.
                out, err = child.communicate(timeout=10)
                require(child.returncode == 1 and not out and not err, "unexpected stop or response")
            finally:
                if child.poll() is None:
                    child.kill()
                    child.communicate(timeout=10)


class Trial:
    def __init__(self, binaries, parent, case):
        self.case = case
        self.exe, self.observer = binaries
        folder = parent / case.name
        folder.mkdir()
        # A writing Guard pins all ancestors. Renaming a marker in an ancestor
        # would itself race the directory sharing guarantees under test.
        self.directory = folder / "probe"
        self.directory.mkdir()
        self.root = folder / "vault"
        self.home = folder / "home"
        self.memo = self.root / MEMO
        temp = self.directory / "tmp"
        for d in (self.root, self.home, temp):
            d.mkdir()
        win = os.environ["SYSTEMROOT"]
        self.env = dict(SYSTEMROOT=win, WINDIR=win, PATH=str(Path(win) / "System32"),
                        TMP=str(temp), TEMP=str(temp), USERPROFILE=str(temp), HOME=str(temp),
                        APPDATA=str(temp), LOCALAPPDATA=str(temp), KAKIKAKE_HOME=str(self.home))
        self.last = disk(self.memo)
        self.held = None
        self.seed = None
        self.reserved = None
        self.scan_ref = None
        self.operation = "init"
        self.count = 0
        self.placeholder = False
        self.stopped = False
        self.busy = {}
        self.details = {}
        self.moved = self.root / "moved.md"
        self.moved_before = None
        self.stage_file = None
        self.stage_before = None
        self.initial = None

    def cli(self, *args, payload=b"", error=None, write=UNCHANGED, stop=None, audit=False):
        self.operation = " ".join(args[:2]) if args[0] in ("add", "status") else args[0]
        cancel = args[:2] == ("sync", "resolve") and len(args) in (5, 6) and args[3] == "--cancel"
        hold = args[:4] == ("replacement", "hold", "--path", MEMO)
        require(cancel or hold or args[0] in {"vault", "add", "scan", "status", "log", "show"},
                "unexpected command")
        require(guarded(self.home, directory=True) == Path(self.env["KAKIKAKE_HOME"]), "home")
        before = disk(self.memo, self.held)
        require(before == self.last, "file changed between commands")
        if self.moved_before is not None:
            require(disk(self.moved) == self.moved_before, "renamed file changed between commands")
        if self.stage_file is not None:
            require(disk(self.stage_file) == self.stage_before, "staged file changed between commands")
        prefix = [] if args[:2] == ("vault", "init") else ["--vault", str(self.root)]
        require(not audit or (args == ("status",) and not stop), "observer scope")
        cmd = [str(self.observer if audit else self.exe), *prefix, *args, "--json"]
        self.count += 1
        if stop:
            terminate_at_marker(cmd, self.directory, self.env, payload, stop)
            self.stopped = True
        else:
            env = self.env | ({"LAB_AUDIT": "1"} if audit else {})
            p = subprocess.run(cmd, env=env, cwd=self.directory, input=payload,
                               capture_output=True, timeout=30)
        after = disk(self.memo, self.held)
        if self.moved_before is not None:
            require(disk(self.moved) == self.moved_before, "unexpected write to renamed file")
        if self.stage_file is not None:
            require(disk(self.stage_file) == self.stage_before, "unexpected change to staged file")
        if write is UNCHANGED or write == before.data:
            require(after == before, "unexpected write, deletion or replacement")
        else:
            require(after.data == write, "file bytes after operation")
            if before.data is not None:
                require(after.identity == before.identity, "unexpected identity change")
        self.last = after
        if stop:
            return None
        require(not p.stderr, "unexpected stderr")
        doc = json.loads(p.stdout.decode("utf-8"))
        require(doc["schema_version"] == 1 and doc["command"] == args[0],
                "wrong JSON envelope")
        code = doc.get("error", {}).get("code")
        require(code in (error if isinstance(error, tuple) else (error,)), f"unexpected exit {p.returncode}")
        require(p.returncode == ERRORS.get(code, 0), "exit and error code disagree")
        if args[0] not in ("log", "show"):
            require(TAIL not in p.stdout and SEED not in p.stdout, "unexpected body in response")
        return doc

    def start(self):
        c = self.case
        require(not any(self.root.iterdir()) and not any(self.home.iterdir()), "nonempty input")
        init = self.cli("vault", "init", str(self.root), "--device", "A")
        require(init["backend"] == "local" and init["recorded"] == 0 and not init["watching"], "init")
        prior = None
        if c.first == "recent" or c.change == "recent":
            with self.memo.open("xb") as f:
                f.write(b"old")
            prior = disk(self.memo)
            self.memo.unlink()
        if c.existing:
            base = self.cli("add", "--new", MEMO, "--stdin", "--request-id", "base-q0",
                            payload=SEED, write=SEED)
            self.seed = base["ref"]
            require(valid_ref(self.seed) and base["replayed"] is False, "seed receipt")
        if c.hold:
            rule = ("replacement", "hold", "--path", MEMO)
            token = self.cli(*rule, "--preview")["confirmation_id"]
            require(self.cli(*rule, "--confirm", token)["hold"], "replacement hold not set")
        self.dest = ("--to", self.seed) if c.existing else ("--new", MEMO)
        self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST,
                 payload=TAIL, stop=c.stage, write=c.stopped)
        self.reserved = guarded(self.directory / "reserved").read_text("ascii")
        require(valid_ref(self.reserved) and self.reserved != self.seed, "reserved id")
        self.initial = self.last
        if prior is not None:
            require(self.last.number() != prior.number(), "previous file number reused")
            self.details["birth_time_reused"] = self.last.identity[2] == prior.identity[2]
        if c.stage in STAGING:
            children = list(self.root.iterdir())
            require(len(children) == 1 and re.fullmatch(r"[.]kakikake-[0-9a-f]{32}[.]tmp", children[0].name),
                    "expected a single private stage")
            self.stage_file = children[0]
            self.stage_before = disk(self.stage_file)
            require(self.stage_before.data == b"" and self.last.data is None, "stage not empty or published")
            self.initial = self.stage_before
            self.details.update(empty_stage=True, published=False)
        if c.stage in PUBLISHED:
            require(list(self.root.iterdir()) == [self.memo] and self.last.data == b"",
                    "expected empty final name and no remaining staging file")
            self.details.update(empty_final=True, published=True)
        # For add-first trials there is no intervening CLI process whatsoever.
        if c.first == "scan" or (c.stage == "published" and c.first != "add"):
            self.inspect(c.durable, scanned=False)

    def mutate(self):
        c = self.case
        if c.change in ("none", "recent") or (c.change in LOCKS and c.stopped is not None):
            return
        self.operation = "external-" + c.change
        old = self.last
        require(old == disk(self.memo), "before external change")
        if c.change == "delete":
            self.memo.unlink()
        elif c.change == "recreate":
            self.memo.unlink()
            with self.memo.open("xb") as f:
                f.write(c.restart)
        elif c.change == "replace":
            other = self.root / "temporary.tmp"
            with other.open("xb") as f:
                f.write(c.restart)
            os.replace(other, self.memo)
        else:
            with self.memo.open("xb" if old.data is None else "r+b") as f:
                f.write(c.restart)
                f.truncate()
        if old.modified is not None and c.restart is not None:
            os.utime(self.memo, ns=(old.modified, old.modified))
        self.last = disk(self.memo)
        require(self.last.data == c.restart, "external bytes")
        if c.restart is not None and old.identity is not None:
            require((old.identity != self.last.identity) == (c.change in ("replace", "recreate")), "external identity")
            if c.change == "recreate":
                require(old.number() != self.last.number(), "replacement reused original file number")
                self.details["birth_time_reused"] = old.identity[2] == self.last.identity[2]
            require(old.modified == self.last.modified, "external timestamp")

    def audit(self):
        audit = self.directory / "audit.json"
        if audit.exists():
            guarded(audit).unlink()
        status = self.cli("status")
        second = self.cli("status", audit=True)
        require(status["holds"] == second["holds"], "observer disagreement")
        state = json.loads(guarded(audit).read_bytes())
        require(state["integrity"] == "ok" and state["foreign"] == 0, "SQLite consistency")
        require(state["local_only"] and status["pending"] == [], "unexpected send queue")
        if state["bound"]:
            expected = self.last if self.case.resumable else self.initial
            require(state["number"] == expected.number(), "ledger file number differs from Windows")
        if state["observed_identity"]:
            expected = self.moved_before or self.last
            require(state["seen_number"] == expected.number(), "observed Windows identity")
        if self.case.stage in (*STAGING, *PUBLISHED):
            self.details.update(last_step=state["step"], saved_number=state["bound"],
                                entries=len(state["entries"]), sendable=sum(e["eligible"] for e in state["entries"]))
            if state["step"] == "prepared":
                self.details.update(at_stop=state["step"], bound_at_stop=state["bound"])
        return status, state

    def inspect(self, step, scanned):
        c = self.case
        status, state = self.audit()
        require(state["step"] == step, "durable operation state, expected " + step)
        require(state["bound"] == (step == "done" or c.durable == "writing"
                                   or c.stage in ("saved", "published", "created")), "write identity")
        require(state["reserved"] == self.reserved and state["planned"] == sha(c.planned),
                "reservation or protected plan changed")
        require(state["writes"] == 1 + int(c.existing), "unexpected write registration")
        parents = {self.seed: True} if c.existing else {}
        require(state["parents"] == parents, "planned ancestry")
        readable = c.restart is not None and c.change not in LOCKS
        observed = sha(c.restart) if step == "blocked" and readable else None
        require(state["observed"] == observed, "blocked content not preserved")
        require(state["observed_identity"] == (observed is not None), "observed identity")

        entries = state["entries"]
        content = {self.seed: SEED} if c.existing else {}
        if step == "done":
            content[self.reserved] = c.planned
        if scanned and c.independent_save:
            if not self.scan_ref:
                self.scan_ref = entries[-1]["ref"]
            require(valid_ref(self.scan_ref) and self.scan_ref not in (self.seed, self.reserved),
                    "independent save must use a fresh id")
            content[self.scan_ref] = c.restart
        if scanned and c.stage == "created":
            self.placeholder |= any(e["eligible"] for e in entries)
        require([e["ref"] for e in entries] == list(content), "unexpected or duplicate history")
        hold = "write_in_doubt" if step in PENDING else (
            "identity_unknown" if scanned and c.held_replacement else None)
        previous = {}
        for entry in entries:
            key = entry["ref"]
            require(entry["parents"] == previous and entry["digest"] == sha(content[key]),
                    "history integrity")
            require(entry["file"] == state["file"], "wrong file lineage")
            require(not entry["sent"] and entry["eligible"] == (hold is None),
                    "send predicate or receipt mismatch")
            previous = {key: True}
        expected_holds = [(state["file"], hold)] if hold else []
        require([(h["hold_id"], h["reason"]) for h in status["holds"]] == expected_holds,
                "holds in overview")
        path = self.cli("status", "--path", MEMO, error="io_error" if hold else None)
        work = path["working_copy"]
        if hold:
            require(work["state"] == "unverifiable" and work["reason"] == hold
                    and work["hold_id"] == state["file"], "path must be on hold")
            require(all(path[field] is None for field in ("ref", "local", "cloud", "peers", "attachments")),
                    "hold exposed delivery data")
        else:
            require(work["state"] == "matched" and path["ref"] == next(reversed(content))
                    and path["cloud"]["state"] == "local_only", "path mismatch")
        if not scanned:
            # log can reserve a cursor ticket in the ledger. Wait until after recovery.
            return
        rows = self.cli("log")
        require(sorted(row["ref"] for row in rows["items"]) == sorted(content)
                and rows["next_cursor"] is None, "log references")
        for key, expected in content.items():
            items = self.cli("show", key)["items"]
            require(len(items) == 1 and items[0]["ref"] == key and items[0]["text"].encode() == expected,
                    "recorded bytes")

    def retry(self, *, resume=False):
        c = self.case
        reply = self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST, payload=TAIL,
                         error=RETRY[c.outcome], write=c.planned if resume else UNCHANGED)
        if c.outcome != "done":
            require("ref" not in reply and not reply["items"], "unconfirmed receipt")
            return None
        require(reply["request_id"] == REQUEST and reply["ref"] == self.reserved and reply["replayed"]
                and reply["cloud"] == {"state": "local_only", "at": None}, "replay receipt")
        return reply

    def scan(self, first):
        stats = self.cli("scan")
        c = self.case
        require(not stats["incomplete"], "incomplete scan")
        require(stats["recorded"] == int(first and c.independent_save), "unexpected scan version")
        require(stats["held"] == int(first and c.held_replacement), "unexpected scan hold")

    def while_busy(self):
        # A second Windows writer denies the product's read-with-share-read.
        # It never actually modifies any bytes. Use the same open handle
        # to check disk content even when the lock denies all sharing.
        c = self.case
        with (exclusive(self.memo) if c.change == "exclusive" else self.memo.open("r+b")) as handle:
            self.held = handle
            if c.first == "add":
                reply = self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST,
                                 payload=TAIL, error=("io_error", "already_exists", "stale_ref"))
                self.busy["error"] = reply["error"]["code"]
            else:
                self.scan(True)
            status, state = self.audit()
            self.busy.update(step=state["step"], holds=len(status["holds"]))
            if state["step"] != "cancelled":
                path = self.cli("status", "--path", MEMO, error="io_error")
                require(path["working_copy"]["reason"] == "write_in_doubt" and path["cloud"] is None,
                        "busy path should be unresolved")
        self.held = None
        require(self.last == disk(self.memo), "changed during contention")
        if state["step"] == "cancelled":
            # Collect the downstream consequence before marking the trial failed.
            stats = self.cli("scan")
            status, state = self.audit()
            path = self.cli("status", "--path", MEMO)
            rows = self.cli("log")["items"]
            self.busy.update(recorded=stats["recorded"], rows=len(rows),
                             matched=path["working_copy"]["state"] == "matched",
                             eligible=sum(e["eligible"] for e in state["entries"]),
                             sent=sum(e["sent"] for e in state["entries"]))
            self.placeholder = c.stage == "created" and self.busy["eligible"] > 0
            self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST,
                     payload=TAIL, error="stale_ref")
            self.scan(False)
            self.operation = "busy"
            raise ValueError("retry dropped hold while file was busy")
        expected = "writing" if c.existing else "blocked"
        require(state["step"] == expected and state["observed"] is None
                and [h["reason"] for h in status["holds"]] == ["write_in_doubt"]
                and not any(e["eligible"] or e["sent"] for e in state["entries"]),
                "missing hold during contention")
        require(self.busy.get("error", "io_error") == "io_error", "unexpected busy retry")

    def move_case(self):
        c = self.case
        if c.first == "candidate":
            replacement = self.root / "candidate.tmp"
            with replacement.open("xb") as f:
                f.write(b"independent")
            os.replace(replacement, self.memo)
            original, self.last = self.last, disk(self.memo)
            require(original.identity != self.last.identity, "replacement identity")
            stats = self.cli("scan")
            require(stats["held"] == 1 and not stats["recorded"], "replacement must be held")
        elif c.first == "held":
            self.scan(True)
        elif c.first == "recreated":
            self.memo.unlink()
            with self.memo.open("xb") as f:
                f.write(c.planned)
            self.last = disk(self.memo)
            require(self.last.number() != self.initial.number(), "recreated file number")
            self.scan(True)
        elif c.first == "locked":
            with exclusive(self.memo) as handle:
                self.held = handle
                self.scan(True)
            self.held = None
        if c.first not in ("immediate", "recent"):
            status, initial = self.audit()
            require(len(status["holds"]) == 1, "hold absent before move")
            if c.first == "candidate":
                require(initial["candidates"] == 1, "not a pending replacement")
            else:
                require(initial["step"] == "blocked" and
                        initial["observed_identity"] == (c.first in ("held", "recreated")), "pre-move identity")

        # The Windows parent process acts independently of the terminated writer.
        self.operation = "rename"
        require(disk(self.memo) == self.last and not self.moved.exists(), "before rename")
        self.memo.rename(self.moved)
        self.moved_before = disk(self.moved)
        require(self.moved_before == self.last, "rename must retain entity and bytes")
        self.last = disk(self.memo)
        require(self.last.data is None, "old path after rename")
        captured = self.cli("scan")
        status, state = self.audit()
        visible = self.cli("log")["items"]
        moved = [e for e in state["entries"] if e["renamed"]]
        moved_ids = {e["ref"] for e in moved}
        self.details.update(recorded=captured["recorded"], held=captured["held"],
                            holds=len(status["holds"]), step=state["step"], bound=state["bound"],
                            observed=state["observed_identity"], moved=len(moved),
                            in_log=sum(row["ref"] in moved_ids for row in visible),
                            eligible=sum(e["eligible"] for e in moved), sent=sum(e["sent"] for e in moved))
        self.placeholder = c.stage in PUBLISHED and self.details["eligible"] > 0
        require(not captured["incomplete"], "incomplete after rename")
        require(all(e["digest"] == sha(self.moved_before.data) for e in moved), "wrong renamed bytes")
        if state["step"] == "prepared" and c.stage == "created":
            # Record whether replay recreates the original path as well.
            response = self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST,
                                payload=TAIL, write=c.planned)
            require(response["ref"] == self.reserved and response["replayed"], "recreated id")
            self.details["recreated"] = True
            replay = self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST, payload=TAIL)
            require(response == replay, "recreated response changed")
        else:
            require(self.retry() == self.retry(), "rename replay")
        repeat = self.cli("scan")
        status, final = self.audit()
        self.details.update(final_step=final["step"], final_entries=len(final["entries"]),
                            final_eligible=sum(e["eligible"] for e in final["entries"]))
        self.operation = "renamed"
        require(not moved and captured["recorded"] == 0 and repeat["recorded"] == 0
                and not any(e["renamed"] or e["eligible"] or e["sent"] for e in final["entries"]),
                "renamed unresolved file recorded or eligible")
        reason = "identity_unknown" if c.first == "candidate" else "write_in_doubt"
        require([h["reason"] for h in status["holds"]] == [reason]
                and final["step"] == c.outcome and self.last.data is None, "lost original hold")
        require([e["ref"] for e in final["entries"]] ==
                ([self.seed, self.reserved] if c.first == "candidate" else ([self.seed] if c.existing else [])),
                "unexpected history after rename")

        # Cancelling the missing original must not publish an interrupted write under a new name.
        if c.outcome == "blocked":
            args = ("sync", "resolve", final["file"], "--cancel")
            ticket = self.cli(*args, "--preview")["confirmation_id"]
            require(self.cli(*args, "--confirm", ticket)["cancelled"], "cancellation failed")
            require(self.cli("scan")["recorded"] == 1, "local copy missing after cancellation")
            require(self.cli("scan")["recorded"] == 0, "duplicate on repeated scan")
            _, withdrawn = self.audit()
            edited = [e for e in withdrawn["entries"] if e["renamed"]]
            require(withdrawn["step"] == "cancelled" and len(edited) == 1, "cancelled state")
            e = edited[0]
            require(e["private"] and not e["sent"] and not e["eligible"]
                    and e["digest"] == sha(self.moved_before.data), "cancelled copy became public")
            self.details.update(cancelled_private=True)

    def scope_case(self):
        c = self.case
        _, initial = self.audit()
        generation = initial["generation"]
        for n, action in enumerate(("--exclude", "--include"), 1):
            args = ("vault", "scope", action, MEMO)
            ticket = self.cli(*args, "--preview")["confirmation_id"]
            result = self.cli(*args, "--confirm", ticket)
            require(result["excluded"] == ([MEMO] if n == 1 else []), "scope update")
            _, state = self.audit()
            require(state["generation"] == generation + n and state["planned_generation"] == generation,
                    "planned generation changed")
            require(state["private"] and all(e["private"] and not e["eligible"] for e in state["entries"]),
                    "exclusion inheritance")
        require(self.retry() == self.retry(), "scope replay changed")
        self.scan(False)
        status, state = self.audit()
        rows = self.cli("log")["items"]
        self.details.update(step=state["step"], eligible=sum(e["eligible"] for e in state["entries"]),
                            generation_shift=state["generation"] - state["planned_generation"])
        expected = ([self.seed] if c.existing else []) + ([self.reserved] if c.outcome == "done" else [])
        require(state["step"] == c.outcome and sorted(e["ref"] for e in rows) == sorted(expected)
                and [e["ref"] for e in state["entries"]] == expected, "history across scope change")
        require(all(e["private"] and not e["eligible"] and not e["sent"] for e in state["entries"]),
                "private version became eligible")
        require(len(status["holds"]) == int(c.outcome == "blocked"), "scope hold")

    def run(self):
        c = self.case
        self.start()
        if c.change == "move":
            return self.move_case()
        if c.change == "exclude":
            return self.scope_case()
        self.mutate()
        if c.change in LOCKS:
            self.while_busy()
        if c.first == "scan":
            self.scan(True)
            self.inspect("prepared" if c.resumable else c.outcome, scanned=True)
        first = self.retry(resume=c.resumable)
        self.scan(c.first == "add")
        second = self.retry()
        require(first == second, "different receipt on replay")
        self.cli("add", *self.dest, "--stdin", "--request-id", REQUEST,
                 payload=b"other-input", error="request_id_reused")
        if c.existing and c.outcome == "blocked":
            self.cli("add", *self.dest, "--stdin", "--request-id", "fresh-q2",
                     payload=TAIL, error="io_error")
        self.scan(False)
        self.inspect(c.outcome, scanned=True)
        require(self.last.data == (c.planned if c.resumable else c.restart), "final working copy")
        self.operation = "eligibility"
        require(not self.placeholder, "empty CREATE_NEW placeholder eligible")


def suite(binaries, work, matrix):
    parent = Path(tempfile.mkdtemp(prefix="cases-", dir=work))
    passed = calls = 0
    print("cases", parent.name, flush=True)
    with (parent / "results.jsonl").open("x", encoding="utf-8") as results:
        for case in matrix:
            trial = Trial(binaries, parent, case)
            failure = None
            try:
                trial.run()
            except Exception as exc:
                reason = str(exc) if type(exc) is ValueError else type(exc).__name__
                if isinstance(exc, OSError):
                    reason += f" winerror={getattr(exc, 'winerror', None)} errno={exc.errno}"
                failure = f"{trial.operation}: {reason}"
            else:
                passed += 1
            calls += trial.count
            row = dict(case=case.name, expected=case.outcome, stopped=trial.stopped,
                       processes=trial.count, placeholder_eligible=trial.placeholder,
                       busy=trial.busy, details=trial.details, failure=failure)
            print(json.dumps(row), file=results, flush=True)
            print("PASS" if not failure else "FAIL", case.name, failure or "", flush=True)
    print(f"{passed}/{len(matrix)} passed, {calls} child processes", flush=True)
    return int(passed != len(matrix))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True, type=local_directory, help="project root or read-only snapshot")
    parser.add_argument("--sha256", help="require the given SHA-256 for a snapshot with files.sha256")
    parser.add_argument("--work", type=local_directory, help="existing isolated parent of fresh scratch directories")
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--check", action="store_true")
    action.add_argument("--run", action="store_true")
    parser.add_argument("--case", action="append", help="run a named case, repeat for multiple cases")
    options = parser.parse_args()
    matrix = list(cases())
    check_cases(matrix)
    if options.case:
        selected = set(options.case)
        matrix = [c for c in matrix if c.name in selected]
        require(len(matrix) == len(selected), "unknown test case")
    if options.run:
        if not options.work:
            parser.error("--run requires an existing --work directory")
        if options.work.is_relative_to(options.source):
            if options.sha256 is not None or not options.work.is_relative_to(options.source / "target"):
                parser.error("use --work outside the source tree or under target for a local build")
    sources = snapshot(options.source, options.sha256)
    patched = instrument(sources)
    if options.sha256 is not None:
        print("manifest", options.sha256)
    print("inputs", len(sources), revision(sources))
    print("stop", revision(patched))
    print("observer", revision(instrument(sources, observer=True)))
    print("verified anchors and expectations", len(matrix), flush=True)
    if options.check:
        return 0
    work = Path(tempfile.mkdtemp(prefix="trial-", dir=options.work))
    print("work", work.name, flush=True)
    binaries = build(work, sources)
    result = suite(binaries, work, matrix)
    require(snapshot(options.source, options.sha256) == sources, "accepted inputs changed during run")
    print("accepted inputs unchanged")
    return result


if __name__ == "__main__":
    sys.exit(main())
