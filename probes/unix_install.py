"""Offline Unix installation and removal regression tests. Use a release archive.

python3 -I -B probes/unix_install.py /path/to/kakikake-v0.1.0-preview.1-<platform>.tar.gz
Each test run creates an owner-only directory. No credentials, sudo or network.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unicodedata


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def run(args, env, *, script=None, success=True, contains=None):
    result = subprocess.run(
        args, env=env, input=script, capture_output=True, timeout=45, check=False
    )
    log = (result.stdout + result.stderr).decode("utf-8", "replace")
    require((result.returncode == 0) == success, f"unexpected exit {result.returncode}: {log}")
    if contains:
        require(contains in log, f"expected {contains!r}: {log}")
    return result.stdout


def check_history(root, binary, env):
    with tempfile.TemporaryDirectory(dir=root) as area:
        notes = Path(area) / "notes"
        notes.mkdir()
        file = notes / "plan.txt"
        local = {**env, "KAKIKAKE_HOME": str(Path(area) / "history")}
        file.write_text("予定\n集合は北口\n", encoding="utf-8")
        run([str(binary), "vault", "init", str(notes), "--device", "Unix",
             "--include-existing"], local)
        file.write_text("予定\n集合は南口\n", encoding="utf-8")
        cli = [str(binary), "--vault", str(notes)]
        run([*cli, "scan"], local)
        data = json.loads(run([*cli, "search", "北口", "--history", "--json"], local))
        ref = data["items"][0]["ref"]
        run([*cli, "show", ref, "--lines", "2-2"], local, contains="2  集合は北口")
        require(file.read_text(encoding="utf-8") == "予定\n集合は南口\n",
                "reading the previous revision changed the file")


def entries(path):
    return {p.name: (p.stat().st_ino, sha256(p.read_bytes()).digest()) for p in path.iterdir()}


def transport(root, env, source, remove, checks):
    """Simulate the HTTPS response in memory, including truncated responses."""
    fixture = env.copy()
    archive = Path(fixture.pop("KAKIKAKE_INSTALL_ARCHIVE"))
    fixture["FIXTURE"] = str(archive)
    base = "https://github.com/masahide/kakikake/releases/download/v0.1.0-preview.1/"
    fixture["EXPECTED"] = base + archive.name
    dest = Path(env["KAKIKAKE_INSTALL_DIR"])
    mock = b"""curl() {
    test "$1 $2 $3 $4 $5 $6" = "-q --proto =https --proto-redir =https -fsSL" || exit 32
    while [ "$#" -gt 2 ] && [ "$1" != -o ]; do shift; done
    [ "$#" = 3 ] && [ "$3" = "$EXPECTED" ] || exit 33
    case "$MODE" in
        missing) return 22 ;;
        partial) printf broken > "$2"; return 18 ;;
        corrupt) printf broken > "$2" ;;
        race) mkdir "$KAKIKAKE_INSTALL_DIR"; cat "$FIXTURE" > "$2" ;;
        ok) cat "$FIXTURE" > "$2" ;;
        *) exit 34 ;;
    esac
}
"""
    require(b"curl -q " in source, "review transport fixture")
    initial = set(root.iterdir())
    for mode, message in [("missing", "Download failed"), ("partial", "Download failed"),
                          ("corrupt", "SHA-256 mismatch"), ("race", "Nothing overwritten"),
                          ("ok", "Installed Kakikake")]:
        run(["/bin/sh"], {**fixture, "MODE": mode}, script=mock + source,
            success=mode == "ok", contains=message)
        if mode == "race":
            dest.rmdir()
        if mode == "ok":
            run(["/bin/sh"], fixture, script=remove, contains="Removed Kakikake")
        require(set(root.iterdir()) == initial, f"leftovers from {mode}")
        checks.append("transport-" + mode)


def check(root, scripts, archive):
    dest = root / "データ専用 Trial"
    binary = dest / "kakikake"
    guide = dest / "README-ja.md"
    notices = dest / "THIRD-PARTY-NOTICES.txt"
    receipt = dest / ".kakikake-preview"
    env = {
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
        "KAKIKAKE_INSTALL_DIR": str(dest),
        "KAKIKAKE_INSTALL_ARCHIVE": str(archive),
        "KAKIKAKE_HOME": str(root / "unused"),
    }
    install = (scripts / "install.sh").read_bytes()
    remove = (scripts / "uninstall.sh").read_bytes()
    require(install.split(b"\ncheck_runtime()")[0] == remove.split(b"\ncheck_idle()")[0],
            "shared checks have diverged")
    checks = []

    def invoke(script, label, text, success=True, **options):
        run(["/bin/sh"], {**env, **options}, script=script, success=success, contains=text)
        checks.append(label)

    def refuse_both(label, **options):
        invoke(install, label + "-install", "Kakikake:", False, **options)
        invoke(remove, label + "-remove", "Kakikake:", False, **options)

    outside = root / "unrelated"
    outside.mkdir()
    note = outside / "notes.md"
    note.write_bytes(b"leave this other file alone")
    original = entries(outside)
    invoke(remove, "absent", "Nothing removed")
    for choice in ("", "relative", str(root / "missing" / "folder"), str(root) + "/../x"):
        refuse_both("invalid-path", KAKIKAKE_INSTALL_DIR=choice)
    refuse_both("existing-data", KAKIKAKE_INSTALL_DIR=str(outside))
    refuse_both("data-dir", KAKIKAKE_HOME=str(outside), KAKIKAKE_INSTALL_DIR=str(outside / "new"))
    alias = root / "alias"
    alias.symlink_to(outside, target_is_directory=True)
    for data in (f"{root}//unrelated", f"{root}/./unrelated", f"{outside}//",
                 f"{outside}/././/", str(alias), str(alias / "new" / "more")):
        refuse_both("aliased-storage", KAKIKAKE_HOME=data, KAKIKAKE_INSTALL_DIR=str(outside / "new"))
    alias.unlink()
    refuse_both("parent-of-data", KAKIKAKE_HOME=str(dest / "records"))
    # Ask the actual filesystem which spellings refer to one folder.
    dest.mkdir()
    aliases = [p for p in (root / dest.name.lower(),
                           root / unicodedata.normalize("NFD", dest.name))
               if p.is_dir() and p.samefile(dest)]
    dest.rmdir()
    for spelling in aliases:
        invoke(install, "future-alias", "Kakikake:", False, KAKIKAKE_HOME=str(spelling / "data"))
    refuse_both("reserved-ledger", KAKIKAKE_INSTALL_DIR=str(root / "vaults-v1"))
    require(entries(outside) == original, "wrote to a management folder")
    dest.symlink_to(outside, target_is_directory=True)
    refuse_both("directory-link")
    refuse_both("ancestor-link", KAKIKAKE_INSTALL_DIR=str(dest / "new"))
    dest.unlink()
    dest.symlink_to(root / "missing")
    refuse_both("broken-link")
    dest.unlink()
    invoke(install, "wrong-archive", "SHA-256 mismatch", False,
           KAKIKAKE_INSTALL_ARCHIVE=str(note))
    invoke(install, "missing-archive", "regular archive", False,
           KAKIKAKE_INSTALL_ARCHIVE=str(root / "missing"))
    invoke(b"uname() { echo unknown; }\n" + install, "unsupported", "Supported targets", False)
    invoke(install[:-len(b"install_preview\n")], "interrupted-script", None)
    require(set(root.iterdir()) == {outside}, "unexpected staging or destination")

    invoke(install, "first", "Installed Kakikake")
    require(set(dest.iterdir()) == {binary, guide, notices, receipt}, "unexpected installation layout")
    installed = entries(dest)
    invoke(install, "same", "already installed")
    run([str(binary), "--help"], env, contains="Kakikake")
    require(not (root / "unused").exists(), "help created a working area")
    check_history(root, binary, env)
    checks.extend(["help", "read-history"])
    require(entries(dest) == installed, "reinstall modified the preview")

    with binary.open("rb"):
        invoke(remove, "in-use", "in use", False)
    for name in (".hidden", "unrelated.txt"):
        extra = dest / name
        extra.write_bytes(b"keep")
        refuse_both("extra")
        require(extra.read_bytes() == b"keep", "extra file lost")
        extra.unlink()
    backup = root / "stored-guide"
    guide.rename(backup)
    refuse_both("missing")
    guide.symlink_to(backup)
    refuse_both("link")
    guide.unlink()
    backup.rename(guide)
    os.link(guide, backup)
    refuse_both("hard-link")
    backup.unlink()
    contents = guide.read_bytes()
    guide.write_bytes(b"changed")
    refuse_both("changed")
    require(guide.read_bytes() == b"changed", "modified guide lost")
    guide.write_bytes(contents)
    contents = notices.read_bytes()
    notices.write_bytes(b"changed")
    refuse_both("changed-notice")
    require(notices.read_bytes() == b"changed", "modified notices lost")
    notices.write_bytes(contents)
    with notices.open("rb"):
        invoke(remove, "notices-in-use", "in use", False)
    refuse_both("overlap-after-install", KAKIKAKE_HOME=str(dest))
    for data in (f"{root}//", f"{root}/./", f"{dest}//", f"{dest}/./records"):
        refuse_both("overlap-alias-after-install", KAKIKAKE_HOME=data)
    invoke(install, "similar-name", "already installed", KAKIKAKE_HOME=str(dest) + "-notes")
    interrupted = root / (".kakikake-removing-" + dest.name)
    for spelling in aliases:
        refuse_both("existing-alias", KAKIKAKE_HOME=str(spelling), KAKIKAKE_INSTALL_DIR=str(dest / "pkg"))
        refuse_both("ancestor-alias", KAKIKAKE_HOME=str(spelling / "records"))
    interrupted.mkdir()
    refuse_both("partial-removal")
    # Simulate termination immediately after the detach step.
    detached = interrupted / dest.name
    dest.rename(detached)
    for spelling in [dest, *aliases]:
        refuse_both("detached-alias", KAKIKAKE_INSTALL_DIR=str(spelling))
        require(not dest.exists() and entries(detached) == installed, "detached files changed")
    detached.rename(dest)
    interrupted.rmdir()
    old = root / "stored-receipt"
    receipt.rename(old)
    refuse_both("unmanaged")
    old.rename(receipt)
    moved = root / "moved"
    dest.rename(moved)
    refuse_both("moved", KAKIKAKE_INSTALL_DIR=str(moved))
    moved.rename(dest)
    invoke(remove[:-len(b"remove_preview\n")], "interrupted-removal-script", None)
    require(entries(dest) == installed, "refused operation modified installed files")
    invoke(remove, "remove", "Removed Kakikake")
    invoke(remove, "again", "Nothing removed")
    require(set(root.iterdir()) == {outside}, "incomplete removal")
    transport(root, env, install, remove, checks)
    require(entries(outside) == original, "unrelated file changed")
    note.unlink()
    outside.rmdir()
    print(f"{len(checks)} passed:", ", ".join(checks))


def check_path(root, scripts, archive, old_install):
    home = root / "ホーム test '[]"
    home.mkdir()
    parent = home / ".kakikake-preview"
    dest = parent / "v0.1.0-preview.1"
    command = parent / "bin" / "kakikake"
    env_file = parent / "env"
    marker = parent / ".kakikake-path"
    bashrc = home / ".bashrc"
    profile = home / ".profile"
    bash_profile = home / ".bash_profile"
    zshrc = home / ".zshrc"
    install = (scripts / "install.sh").read_bytes()
    remove = (scripts / "uninstall.sh").read_bytes()
    immediate = '. "$HOME/.kakikake-preview/env"'
    env = {
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
        "SHELL": "/bin/bash",
        "HOME": str(home),
        "KAKIKAKE_INSTALL_ARCHIVE": str(archive),
        "KAKIKAKE_HOME": str(root / "unused"),
    }
    checks = []

    def invoke(script, label, text="Kakikake:", success=False, **options):
        run(["/bin/sh"], {**env, **options}, script=script, contains=text, success=success)
        checks.append(label)

    def refuse_both(label, **options):
        for script in (install, remove):
            invoke(script, label, **options)

    def shell(args, label, **options):
        run(args, {**env, **options}, contains="vault init")
        checks.append(label)

    show_help = 'cd / && kakikake --help'
    unmodified = b"# No trailing newline"
    bashrc.write_bytes(unmodified)
    bash_profile.write_bytes(b"# bash login\n")
    profile.write_bytes(b"# never touch this\n")
    old_profile = profile.stat().st_ino, profile.read_bytes()
    if old_install:
        original = old_install.read_bytes()
        require(sha256(original).hexdigest() ==
                "31dbcf78ee6f0dfcb147ecf1bf4e897b2a6aef47f70461111d86acc8b5550a4d",
                "expected the original preview.1 installer")
        invoke(original, "old-install", "Installed Kakikake", True)
        previous = entries(dest)
        require(not command.exists(), "old installation unexpectedly on PATH")

    invoke(install, "first-path", immediate, True)
    installed = entries(dest)
    if old_install:
        require(installed == previous, "migration replaced the executable or its receipt")
    require(command.samefile(dest / "kakikake"), "unexpected command")
    require(profile.read_bytes() == b"# never touch this\n", "changed inactive login file")
    require(not zshrc.exists(), "edited unrelated shell")
    files = (bashrc, bash_profile, profile, marker, env_file, command)
    snapshot = [(f.lstat().st_ino, f.stat().st_mtime_ns) for f in files]
    invoke(install, "path-again", immediate, True, PATH=f"{command.parent}:{env['PATH']}")
    require(snapshot == [(f.lstat().st_ino, f.stat().st_mtime_ns) for f in files],
            "idempotent install changed PATH files")
    shell(["/bin/bash", "--noprofile", "--norc", "-c",
           f'{immediate}; first=$PATH; {immediate}; test "$first" = "$PATH" && {show_help}'],
          "immediate")
    shell(["/bin/bash", "--noprofile", "-ic", show_help], "bash-interactive")
    shell(["/bin/bash", "-c", '. "$HOME/.bash_profile"; ' + show_help], "bash-login")
    for item in (command.parent, env_file, bashrc, marker):
        refuse_both("reserved-path", KAKIKAKE_HOME=str(item / "records"))
    for item in (bashrc, marker, env_file):
        before = item.read_bytes()
        item.write_bytes(before + b"# extra\n" if item != bashrc else before.replace(b"PATH", b"changed"))
        changed = item.read_bytes()
        refuse_both("changed-path")
        require(item.read_bytes() == changed, "lost modified PATH file")
        item.write_bytes(before)
    for item in (bashrc, marker, env_file, command):
        saved = root / "away"
        item.rename(saved)
        item.symlink_to(saved)
        refuse_both("linked-path")
        require(item.is_symlink(), "removed a replacement link")
        item.unlink()
        saved.rename(item)
    stop = parent / ".kakikake-path-changing"
    stop.mkdir()
    refuse_both("unfinished-path")
    stop.rmdir()
    require(installed == entries(dest), "PATH checks modified the package")
    tail = b"export EXTRA=1"
    with bash_profile.open("ab") as output:
        output.write(tail)
    invoke(remove, "path-remove", "Removed Kakikake", True, KAKIKAKE_INSTALL_DIR=str(dest))
    require(bashrc.read_bytes() == unmodified, "lost original line ending")
    require(bash_profile.read_bytes() == b"# bash login\n" + tail, "lost later additions")
    require((profile.stat().st_ino, profile.read_bytes()) == old_profile, "modified inactive profile")
    require(not any(parent.iterdir()), "PATH remnants after removal")
    for item in (bashrc, profile, bash_profile):
        item.unlink()
    for item in (command.parent, env_file, bashrc, marker):
        invoke(install, "planned-path-overlap", KAKIKAKE_HOME=str(item / "records"))
    conflict = root / "kakikake"
    conflict.write_bytes(b"#!/bin/sh\nexit 1\n")
    conflict.chmod(0o700)
    invoke(install, "other-command", PATH=f"{root}:{env['PATH']}")
    bashrc.symlink_to(conflict)
    invoke(install, "profile-link")
    bashrc.unlink()
    os.link(conflict, bashrc)
    invoke(install, "profile-hardlink")
    bashrc.unlink()
    require(conflict.read_bytes() == b"#!/bin/sh\nexit 1\n", "changed unrelated file")
    conflict.unlink()
    require(not any(parent.iterdir()), "published despite conflict")
    invoke(install, "unsupported-shell", SHELL="/usr/bin/fish")
    invoke(install, "custom-zdotdir", SHELL="/bin/zsh", ZDOTDIR=str(root))
    # Match macOS head even when the host's GNU head accepts zero.
    bsd_head = b'head() { [ "$1 $2" != "-c 0" ] || return 1; command head "$@"; }\n'
    invoke(install, "path-zsh", immediate, True, SHELL="/bin/zsh")
    require(zshrc.is_file() and not bashrc.exists() and not profile.exists(), "zsh startup files")
    first_line = zshrc.read_bytes()
    invoke(bsd_head + install, "first-line-repeat", immediate, True, SHELL="/bin/zsh")
    require(zshrc.read_bytes() == first_line, "changed first line on reinstall")
    shell(["/bin/sh", "-c", '. "$HOME/.zshrc"; ' + show_help], "zsh-hook-in-sh")
    if Path("/bin/zsh").is_file():
        shell(["/bin/zsh", "-d", "-ic", show_help], "zsh-interactive", SHELL="/bin/zsh")
    with zshrc.open("ab") as output:
        output.write(tail)
    invoke(bsd_head + install, "first-line-repeat-tail", immediate, True, SHELL="/bin/zsh")
    require(zshrc.read_bytes() == first_line + tail, "changed text after first line")
    invoke(bsd_head + remove, "path-zsh-remove", "Removed Kakikake", True)
    require(zshrc.read_bytes() == tail, "lost user's text in new file")
    zshrc.unlink()
    bashrc.write_bytes(b"")
    profile.write_bytes(unmodified)
    invoke(install, "empty-bash", immediate, True)
    invoke(bsd_head + install, "empty-bash-repeat", immediate, True)
    with profile.open("ab") as output:
        output.write(tail)
    invoke(bsd_head + remove, "empty-bash-remove", "Removed Kakikake", True)
    require(bashrc.read_bytes() == b"", "removed an existing empty startup file")
    require(profile.read_bytes() == unmodified + b"\n" + tail, "joined user lines")
    bashrc.unlink()
    profile.unlink()
    invoke(install, "new-bash", immediate, True)
    invoke(bsd_head + install, "new-bash-repeat", immediate, True)
    invoke(bsd_head + remove, "new-bash-remove", "Removed Kakikake", True)
    parent.rmdir()
    home.rmdir()
    print(f"{len(checks)} PATH checks passed:", ", ".join(checks))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--scripts", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--old-install", type=Path, help="original preview.1 install.sh for migration")
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    require(archive.is_file(), "local archive required")
    root = Path(tempfile.mkdtemp(prefix="kakikake-inst-check-")).resolve()
    try:
        check(root, args.scripts.resolve(strict=True), archive)
        check_path(root, args.scripts.resolve(strict=True), archive, args.old_install)
        root.rmdir()
    except BaseException:
        print("Please inspect the dedicated test area:", root)
        raise


if __name__ == "__main__":
    main()
