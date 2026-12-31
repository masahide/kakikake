"""Compare two builds on the same synthetic ledgers and check rc3p2 downgrade stops.

The previous ZIP is read-only. All notes, keys, repositories and management
folders are created in a fresh disposable directory, never in an existing trial.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

ZIP = "9a69867dd45ac3aa9ce3fc71e8e8d0568ca84b78c7ebfa0f6d384ea91d8803d3"
EXE = "35d7c96a55b0811aaea38b34edd460b448984a5db1bfb22eb1901eb78c9b5c68"


def require(truth, message):
    if not truth:
        raise AssertionError(message)


def run(base, old, current, compare, mode):
    env = {k: os.environ[k] for k in (
        "PATH", "PATHEXT", "SystemRoot", "SystemDrive", "WINDIR", "COMSPEC",
        "ProgramFiles") if k in os.environ}
    env.update(TEMP=str(base), TMP=str(base), HOME=str(base), USERPROFILE=str(base),
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="NUL", GIT_ALLOW_PROTOCOL="file",
               GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never")
    remote = base / "store.git"
    subprocess.run(["git.exe", "init", "--quiet", "--bare", "--template=",
                    "--object-format=sha1", remote], env=env, check=True, cwd=base, timeout=30)

    def tip():
        return subprocess.check_output(["git.exe", "--git-dir", remote, "rev-parse", "--verify",
                                        "refs/heads/kakikake-v1"], env=env, cwd=base, timeout=30)

    def cli(pc, exe, *args, expected=0):
        root = base / pc
        prefix = [] if args[:2] in (("vault", "init"), ("vault", "join")) else ["--vault", root]
        p = subprocess.run([exe, *prefix, *args, "--json"], cwd=base, input=b"",
                           env=dict(env, KAKIKAKE_HOME=str(base / ("home-" + pc))),
                           capture_output=True, timeout=60)
        data = json.loads(p.stdout)
        require(p.returncode == expected and not p.stderr and data["demo"] is False,
                (mode, pc, args[0], expected, p.returncode, data.get("error", {}).get("code")))
        return data

    comparisons = 0

    def same(pc, *args, expected=0):
        nonlocal comparisons
        data = cli(pc, current, *args, expected=expected)
        if compare:
            before = cli(pc, compare, *args, expected=expected)
            # Free space can change between two unrelated filesystem queries.
            for response in (data, before):
                if "storage" in response:
                    response["storage"]["local"].pop("available_bytes", None)
            require(before == data, (mode, pc, args[0], "changed JSON"))
            comparisons += 1
        return data

    def register(pc, action):
        root = base / pc
        root.mkdir()
        cli(pc, old, "vault", action, root, "--device", pc, "--git", remote,
            "--key-file", base / "test.kr")

    register("A", "init")
    first = cli("A", old, "add", "--new", "note.md", "first")["ref"]
    cli("A", old, "sync")
    register("B", "join")
    second = cli("A", old, "add", "--to", first, "second")["ref"]
    cli("A", old, "sync")
    cli("B", old, "sync")
    cli("A", old, "sync")
    for pc in ("A", "B"):
        require(same(pc, "status")["management_format"] == 1, "format 1")
        same(pc, "show", first)
        same(pc, "show", second)
        same(pc, "log")
        same(pc, "search", "first", "--history")
        same(pc, "status", "--path", "note.md")

    if mode == "prune":
        args = ["vault", "prune", "--shared", "--text-days", "0"]
    else:
        args = ["vault", "purge", "--file", second]
    preview = cli("A", current, *args, "--preview")
    cli("A", old, "status")
    require(same("A", "status")["management_format"] == 1, "no upgrade on preview")
    final = cli("B", old, "add", "--to", second, "offline")["ref"]
    published = cli("A", current, *args, "--confirm", preview["confirmation_id"])
    head = tip()
    if mode == "prune":
        require(preview["older_clients_can_sync"] is False and published["pruned"] == 1, "shared impact")
        cli("A", old, "status", expected=4)
        cli("B", old, "sync", expected=4)
        require(tip() == head, "old client must not publish after pruning")
        require(cli("B", current, "sync")["sent"] == 1, "retain pending offline edit")
        cli("A", current, "sync")
        for pc in ("A", "B"):
            require(same(pc, "status")["management_format"] == 2, "upgraded")
            require(same(pc, "show", first, expected=3)["error"]["code"] == "history_pruned", "old id")
            same(pc, "status", first)
            same(pc, "show", final)
            same(pc, "search", "first", "--history")
            require((base / pc / "note.md").read_bytes() == b"first\nsecond\noffline", "content")
    else:
        require(cli("B", current, "sync")["sent"] == 0, "no redistribution")
        ident = published["file_id"]
        require(same("B", "status")["quarantines"][0]["quarantine_id"] == ident, "quarantine")
        same("B", "sync", "resolve", ident, "--defer")
        same("B", "log")
        args = ["sync", "resolve", ident, "--discard"]
        preview = cli("B", current, *args, "--preview")
        require(preview["requires_updated_reader"] is True, "local impact")
        cli("B", old, "status")
        cli("B", current, *args, "--confirm", preview["confirmation_id"])
        cli("B", old, "status", expected=4)
        require(same("B", "status")["management_format"] == 2, "closed to older client")
        require(not same("B", "status")["quarantines"], "decision kept")
        require(cli("B", current, "sync")["sent"] == 0 and tip() == head, "unpublished")
        require((base / "B" / "note.md").read_bytes() == b"first\nsecond\noffline", "original")
    print(mode, "OK", "equal JSON pairs", comparisons)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous_zip", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--compare", type=Path)
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Windows only")
    require(hashlib.sha256(args.previous_zip.read_bytes()).hexdigest() == ZIP, "unexpected prior ZIP")
    current = args.candidate.resolve(strict=True)
    compare = args.compare.resolve(strict=True) if args.compare else None
    with tempfile.TemporaryDirectory(prefix="kk-vers-") as tmp:
        root = Path(tmp)
        old = root / "rc3p2.exe"
        with zipfile.ZipFile(args.previous_zip) as archive:
            binary = archive.read("kakikake.exe")
        require(hashlib.sha256(binary).hexdigest() == EXE, "unexpected prior executable")
        old.write_bytes(binary)
        for mode in ("prune", "quarantine"):
            base = root / mode
            base.mkdir()
            run(base, old, current, compare, mode)


if __name__ == "__main__":
    main()
