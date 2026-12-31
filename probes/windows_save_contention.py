"""Compare a Windows editor's save attempts with and without a running watcher.

Only a disposable, local-only vault is created. The editor opens an existing
file without truncating it. Only Win32 sharing/locking violations are retried,
before writing any bytes. There is no retry in Kakikake on the editor's behalf.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from release_assets import windows_executable


def check(ok, label):
    if not ok:
        raise RuntimeError(label)


def open_writer(path):
    import msvcrt

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD,
                       wintypes.LPVOID, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    # GENERIC_WRITE, share read/write/delete, OPEN_EXISTING. No truncation.
    handle = create(str(path), 0x40000000, 7, None, 3, 0x00200000, None)
    if handle == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_BINARY | os.O_WRONLY)
    except BaseException:
        kernel.CloseHandle(wintypes.HANDLE(handle))
        raise
    return os.fdopen(fd, "wb", buffering=0)


def sample(number):
    return ("write%04d\n" % number + "A" * 4086).encode("ascii")


def save(writer, number):
    writer.seek(0)
    check(writer.write(sample(number)) == 4096, "short write")


def measure(exe, base, mode, n, no_retry):
    base.mkdir()
    notes = base / "work"
    path = notes / "連続保存.md"
    env = {key: os.environ[key] for key in (
        "PATH", "PATHEXT", "SystemRoot", "SystemDrive", "WINDIR", "COMSPEC") if key in os.environ}
    env.update(TEMP=str(base), TMP=str(base), HOME=str(base), USERPROFILE=str(base),
               KAKIKAKE_HOME=str(base / "management"))

    def cli(*args, allowed=(0,)):
        selection = [] if args[0] == "vault" else ["--vault", notes]
        result = subprocess.run([exe, *selection, *args, "--json"], cwd=base, env=env,
                                capture_output=True, timeout=40)
        data = json.loads(result.stdout)
        check(result.returncode in allowed and not result.stderr and data["schema_version"] == 1,
              f"{args[0]} exit {result.returncode}")
        if result.returncode == 8:
            check(data["error"]["code"] == "partial_result", "unreported partial")
        return data

    cli("vault", "init", notes, "--device", "A")
    path.write_bytes(sample(0))
    check(cli("scan")["recorded"] == 1, "baseline")
    retried = errors = partial = 0
    max_wait = 0.0
    # This includes open, write and close but excludes the deliberate sleep.
    # Held-handle saves cannot be compared with reopening the file each time.
    save_ms = []
    active = False
    held = open_writer(path) if mode == "held" else None
    try:
        if mode != "off":
            extra = ["--interval-ms", "100"] if mode == "short" else []
            active = cli("watch", "start", *extra)["running"]
            check(active, "watch start")
        if held:
            cli("search", "write", allowed=(8,))
            partial += 1
            for i in range(1, n + 1):
                save(held, i)
            cli("search", "write", allowed=(8,))
            partial += 1
            held.close()
        else:
            for i in range(1, n + 1):
                begin = time.monotonic()
                busy = False
                while True:
                    try:
                        writer = open_writer(path)
                        break
                    except OSError as exc:
                        if no_retry or exc.winerror not in (32, 33) or time.monotonic() - begin > 2:
                            raise
                        errors += 1
                        if not busy:
                            check(path.read_bytes() == sample(i - 1), "prior save after rejection")
                            retried += 1
                            busy = True
                        time.sleep(0.002)
                if busy:
                    max_wait = max(max_wait, time.monotonic() - begin)
                with writer:
                    save(writer, i)
                save_ms.append((time.monotonic() - begin) * 1000)
                time.sleep(0.005)
        ended = time.monotonic()
        if not active:
            cli("scan")
        while True:
            data = cli("search", "write%04d" % n, allowed=(0, 8))
            if data.get("error"):
                partial += 1
            elif len(data["items"]) == 1:
                break
            check(time.monotonic() - ended < 45, "final save not found")
            time.sleep(0.1)
        latency = time.monotonic() - ended
    finally:
        if held and not held.closed:
            held.close()
        if active:
            result = cli("watch", "stop")
            check(not result["running"] and result["final_scan_complete"], "stop")
            check(not cli("watch", "status")["running"], "still running")
    check(path.read_bytes() == sample(n), "latest bytes")
    records = cli("log", "--limit", "5000")["items"]
    numbers = set()
    for row in records:
        data = cli("show", row["ref"])["items"][0]["text"].encode()
        number = int(data[5:9])
        check(0 <= number <= n and number not in numbers and data == sample(number),
              "incomplete or unexpected record")
        numbers.add(number)
    check({0, n} <= numbers, "first or final version missing")
    save_ms.sort()
    print(json.dumps(dict(mode=mode, saves=n, retry_saves=retried, retry_attempts=errors,
                          longest_retry_ms=round(max_wait * 1000, 2), partial_queries=partial,
                          p99_save_ms=round(save_ms[math.ceil(0.99 * n) - 1], 3) if save_ms else None,
                          longest_save_ms=round(save_ms[-1], 3) if save_ms else None,
                          last_found_s=round(latency, 3), versions=len(numbers))), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--no-retry", action="store_true",
                        help="fail immediately if the editor cannot open the file on its first try")
    args = parser.parse_args()
    check(os.name == "nt", "Windows only")
    raw = args.archive.read_bytes()
    check(hashlib.sha256(raw).hexdigest() == args.sha256.lower(), "archive hash")
    with tempfile.TemporaryDirectory(prefix="kk-save-") as name:
        base = Path(name).resolve(strict=True)
        exe = base / "kakikake.exe"
        exe.write_bytes(windows_executable(raw))
        sha = hashlib.sha256(exe.read_bytes()).hexdigest()
        print("exe SHA-256", sha, flush=True)
        for i, mode in enumerate(("held", "off", "default", "default", "off", "off", "default", "short")):
            measure(exe, base / str(i), mode, 100 if mode == "held" else 1000, args.no_retry)
        check(hashlib.sha256(exe.read_bytes()).hexdigest() == sha, "executable changed")


if __name__ == "__main__":
    main()
