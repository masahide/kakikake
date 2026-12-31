"""Windows local output interruption probe for a verified P1 source.

Run with Python -I -B from the workspace root. By default, check fix2 in memory.
Supply both --source and --sha256 for another snapshot. The 008 and 009
manifests select their original observations. --run builds two private copies.
Only the instrumented child exits at a requested point. The control executable
performs all normal operations, including every re-open and retry.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from instrument import (compile_copy, guarded, local_directory, manifest,
                        require, revision, sha, snapshot)

SOURCE = Path("target/p1-output-fix2")
BUNDLE = "8961e6829d5e6a430f058e788be57c8d28d1c12119572cb60b19ff051fbe37f5"
FIX1 = "e6d42c7f3c421060a971f43ffa2209666ea73b628295dcba9f2acbbd7aa46700"
LEGACY = "581d8de32e6e0997bb70aa25fc538f7707b7f927cc8dd28e8c309a0da0fd9394"
TREE = ("half", "first", "ready", "published")
KEY = ("key_half", "key_saved")
TX = ("first_delete", "before_commit", "committed")
NOTICE = ".Kakikake-出力未完了.txt"
MESSAGE = ("このフォルダの出力は完了していません。原本と既存の控えを残し、"
           "新しい出力先でもう一度実行してください。\r\n").encode()
BODY = ("plain_open", "half", "plain_checked", "all_checked", "first_kept", "all_kept", "done")
PLAIN = ("directory", "notice_open", "notice_half", "notice_written") + BODY
SINGLE = ("plain_open", "half", "plain_checked", "one_done")
SEALED = ("half", "first", "index", "key_open", "key_half", "key_written",
          "key_checked", "key_kept", "key_saved", "ready")
BACKUP = ("encrypted_stage",) + SEALED + ("published",)
# 012 prepares the notice before renaming the directory. At "renamed" the
# exclusive directory handle is still open. At "published" it has been closed.
BEFORE_NAME = ("directory", "notice_open", "notice_half", "notice_written", "ready", "renaming")
AFTER_NAME = ("renamed", "published", "notice_checked")
MARKED = BEFORE_NAME + AFTER_NAME + BODY
ARCHIVE = ("directory",) + SEALED + ("renaming", "renamed", "published")
EXIT = {point: 81 + i for i, point in enumerate(dict.fromkeys(
    TREE + KEY + TX + PLAIN + SINGLE + BACKUP + MARKED))}


def edition(sources):
    return {LEGACY: "008", FIX1: "009"}.get(revision(sources), "012")


def instrument(sources):
    version = edition(sources)
    legacy = version == "008"
    patched = sources.copy()

    def edit(module, anchor, before="", after=""):
        key = "src/live/" + module + ".rs"
        target = anchor.encode()
        require(patched[key].count(target) == 1, "ambiguous stop site: " + module)
        patched[key] = patched[key].replace(target, (before + anchor + after).encode())

    def stop(point, extra=""):
        return ('\nif std::env::var("KK_OUTPUT_STOP").as_deref() == Ok("'
                + point + '") { ' + extra + ' std::process::exit(' + str(EXIT[point]) + '); }\n')

    half = "assert!(data.len()>=2); self.file.write_all(&data[..data.len()/2])?;"
    if legacy:
        edit("fs/windows", "self.file.write_all(data)?;", before=stop("half", half))
    else:
        edit("fs/windows", "self.file.write_all(data)?;",
             before='if self.path.ends_with("' + NOTICE + '") {' + stop("notice_half", half)
             + "} else {" + stop("half", half) + "}\n")
        if version == "009":
            edit("destination", "crypto::create_private_dir(&self.path)?;", after=stop("directory"))
            edit("fs/windows", "let mut guard = create(root, leaf)?;", after=stop("notice_open"))
            edit("destination", "let notice = fs::IncompleteNotice::create(&self.path, NOTICE, EXPLANATION.as_bytes())?;",
                 after=stop("notice_written"))
            edit("destination", "crypto::create_private_dir(&stage)?;", after=stop("encrypted_stage"))
        else:
            edit("destination", "crypto::create_private_dir(&stage)?;", after=stop("directory"))
            edit("destination", "let mut marker = fs::create(stage, NOTICE)?;", after=stop("notice_open"))
            edit("destination", "marker.write_checked(&[], EXPLANATION.as_bytes(), false)?;",
                 after=stop("notice_written"))
            edit("fs/windows", "handle::rename_new(&dir, leaf)", before=stop("renaming"),
                 after="?;" + stop("renamed") + "Ok(())")
            edit("destination", "fs::IncompleteNotice::checked(&self.path, NOTICE, &notice_id, EXPLANATION.as_bytes())?;",
                 after=stop("notice_checked"))
        edit("fs/windows", "let mut guard = acquire(root, rel, Mode::Output)?;", after=stop("plain_open"))
        edit("fs/windows", "Ok(Self(guard))\n    }\n    pub fn finish(self) -> io::Result<()> {\n"
             "        keep_output(&self.0.file)", before=stop("plain_checked"))
        edit("destination", "write(&mut out)?;", after=stop("all_checked"))
        edit("destination", "file.finish()?;", after=stop("first_kept"))
        edit("destination", "notice.finish()?;", before=stop("all_kept"), after=stop("done"))
        edit("destination", "fs::PendingOutput::new(self.parent()?, self.leaf()?, data)?.finish()?;",
             after=stop("one_done"))
        edit("recovery/archive", "write_ciphertext(dir, INDEX, &index)?;", after=stop("index"))
        edit("crypto/windows", "let result = operation(file.try_clone().map_err(|_| CryptoError::Io)?)?;",
             before=stop("key_open"), after=stop("key_checked"))
        edit("crypto", ".write_all(bytes)\n            .and_then(|_| file.sync_all())",
             after=".map(|_| {" + stop("key_written") + "})")
        edit("crypto/windows", "super::super::fs::keep_output(&file).map_err(|_| CryptoError::Io)?;",
             after=stop("key_kept"))
    edit("destination", "file.write_checked(&[], data, false)?;", after=stop("first"))
    edit("destination", "fs::publish_directory(&stage, &identity, self.leaf()?)?;",
         before=stop("ready"), after=stop("published"))
    edit("crypto", "let result = file\n            .write_all(bytes)",
         before=stop("key_half", "assert!(bytes.starts_with(RECOVERY)); "
                     "file.write_all(&bytes[..bytes.len()/2]).map_err(|_|CryptoError::Io)?;"))
    export = "key.export(&key_file.path,&vault)?;" if legacy else "key.export(&key_file.path, &vault)?;"
    edit("recovery/archive", export, after=stop("key_saved"))
    edit("ledger", 'if tx.execute("DELETE FROM body WHERE id=?1", [id])? != 1 {\n'
         '                return Err(Error::Corrupt);\n            }', after=stop("first_delete"))
    edit("ledger", "tx.commit()?;",
         before="if !remove.is_empty() {" + stop("before_commit") + "}\n",
         after="\nif !remove.is_empty() {" + stop("committed") + "}\n")
    for point in stop_sites(version):
        pattern = ('KK_OUTPUT_STOP").as_deref() == Ok("' + point + '")').encode()
        require(sum(data.count(pattern) for data in patched.values()) == 1, "invalid hook count")
    require(sum(data.count(b"KK_OUTPUT_STOP") for data in patched.values()) == len(stop_sites(version)),
            "unused stop site")
    return patched


def build_copy(work, name, sources):
    (work / name).mkdir()
    (work / (name + ".sha256")).write_bytes(manifest(sources))
    binary = compile_copy(work / name, sources, work / "build", work / "tmp", work / "build-home")
    dest = work / (name + ".exe")
    require(not dest.exists(), "existing binary")
    shutil.copyfile(binary, dest)
    print(name, sha(guarded(dest).read_bytes()), flush=True)


def tree(root):
    """Only inspect generated fixtures. Never log file names, hashes or content."""
    result = {}
    stack = [local_directory(root)]
    while stack:
        for p in stack.pop().iterdir():
            if p.is_dir():
                stack.append(guarded(p, directory=True))
            else:
                result[p.relative_to(root).as_posix()] = guarded(p).read_bytes()
    return result


def state(root):
    def metadata(p):
        info = p.stat()
        return info.st_ino, info.st_birthtime_ns, info.st_mtime_ns, info.st_size
    if root.is_file():
        return metadata(guarded(root)), sha(root.read_bytes())
    return metadata(root), {k: (metadata(root / k), sha(data)) for k, data in tree(root).items()}


def preserved(*paths):
    previous = [state(p) for p in paths]

    def check():
        require(previous == [state(p) for p in paths], "protected input or output changed")
    return check


class Case:
    def __init__(self, work, directory, version):
        self.work = work
        self.version = version
        self.legacy = version == "008"
        self.staged = version == "012"
        self.base = local_directory(directory)
        require(self.base.parent == work / "tmp", "wrong test parent")
        self.remote = self.base / "remote.git"
        self.vault_key = self.base / "vault.kr"
        self.dest = self.base / "result"
        self.key = self.base / "result.kr"
        self.env = {k: os.environ[k] for k in ("PATH", "PATHEXT", "SYSTEMROOT", "WINDIR",
                    "SYSTEMDRIVE", "COMSPEC", "PROGRAMFILES") if k in os.environ}
        self.env.update(TEMP=directory, TMP=directory, HOME=directory, USERPROFILE=directory,
                        GIT_ALLOW_PROTOCOL="file", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="NUL",
                        GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never")

    def git(self, *args):
        cmd = ["git.exe", "-c", "core.hooksPath=/dev/null", "--git-dir=.", *args]
        result = subprocess.run(cmd, env=self.env, cwd=self.remote, capture_output=True,
                                stdin=subprocess.DEVNULL, timeout=60)
        require(result.returncode == 0, "local bare setup or inspection failed")
        return result.stdout

    def root(self, pc):
        return self.base / ("work-" + pc)

    def cli(self, pc, *args, data=b"", code=0, stop=None):
        cmd = [self.work / ("stops.exe" if stop else "control.exe")]
        if pc and args[:2] not in (("vault", "init"), ("vault", "join")):
            cmd.extend(["--vault", self.root(pc)])
        env = dict(self.env, KAKIKAKE_HOME=str(self.base / ("home-" + (pc or "check"))))
        if stop:
            env["KK_OUTPUT_STOP"] = stop
        proc = subprocess.run([*cmd, *args, "--json"], cwd=self.base, env=env, input=data,
                              capture_output=True, timeout=80)
        require(not proc.stderr, "unexpected diagnostic")
        if stop:
            require(proc.returncode == EXIT[stop] and not proc.stdout, "wrong stop " + stop)
            return
        result = json.loads(proc.stdout)
        require(proc.returncode == code, f"{args[0]} expected {code}, got {proc.returncode}")
        return result

    def register(self, pc, git=False):
        root = self.root(pc)
        root.mkdir()
        args = ["vault", "join" if pc == "B" else "init", root, "--device", pc]
        if git:
            args.extend(["--git", self.remote, "--key-file", self.vault_key])
        self.cli(pc, *args)

    def confirm(self, pc, args, stop=None):
        preview = self.cli(pc, *args, "--preview")
        return self.cli(pc, *args, "--confirm", preview["confirmation_id"], stop=stop)

    def residual(self, point):
        stages = list(self.base.glob(".kakikake-*.tmp"))
        published = point in ("renamed", "published")
        require(len(stages) == int(not published), "unexpected staging count")
        require(os.path.lexists(self.dest) == published, "wrong public state")
        return self.dest if published else stages[0]

    def verify(self, src, key, want):
        result = self.cli(None, "backup", "verify", "--from", src, "--key-file", key)
        require(result["complete"], "backup incomplete")
        restore = self.base / ("verify-" + str(len(list(self.base.glob("verify-*")))))
        result = self.cli(None, "restore", "--from", src, "--key-file", key, "--to", restore)
        require(result["complete"] and tree(restore) == want, "backup round trip")


def check_plain(point, files, want):
    if point in ("half", "first"):
        require(len(files) == 1, "expected one staged file")
        name, body = next(iter(files.items()))
        expected = want[name]
        require(body == (expected[:len(expected)//2] if point == "half" else expected),
                "unexpected staged plaintext")
    else:
        require(files == want, "output bytes differ")


def outside_check(c, want):
    """Inspect the private case only. Do not mistake the original for a leak."""
    before = {name: sha(body) for name, body in tree(c.base).items()}
    markers = [data[:len(data)//2] for data in want.values()]

    def check(*allowed):
        for name, data in tree(c.base).items():
            path = c.base / name
            if any(path.is_relative_to(root) for root in allowed) or before.get(name) == sha(data):
                continue
            # Issuing a confirmation can change the local sealed ledger.
            require(name.startswith(("home-A/", "home-B/")) and
                    path.name in ("ledger.db", "ledger.db-wal", "ledger.db-shm"),
                    "unexpected file outside the requested destination")
            require(not any(marker in data for marker in markers), "unexpected cleartext")
    return check


def plain_result(c, point, want):
    staged = c.staged and point in BEFORE_NAME
    if staged:
        root = c.residual(point)
        names = set() if point == "directory" else {NOTICE}
        require({p.name for p in guarded(root, directory=True).iterdir()} == names,
                "unexpected entry before rename")
    else:
        require(not list(c.base.glob(".kakikake-*.tmp")), "unexpected plaintext stage")
        root = c.dest
    files = tree(root)
    notice = files.pop(NOTICE, None)
    if c.staged:
        expected = {"directory": None, "notice_open": b"", "notice_half": MESSAGE[:len(MESSAGE)//2],
                    "done": None}.get(point, MESSAGE)
        require(notice == expected, "wrong marker bytes at " + point)
    elif point in ("directory", "done"):
        require(notice is None, "unexpected notice")
    elif point == "notice_open":
        require(notice == b"", "notice should be empty")
    elif point == "notice_half":
        require(notice and "このフォルダ".encode() in notice, "no partial notice")
    else:
        text = (notice or b"").decode("utf-8")
        require("完了していません" in text and "新しい出力先" in text, "missing warning")
    if point in ("all_kept", "done"):
        require(files == want, "wrong completed output")
    elif point == "first_kept":
        require(len(files) == 1 and files.items() <= want.items(), "first commit differs")
    else:
        require(not files, "a file survived before the first commit")
    length = "absent" if notice is None else len(notice)
    print("stage" if staged else "destination", "notice", length, "visible records", len(files),
          end="; ", flush=True)
    return root


def single_case(c, point, ref, content, check):
    c.dest = c.base / "one.md"
    args = ("restore", ref, "--to", c.dest)
    c.cli("A", *args, stop=point)
    check(c.dest)
    require(not list(c.base.glob(".kakikake-*.tmp")), "unexpected single-file stage")
    complete = point == "one_done"
    require(c.dest.exists() == complete and not c.key.exists(), "wrong single-file state")
    if complete:
        protect = preserved(c.dest)
        c.cli("A", *args, code=6)
        protect()
    else:
        c.cli("A", *args)
    require(guarded(c.dest).read_bytes() == content, "single-file retry differs")
    print("single", point, "complete" if complete else "removed, retried", flush=True)


def inspect_backup(c, point, residue, files, want):
    require(all(name.endswith(".kk") and body.startswith(b"KKG1") for name, body in files.items()),
            "non-archive file in encrypted staging")
    require(not any(body[:len(body)//2] in data for body in want.values() for data in files.values()),
            "plaintext in archive")
    if point in ("encrypted_stage", "directory"):
        require(not files, "stage not empty")
    elif point in ("half", "first"):
        require(len(files) == 1 and "index.kk" not in files, "unexpected index")
    else:
        require("index.kk" in files and len(files) == 3, "incomplete encrypted set")
    if c.legacy and point == "key_half":
        require(c.key.stat().st_size * 2 == (c.base / "saved.kr").stat().st_size, "no half key")
        c.cli(None, "backup", "verify", "--from", residue, "--key-file", c.key, code=4)
    elif point in ("key_kept", "key_saved", "ready", "renaming", "renamed", "published"):
        require(guarded(c.key).stat().st_size == (c.base / "saved.kr").stat().st_size,
                "full key missing")
        c.verify(residue, c.key, want)
    else:
        require(not c.key.exists(), "uncommitted key left behind")


def output_case(c, action, point):
    c.register("A")
    # Directly compare a one-record interruption with a successful zero-record output.
    empty = None
    if action in ("one_export", "empty_export") or (
            c.version == "009" and action == "export" and point == "directory"):
        empty = c.base / "empty"
        result = c.confirm("A", ["vault", "export", "--to", empty])
        require(result["complete"] and result["items"] == [] and not any(empty.iterdir()), "empty control")
    want = {"first.md": b"local draft one.", "second.md": b"local draft two."}
    if action == "one_export":
        del want["second.md"]
    if action == "empty_export":
        want.clear()
    ids = {}
    for name, content in want.items():
        ids[name] = c.cli("A", "add", "--new", name, "--stdin", data=content)["ref"]
    old, old_key = c.base / "saved", c.base / "saved.kr"
    c.confirm("A", ["backup", "create", "--to", old, "--key-file", old_key])
    previous = c.base / "previous"
    c.confirm("A", ["vault", "export", "--to", previous])
    require(tree(previous) == want, "invalid existing output")
    protect = preserved(c.root("A"), old, old_key, previous, *([empty] if empty else []))
    refs = c.cli("A", "log")["items"]
    check = outside_check(c, want)

    if action == "single":
        single_case(c, point, ids["first.md"], want["first.md"], check)
        check(c.dest)
        protect()
        require(refs == c.cli("A", "log")["items"], "versions changed")
        return

    def attempt(dest, key, stop=None, exists=False):
        if action == "restore":
            return c.cli(None, "restore", "--from", old, "--key-file", old_key,
                         "--to", dest, stop=stop, code=6 if exists else 0)
        args = (["backup", "create", "--to", dest, "--key-file", key]
                if action == "backup" else ["vault", "export", "--to", dest])
        if exists:
            return c.cli("A", *args, "--preview", code=6)
        return c.confirm("A", args, stop)

    attempt(c.dest, c.key, point)
    if action != "backup" and not c.legacy:
        residue = plain_result(c, point, want)
        check(residue)
        if empty is not None:
            same = c.dest.exists() and not any(c.dest.iterdir())
            if c.staged:
                require(same == (not want and point == "done"), "mistaken for a successful empty export")
            else:
                require(same, "start boundary changed")
                print("WARNING: indistinguishable from successful empty export", flush=True)
        left = preserved(residue)
        retry = c.dest
        if residue == c.dest:
            error = attempt(c.dest, c.key, exists=True)
            require(error["error"]["code"] == "already_exists", "no overwrite protection")
            retry = c.base / "new"
        if point != "done":
            require(attempt(retry, c.key)["complete"] and tree(retry) == want, "retry mismatch")
            check(residue, retry)
        left()
        require(refs == c.cli("A", "log")["items"], "versions changed")
        c.verify(old, old_key, want)
        protect()
        observation = "retried same" if retry == c.dest else "retried elsewhere"
        print(action, point, "complete" if point == "done" else observation, flush=True)
        return
    residue = c.residual(point)
    check(residue, c.key)
    files = tree(residue)
    key_len = guarded(c.key).stat().st_size if c.key.exists() else 0
    left = preserved(residue, *([c.key] if key_len else []))
    protect()
    require(refs == c.cli("A", "log")["items"], "versions changed")
    if action == "backup":
        inspect_backup(c, point, residue, files, want)
    else:
        require(not key_len, "unexpected key")
        check_plain(point, files, want)
    public = residue == c.dest
    blocked = public or bool(key_len)
    if blocked:
        error = attempt(c.dest, c.key, exists=True)
        require(error["error"]["code"] == "already_exists", "no overwrite protection")
    if not public:
        new_key = c.base / "new.kr" if key_len else c.key
        require(attempt(c.dest, new_key)["complete"], "retry incomplete")
        if action == "backup":
            c.verify(c.dest, new_key, want)
            if c.staged and point in ("key_half", "key_kept"):
                c.cli(None, "backup", "verify", "--from", residue, "--key-file", new_key, code=4)
        else:
            require(tree(c.dest) == want, "retry mismatch")
    c.verify(old, old_key, want)
    protect()
    left()
    print(action, point, "final" if public else "stage", len(files), "files",
          sum(map(len, files.values())), "bytes; key", key_len,
          "retry", "refused" if public else "new-key" if key_len else "same", flush=True)


def run_groups(work, groups, *, version="012"):
    local_directory(work / "tmp")
    count = 0
    for action, points in groups:
        for point in points:
            with tempfile.TemporaryDirectory(prefix="lab-", dir=work / "tmp") as folder:
                case = Case(work, folder, version)
                print("case", action, point, flush=True)
                if action in ("backup", "restore", "export", "single", "one_export", "empty_export"):
                    output_case(case, action, point)
                else:
                    quarantine_case(case, action, point)
            count += 1
    return count


def check_rescue(c, point, resolve, want, check_state):
    rescue = [*resolve, "--rescue", c.dest]
    release = [*resolve, "--release", c.dest]
    outside = outside_check(c, want)
    c.confirm("B", rescue, point)
    residue = plain_result(c, point, want)
    outside(residue)
    left = preserved(residue)
    check_state(True)
    if residue == c.dest:
        c.cli("B", *rescue, "--preview", code=6)
    else:
        missing = c.cli("B", *release, "--preview", code=1)
        require("confirmation_id" not in missing, "absent destination authorized")
    if point == "done":
        c.cli("B", *release, "--preview")
    else:
        # Before creation of the notice, release still needs all the actual files.
        code = 6 if point == "directory" else 1
        rejected = c.cli("B", *resolve, "--release", residue, "--preview", code=code)
        if code == 1:
            require("未完了" in rejected["error"]["message"], "missing warning on release")
        require("confirmation_id" not in rejected, "incomplete rescue authorized")
        check_state(True)
        retry = c.base / "retried" if residue == c.dest else c.dest
        c.confirm("B", [*resolve, "--rescue", retry])
        require(tree(retry) == want, "repeated rescue incomplete")
        outside(residue, retry)
        checked = c.cli("B", *resolve, "--release", retry, "--preview")
        if point == "all_kept":
            # Separate fixture: reintroduce an incomplete marker between release
            # preview and confirmation, leaving the original failed output intact.
            with (retry / NOTICE).open("xb") as marker:
                marker.write(guarded(c.dest / NOTICE).read_bytes())
            c.cli("B", *resolve, "--release", retry, "--confirm", checked["confirmation_id"], code=1)
            check_state(True)
    left()
    check_state(True)


def quarantine_case(c, action, point):
    c.remote.mkdir()
    c.git("init", "--quiet", "--bare", "--template=", "--object-format=sha1", ".")
    c.register("A", git=True)
    originals = [c.cli("A", "add", "--new", name, "--stdin", data=b"base")["ref"]
                 for name in ("a.md", "b.md")]
    require(c.cli("A", "sync")["sent"] == 2, "initial publication")
    c.register("B", git=True)
    first = c.cli("B", "add", "--to", originals[0], "--stdin", data=b"red")["ref"]
    c.cli("B", "add", "--to", first, "--stdin", data=b"blue")
    c.cli("B", "add", "--to", originals[1], "--stdin", data=b"other")
    chosen, other = [c.confirm("A", ["vault", "purge", "--file", ref])["file_id"]
                     for ref in originals]
    require(c.cli("B", "sync")["sent"] == 0, "pending data published")
    protect = preserved(c.root("A"), c.root("B"), c.vault_key)
    tip = c.git("rev-parse", "--verify", "refs/heads/kakikake-v1")

    def check_state(pending):
        ids = {q["quarantine_id"] for q in c.cli("B", "status")["quarantines"]}
        require(ids == ({chosen, other} if pending else {other}), "unexpected quarantine state")
        protect()

    check_state(True)
    resolve = ["sync", "resolve", chosen]
    rescue = [*resolve, "--rescue", c.dest]
    release = [*resolve, "--release", c.dest]
    want = {"0001-edit.md": b"base\nred", "0002-edit.md": b"base\nred\nblue"}
    require(tree(c.root("B")) == {"a.md": want["0002-edit.md"], "b.md": b"base\nother"},
            "unexpected local bytes")
    if action == "rescue" and not c.legacy:
        check_rescue(c, point, resolve, want, check_state)
        pending = True
        retry = "same" if c.staged and point in BEFORE_NAME else "elsewhere"
        observation = "complete" if point == "done" else "release refused, retried " + retry
    elif action == "rescue":
        c.confirm("B", rescue, point)
        residue = c.residual(point)
        files = tree(residue)
        left = preserved(residue)
        check_plain(point, files, want)
        check_state(True)
        # A partly written rescue must never be accepted as proof of all parts.
        if point in ("half", "first"):
            c.cli("B", *resolve, "--release", residue, "--preview", code=6)
        if point == "published":
            c.cli("B", *rescue, "--preview", code=6)
        else:
            c.confirm("B", rescue)
        require(tree(c.dest) == want, "rescue not recoverable")
        c.cli("B", *release, "--preview")
        check_state(True)
        left()
        pending = True
        observation = f"{len(files)} plaintext file(s), {sum(map(len, files.values()))} bytes"
    else:
        if action == "release":
            c.confirm("B", rescue)
            require(tree(c.dest) == want, "wrong rescue before release")
            protect_rescue = preserved(c.dest)
        args = release if action == "release" else [*resolve, "--discard"]
        c.confirm("B", args, point)
        rolled_back = point != "committed"
        check_state(rolled_back)
        if rolled_back:
            replay = c.base / "recovered"
            c.confirm("B", [*resolve, "--rescue", replay])
            require(tree(replay) == want, "rollback did not retain both edits")
            check_state(True)
            require(c.confirm("B", args)["resolved"], "retry did not resolve")
        c.cli("B", *args, "--preview", code=3)
        c.cli("B", *resolve, "--rescue", c.base / "unexpected", "--preview", code=3)
        check_state(False)
        if action == "release":
            protect_rescue()
        pending = False
        observation = "rolled back, both edits rescued, retried" if rolled_back else "already resolved"
    require(tip == c.git("rev-parse", "--verify", "refs/heads/kakikake-v1"), "remote changed")
    require(c.cli("B", "sync")["sent"] == 0, "unexpected redistribution")
    check_state(pending)
    # An unrelated unresolved edit remains independently recoverable throughout.
    spare = c.base / "independent"
    c.confirm("B", ["sync", "resolve", other, "--rescue", spare])
    require(tree(spare) == {"0001-edit.md": b"base\nother"}, "unrelated edit changed")
    check_state(pending)
    print(action, point, observation, flush=True)


LEGACY_CASES = (("export", TREE), ("backup", TREE + KEY), ("restore", TREE),
                ("rescue", TREE), ("release", TX), ("discard", TX))
OUTPUTS = (("backup", BACKUP), ("single", SINGLE), ("export", PLAIN), ("restore", PLAIN))
QUARANTINE = (("rescue", PLAIN), ("release", TX), ("discard", TX))
EMPTY = BEFORE_NAME + AFTER_NAME + ("all_checked", "all_kept", "done")
MARKED_OUTPUTS = (("one_export", MARKED), ("empty_export", EMPTY), ("export", MARKED),
                  ("restore", MARKED), ("single", SINGLE), ("backup", ARCHIVE))
MARKED_QUARANTINE = (("rescue", MARKED), ("release", TX), ("discard", TX))
GROUPS = {"008": LEGACY_CASES, "009": OUTPUTS + QUARANTINE, "012": MARKED_OUTPUTS + MARKED_QUARANTINE}


def stop_sites(version):
    return {point for _, group in GROUPS[version] for point in group}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=local_directory, help="read-only snapshot with files.sha256")
    parser.add_argument("--sha256", help="expected SHA-256 of the source manifest")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify input and stop sites only (default)")
    mode.add_argument("--run", action="store_true", help="build and run isolated cases")
    args = parser.parse_args()
    if (args.source is None) != (args.sha256 is None):
        parser.error("provide --source and --sha256 together")
    source = local_directory(SOURCE) if args.source is None else args.source
    bundle = BUNDLE if args.sha256 is None else args.sha256.lower()
    if len(bundle) != 64 or any(ch not in "0123456789abcdef" for ch in bundle):
        parser.error("expected the 64 hex digits of the manifest SHA-256")
    sources = snapshot(source, bundle)
    version = edition(sources)
    groups = GROUPS[version]
    patched = instrument(sources)
    points = stop_sites(version)
    cases = sum(len(group) for _, group in groups)
    print("source", bundle, "verified output", version)
    print("checked", len(sources), "files;", len(points), "stop sites;", cases, "cases",
          revision(patched), flush=True)
    if not args.run:
        return
    target = local_directory("target") / "inner-output"
    require(not target.is_relative_to(source), "work area must be outside the source")
    target.mkdir(exist_ok=True)
    work = local_directory(tempfile.mkdtemp(prefix="run-", dir=local_directory(target)))
    require(work.parent == target, "unexpected work directory")
    print("work", work.name, flush=True)
    for directory in ("build", "tmp", "build-home"):
        (work / directory).mkdir()
    build_copy(work, "control", sources)
    build_copy(work, "stops", patched)
    require(sha((work / "control.exe").read_bytes()) != sha((work / "stops.exe").read_bytes()),
            "identical binaries")
    count = run_groups(work, groups, version=version)
    require(snapshot(source, bundle) == sources, "source changed")
    require(snapshot(work / "control", None) == sources and snapshot(work / "stops", None) == patched,
            "test copies changed")
    print("reproduced", count, "isolated observations;",
          {"008": "legacy residuals expected", "009": "unmarked empty start directory observed",
           "012": "notice precedes the final name; no staged memo content"}[version], flush=True)


if __name__ == "__main__":
    main()
