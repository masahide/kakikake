"""専用の一時領域とローカル Git で、自動記録・停止中の未着・再開後の往復を測る。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from release_assets import windows_executable


def check(ok, stage):
    if not ok:
        raise RuntimeError(stage)


def eventually(predicate):
    deadline = time.monotonic() + 100
    while not predicate():
        check(time.monotonic() < deadline, "自動記録の待機時間を超過")
        time.sleep(0.5)


def run(base, exe, seconds):
    env = {k: os.environ[k] for k in (
        "PATH", "PATHEXT", "SystemRoot", "SystemDrive", "WINDIR", "COMSPEC",
        "ProgramFiles") if k in os.environ}
    env.update(TEMP=str(base), TMP=str(base), TMPDIR=str(base), HOME=str(base), USERPROFILE=str(base),
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file",
               GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never")
    if os.name == "posix":
        env["LANG"] = os.environ.get("LANG", "C.UTF-8")
    remote = base / "bare.git"
    subprocess.run(["git.exe" if os.name == "nt" else "git", "init", "--quiet", "--bare", "--template=",
                    "--object-format=sha1", remote], env=env, check=True, cwd=base, timeout=30)
    root = {pc: base / pc for pc in "AB"}

    def cli(pc, *args):
        selection = [] if args[0] == "vault" else ["--vault", root[pc]]
        proc = subprocess.run([exe, *selection, *args, "--json"], cwd=base,
                              env=dict(env, KAKIKAKE_HOME=str(base / ("h" + pc))),
                              capture_output=True, timeout=90)
        data = json.loads(proc.stdout)
        check(proc.returncode == 0 and not proc.stderr and data["schema_version"] == 1,
              f"{pc} {args[0]} {proc.returncode} {data.get('error', {}).get('code')}")
        return data

    def ids(pc):
        return {x["ref"] for x in cli(pc, "log", "--limit", "5000")["items"]}

    def peer_state(pc, ref, peer):
        return next((p["state"] for p in cli(pc, "status", ref)["peers"]
                     if p["device"] == peer), None)

    def start(pc):
        check(cli(pc, "watch", "start")["running"], "起動")
        running.add(pc)

    def stop(pc):
        data = cli(pc, "watch", "stop")
        check(not data["running"] and data["final_scan_complete"], "停止と最終走査")
        running.remove(pc)

    def contains(p, expected):
        try:
            return p.read_bytes() == expected.encode()
        except (PermissionError, FileNotFoundError):
            return False

    for pc, action in zip("AB", ("init", "join")):
        root[pc].mkdir()
        cli(pc, "vault", action, root[pc], "--device", pc, "--git", remote,
            "--key-file", base / "test.key")
    running = set()
    try:
        start("A")
        start("B")
        t0 = time.monotonic()
        a = root["A"] / "朝.md"
        b = root["B"] / "朝.md"
        a.write_bytes("第一稿".encode())
        eventually(lambda: contains(b, "第一稿"))
        first, = ids("B")
        eventually(lambda: peer_state("A", first, "B") == "received")
        stop("B")
        t1 = time.monotonic()
        off = root["B"] / "留守.md"
        off.write_bytes("中間".encode())
        off.write_bytes("停止中の最終稿".encode())
        a.write_bytes("第二稿".encode())
        eventually(lambda: len(ids("A")) == 2)
        second, = ids("A") - {first}
        eventually(lambda: cli("A", "status", second)["cloud"]["state"] == "sent")
        check(peer_state("A", second, "B") == "unconfirmed", "停止中の未着")
        print("initial exchange, stop, pending OK", flush=True)
        while time.monotonic() - t1 < seconds:
            time.sleep(min(600, max(0, seconds - (time.monotonic() - t1))))
            check(cli("A", "watch", "status")["running"], "継続")
            check(not cli("B", "watch", "status")["running"], "停止中")
            check(peer_state("A", second, "B") == "unconfirmed", "未着の維持")
            check(ids("B") == {first} and contains(b, "第一稿"), "停止中のバージョン")
            print("idle seconds", round(time.monotonic() - t1, 1), flush=True)
        start("B")
        eventually(lambda: contains(b, "第二稿") and
                   contains(root["A"] / off.name, "停止中の最終稿"))
        eventually(lambda: peer_state("A", second, "B") == "received")
        last = cli("B", "add", "--to", second, "再開後の追記")["ref"]
        eventually(lambda: contains(a, "第二稿\n再開後の追記"))
        eventually(lambda: peer_state("B", last, "A") == "received")
        stop("A")
        stop("B")
        duration = time.monotonic() - t0
        expected = ids("A")
        check(len(expected) == 4 and ids("B") == expected, "4件のバージョンIDの一致")
        for pc in "AB":
            check(cli(pc, "show", first)["items"][0]["text"] == "第一稿", "初稿の原文")
            start(pc)
            stop(pc)
            check(ids(pc) == expected, "再起動で増減しない")
        print("PASS duration_s", round(duration, 1), "versions", len(expected), flush=True)
    finally:
        for pc in list(running):
            try:
                stop(pc)
            except Exception:
                print("停止の確認が必要", pc, flush=True)
                raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Windows 配布用 ZIP または各 OS の実行ファイル")
    parser.add_argument("--seconds", type=int, required=True, help="B の停止秒数")
    args = parser.parse_args()
    if not 0 <= args.seconds <= 86400:
        parser.error("0 から 86400 秒までを指定")
    with tempfile.TemporaryDirectory(prefix="kk-run-") as tmp:
        base = Path(tmp).resolve(strict=True)
        exe = args.binary.resolve(strict=True)
        if exe.suffix.lower() == ".zip":
            if os.name != "nt":
                parser.error("Unix では展開した実行ファイルを指定")
            binary = windows_executable(exe.read_bytes())
            exe = base / "kakikake.exe"
            exe.write_bytes(binary)
        print("exe SHA-256", hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)
        run(base, exe, args.seconds)


if __name__ == "__main__":
    main()
