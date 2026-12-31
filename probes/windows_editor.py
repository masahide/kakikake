"""Single-attempt Windows saves against a hash-pinned Kakikake ZIP.

Run with ordinary user rights on local NTFS. Each case owns a new vault.
Only pending cases use Git, each with a fresh local bare destination.
Exit 3 means the editor was refused, 1 means a failed check or inconclusive run.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from release_assets import digest, windows_executable
from windows_save_contention import check, open_writer


def emit(**fields):
    print(json.dumps(fields), flush=True)


def unpack(args, exe):
    raw = args.archive.read_bytes()
    check(digest(raw) == args.sha256.lower(), "archive SHA-256")
    data = windows_executable(raw)
    check(digest(data) == args.exe_sha256.lower(), "executable SHA-256")
    with exe.open("xb") as out:
        out.write(data)
    check(digest(exe.read_bytes()) == digest(data), "executable copy")
    emit(archive=digest(raw), exe=digest(data))


def cleanup(root, target):
    def readonly_object(func, name, error):
        # Git creates read-only loose objects. Only clear that attribute on
        # regular files in our own disposable repositories.
        path = Path(name)
        if (func is not os.unlink or not isinstance(error, PermissionError) or
                not path.resolve(strict=True).is_relative_to(root) or
                "objects" not in path.relative_to(root).parts or
                not path.stat().st_file_attributes & stat.FILE_ATTRIBUTE_READONLY):
            raise error
        path.chmod(stat.S_IWRITE)
        func(path)

    check(root.parent == target and root.resolve(strict=True) == root and
          root.name.startswith("editor-"), "unexpected fixture path")
    shutil.rmtree(root, onexc=readonly_object)


class Fixture:
    def __init__(self, exe, base):
        self.exe = exe
        self.base = base
        self.notes = base / "work"
        self.remote = base / "bare"
        self.process = None
        self.env = {k: os.environ[k] for k in (
            "PATH", "PATHEXT", "SystemRoot", "SystemDrive", "WINDIR",
            "COMSPEC", "ProgramFiles") if k in os.environ}
        self.env.update(TEMP=str(base), TMP=str(base), TMPDIR=str(base),
                        KAKIKAKE_HOME=str(base / "m"), GIT_ALLOW_PROTOCOL="file",
                        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="NUL",
                        GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never")

    def git(self, *args):
        result = subprocess.run(["git.exe", "-c", "core.hooksPath=/dev/null",
                                 "--git-dir=.", *args], cwd=self.remote, env=self.env,
                                input=b"", capture_output=True)
        check(result.returncode == 0, "fixture Git " + args[0])
        return result.stdout

    def tip(self):
        return self.git("rev-parse", "--verify", "refs/heads/kakikake-v1")

    def bodies(self):
        tree = self.git("ls-tree", "-r", "refs/heads/kakikake-v1")
        return [line for line in tree.splitlines() if not line.endswith(b"\thead")]

    def cli(self, *args, data=b"", allow_partial=False):
        vault = [] if args[0] == "vault" else ["--vault", self.notes]
        result = subprocess.run([self.exe, *vault, *args, "--json"], input=data,
                                cwd=self.base, env=self.env, capture_output=True)
        out = json.loads(result.stdout)
        check(not result.stderr and out["schema_version"] == 1,
              "unexpected CLI response")
        if allow_partial and result.returncode == 8:
            check(out["error"]["code"] == "partial_result" and
                  any(i["code"] == "unreadable" for i in out["coverage"]["issues"]),
                  "wrong partial result")
        else:
            check(result.returncode == 0 and not out.get("error"),
                  f"{args[0]} exit {result.returncode}")
        return out

    def start(self):
        self.process = subprocess.Popen(
            [self.exe, "--vault", self.notes, "watch", "run", "--interval-ms", "100",
             "--sync-interval-secs", "1", "--json"], cwd=self.base, env=self.env,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        deadline = time.monotonic() + 45
        while not self.cli("watch", "status")["running"]:
            check(self.process.poll() is None and time.monotonic() < deadline, "watch startup")
            time.sleep(0.04)

    def stop(self):
        if self.process is None:
            return
        check(self.process.poll() is None, "watch exited early")
        out = self.cli("watch", "stop")
        stdout, stderr = self.process.communicate(timeout=60)
        check(self.process.returncode == 0 and not stderr and
              not out["running"] and out["final_scan_complete"] and
              json.loads(stdout)["final_scan_complete"] and
              not self.cli("watch", "status")["running"], "watch shutdown")

    def history(self, partial=False):
        out = self.cli("log", "--limit", "100", allow_partial=partial)
        refs = {row["ref"] for row in out["items"]}
        check(not out.get("next_cursor") and len(refs) == len(out["items"]),
              "unexpected page or duplicate version")
        return refs, bool(out.get("error"))

    def verify(self, records):
        check(self.history()[0] == records.keys(), "unexpected or missing version")
        for ref, expected in records.items():
            items = self.cli("show", ref)["items"]
            check(len(items) == 1 and items[0]["text"].encode() == expected,
                  "record differs from complete save")


def read_window(process, size):
    """Estimate the next large read using only our foreground child's I/O counts.

    Calibrate on an idle scan. The read operation count can rise just before
    its bytes arrive. This is a timing hint, never proof of a handle conflict.
    No editor open or rename is used to probe the window.
    """
    get_io = ctypes.WinDLL("kernel32", use_last_error=True).GetProcessIoCounters
    counters = (ctypes.c_uint64 * 6)()
    handle = wintypes.HANDLE(int(process._handle))

    def sample():
        check(get_io(handle, ctypes.byref(counters)), "watch I/O counters")
        return counters[0], counters[3]  # ReadOperationCount, ReadTransferCount

    def quiet():
        start = time.monotonic()
        while time.monotonic() - start < 2:
            prev = sample()
            time.sleep(0.025)
            if prev == sample():
                return prev
        raise RuntimeError("no quiet interval")

    target = None
    for _ in range(2):
        ops, total = quiet()
        prev = (0, 0)
        deadline = time.monotonic() + 2
        while time.monotonic() < deadline:
            count, read = sample()
            delta = count - ops, read - total
            if delta == target:
                return True
            if delta[1] >= size // 2:
                if target is not None or not prev[0]:
                    return False
                target = prev
                break
            prev = delta
            time.sleep(0 if delta[0] else 0.001)
        else:
            return False
    return False


def split(f, writer, before, after, mode):
    # One open, three writes. Check the empty or mixed old/new file and
    # multiple durable prefixes while the same write handle is still live.
    partial = 0
    if mode == "pending":
        writer.truncate(0)
    offset = 0
    for end in (len(after) // 3, 2 * len(after) // 3, len(after)):
        if offset or mode == "pending":
            os.fsync(writer.fileno())
            time.sleep(0.24)
            if mode != "off":
                refs, incomplete = f.history(partial=True)
                check(refs == before.keys(), "intermediate version committed")
                partial += incomplete
        check(writer.write(after[offset:end]) == end - offset, "short editor write")
        offset = end
    os.fsync(writer.fileno())
    return partial


def replacement_reason(f, mode, operation):
    # Only an observed interruption during a concurrent read can explain an
    # automatic hold in this fixture. A manual rule always takes precedence.
    if mode == "off":
        return "manual" if operation == "replace_hold" else None
    scans = [e for e in f.cli("watch", "logs", "-n", "100")["items"] if e["event"] == "scan"]
    for i, event in enumerate(scans):
        if event["held"] or event["recorded"]:
            gap = mode in ("reader", "reader_pending") and i > 0 and scans[i - 1]["incomplete"]
            reason = "manual" if operation == "replace_hold" else ("observation_gap" if gap else None)
            check(event["replacement_blocked"] == ([reason] if reason else []), "replacement reason")
            check((event["held"], event["recorded"]) == ((1, 0) if reason else (0, 1)),
                  "replacement outcome")
            return reason
    return "waiting"


def settle(f, before, after, mode, operation, saved):
    # log and status observe the ledger. No repair scan or watch stop can
    # make this check pass by recording the final save on demand.
    deadline = time.monotonic() + 20
    while True:
        refs, incomplete = f.history(partial=True)
        check(before.keys() <= refs, "lost earlier version")
        added = refs - before.keys()
        holds = f.cli("status")["holds"]
        reason = replacement_reason(f, mode, operation) if saved and operation != "split" else None
        check(len(added) <= int(saved), "extra version")
        if not incomplete and reason != "waiting":
            check(not (reason and added), "held replacement entered history")
            if bool(added) == (saved and not reason) and bool(holds) == bool(reason):
                break
        check(time.monotonic() < deadline, "final save or identity hold missing")
        time.sleep(0.12)
    if reason:
        check(len(holds) == 1 and holds[0]["reason"] == "identity_unknown", "replacement hold")
    records = dict(before)
    if added:
        records[added.pop()] = after
    f.verify(records)
    return records, holds, reason


def prepare(f, path, pending):
    args = ["vault", "init", f.notes, "--device", "A"]
    if pending:
        f.remote.mkdir()
        f.git("init", "--quiet", "--bare", "--template=", "--object-format=sha1", ".")
        args.extend(["--git", f.remote, "--key-file", f.base / "test.kr"])
    f.cli(*args)
    old = b"old draft\n" + (b"a" * 1023 + b"\n") * 4096
    if pending:
        sent, local = old.split(b"\n", 1)
        name = path.relative_to(f.notes).as_posix()
        ref = f.cli("add", "--new", name, "--stdin", data=sent)["ref"]
        check(f.cli("sync")["sent"] == 1, "Git baseline")
        f.cli("sync", "pause")
        second = f.cli("add", "--to", ref, "--stdin", data=local)["ref"]
        check(f.cli("status", second)["cloud"]["state"] == "pending", "pending baseline")
        return old, {ref: sent, second: old}, second, f.tip()
    path.parent.mkdir(parents=True)
    path.write_bytes(old)
    check(f.cli("scan")["recorded"] == 1, "local baseline")
    ref, = f.history()[0]
    return old, {ref: old}, None, None


def measure(f, mode, operation):
    watching = mode != "off"
    pending = mode in ("pending", "reader_pending")
    path = f.notes / "a/b/c/d/e/f/g/note.md"
    old, before, unsent, tip = prepare(f, path, pending)
    replace = operation in ("replace", "replace_hold")
    if operation == "replace_hold":
        rule = ["replacement", "hold", "--path", path.relative_to(f.notes).as_posix()]
        token = f.cli(*rule, "--preview")["confirmation_id"]
        check(f.cli(*rule, "--confirm", token)["hold"], "replacement hold not set")
    after = b"new draft\n" + (b"b" * 1023 + b"\n") * 4096
    check(path.read_bytes() == old, "unexpected initial file")
    original = path.stat().st_ino
    staged = f.base / "edited.tmp"
    if replace:
        staged.write_bytes(after)
        replacement = staged.stat().st_ino
        check(original != replacement, "missing replacement identity")

    refused = None
    partial = 0
    window = None
    try:
        if mode in ("reader", "reader_pending"):
            f.start()
            window = read_window(f.process, len(old))
        elif pending and replace:
            f.start()
        try:
            if replace:
                os.replace(staged, path)
            else:
                writer = open_writer(path)
        except OSError as error:
            if error.winerror not in (5, 32, 33):
                raise
            refused = error.winerror
        if not replace and not refused:
            with writer:
                if mode in ("pending", "writer"):
                    f.start()
                partial = split(f, writer, before, after, mode)
        if not watching:
            f.cli("scan")
        elif pending:
            time.sleep(1.2)
        else:
            time.sleep(0.25)
        replaced = replace and not refused
        expected = old if refused else after
        identity = replacement if replaced else original
        check(path.read_bytes() == expected and path.stat().st_ino == identity, "original changed")
        if replace and refused:
            check(staged.read_bytes() == after, "refused replacement lost")
        records, holds, reason = settle(f, before, after, mode, operation, not refused)
        if pending:
            check(f.tip() == tip and f.cli("status")["sync_stop"]["reason"] == "sync_paused",
                  "paused destination changed")
            local = {unsent} | (records.keys() - before.keys())
            for ref in local:
                check(f.cli("status", ref)["cloud"]["state"] == "pending", "unsent lost")
    finally:
        f.stop()
    if watching:
        check(f.cli("status")["holds"] == holds, "hold changed at shutdown")
        f.verify(records)
    if pending:
        check(f.tip() == tip, "paused Git changed at shutdown")
        if holds:
            bodies = f.bodies()
            check(bodies, "missing original Git object")
            check(f.cli("sync", "resume")["sent"] == 0, "held file published")
            check(f.bodies() == bodies, "held edit changed destination bodies")
            check(f.cli("status")["holds"] == holds, "hold lost after resume")
            f.verify(records)
        elif replaced:
            check(f.cli("sync", "resume")["sent"] == len(local), "pending edits not sent")
            check(f.tip() != tip, "resumed Git unchanged")
            f.verify(records)
        expected_state = "sent" if replaced and not holds else "pending"
        for ref in local:
            check(f.cli("status", ref)["cloud"]["state"] == expected_state, "wrong delivery status")
    check(path.read_bytes() == expected and path.stat().st_ino == identity, "final bytes or identity")
    emit(mode=mode, operation=operation, window=window, winerror=refused,
         partial_queries=partial, versions=len(records), held=bool(holds), reason=reason,
         stopped=True if f.process is not None else None,
         delivery=expected_state if pending else None)
    return refused, window


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--exe-sha256", required=True)
    modes = ["off", "writer", "pending", "reader", "reader", "reader", "reader_pending"]
    parser.add_argument("--case", choices=["all", *dict.fromkeys(modes)], default="all")
    args = parser.parse_args()
    check(os.name == "nt" and sys.version_info >= (3, 12), "Windows with Python 3.12+ only")
    target = (HERE.parent / "target").resolve(strict=True)
    check(target.parent == HERE.parent and target.name == "target", "unexpected target")
    root = Path(tempfile.mkdtemp(prefix="editor-", dir=target))
    exe = root / "kakikake.exe"
    f = None
    attempts = refusals = missed = 0
    try:
        unpack(args, exe)
        for mode in modes:
            if args.case not in ("all", mode):
                continue
            operations = ("split",) if mode == "writer" else ("split", "replace", "replace_hold")
            for operation in operations:
                base = root / str(attempts)
                base.mkdir()
                f = Fixture(exe, base)
                error, window = measure(f, mode, operation)
                attempts += 1
                refusals += bool(error)
                missed += window is False
        check(digest(exe.read_bytes()) == args.exe_sha256.lower(), "executable changed")
        check(digest(args.archive.read_bytes()) == args.sha256.lower(), "archive changed")
    finally:
        if f is not None and f.process is not None and f.process.poll() is None:
            emit(watch_stop_required=root.name, case=f.base.name)
            raise RuntimeError("fixture left intact for normal watch stop")
        cleanup(root, target)
    emit(attempts=attempts, retries=0, refused=refusals, missed_windows=missed, cleaned=True)
    check(not missed, "read timing inconclusive")
    return 3 if refusals else 0


if __name__ == "__main__":
    sys.exit(main())
