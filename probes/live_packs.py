"""Measure real CLI sync against disposable bare Git and loopback-only GCS."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import random
import shlex
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from time import perf_counter

from pack_store import HEAD, store

BRANCH = "refs/heads/kakikake-v1"


def note(index, edit=False):
    """A fixed mix of common wording and independent variable data, exactly 1 KiB."""
    rng = random.Random(2 * index + int(edit))
    lines = [f"SYNTHETIC-{index:05}\n"]
    while len("".join(lines)) < 1024:
        lines.append(f"Next review {rng.randrange(24):02}:{rng.randrange(60):02}  "
                     f"task {rng.getrandbits(48):012x}  draft {rng.randrange(1000)}\n")
    return "".join(lines).encode()[:1024]


def peak_kib(process):
    if os.name != "nt":
        return None
    # PeakWorkingSetSize from PROCESS_MEMORY_COUNTERS, for the CLI process alone.
    buf = (ctypes.c_size_t * 12)()
    if not ctypes.windll.psapi.GetProcessMemoryInfo(
            ctypes.c_void_p(int(process._handle)), ctypes.byref(buf), ctypes.sizeof(buf)):
        raise ctypes.WinError()
    return buf[8 // ctypes.sizeof(ctypes.c_size_t)] // 1024


def receive_pack(path):
    """Pass the Git client stream through unchanged. Count bytes, never log payloads."""
    with subprocess.Popen(["git", "receive-pack", path], stdin=subprocess.PIPE) as server:
        size = 0

        def forward():
            nonlocal size
            while chunk := os.read(0, 65536):
                size += len(chunk)
                server.stdin.write(chunk)
                server.stdin.flush()
            server.stdin.close()

        Thread(target=forward, daemon=True).start()
        if server.wait(timeout=120):
            raise RuntimeError("receive-pack")
        (Path(path) / "measured").write_text(str(size), encoding="ascii")


class Trial:
    def __init__(self, exe, base, server=None):
        self.exe, self.base, self.server = exe, base, server
        self.env = {k: os.environ[k] for k in (
            "PATH", "PATHEXT", "SystemRoot", "SystemDrive", "WINDIR", "COMSPEC",
            "ProgramFiles") if k in os.environ}
        self.env.update(TEMP=str(base), TMP=str(base), HOME=str(base), USERPROFILE=str(base),
                        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                        GIT_ALLOW_PROTOCOL="file", GIT_TERMINAL_PROMPT="0")
        self.remote = base / "store.git"
        self.mirror = base / "meter.git"
        if server:
            self.args = server.args
        else:
            for path in (self.remote, self.mirror):
                self.git("init", "--bare", "--quiet", "--template=", "--object-format=sha1", path)
            self.args = ["--git", self.remote]

    def git(self, *args):
        return subprocess.check_output(["git", *args], env=self.env, cwd=self.base, timeout=180)

    def traffic(self):
        # Replay the identical commits to a second bare with the same previous tip.
        meter = self.mirror / "measured"
        meter.write_text("0", encoding="ascii")
        cmd = shlex.join([Path(sys.executable).as_posix(), Path(__file__).resolve().as_posix(),
                          "--receive-pack"])
        self.git("--git-dir", self.remote, "push", "--quiet", "--no-verify",
                 "--receive-pack=" + cmd, self.mirror, BRANCH + ":" + BRANCH)
        return int(meter.read_text(encoding="ascii"))

    def snapshot(self):
        if self.server:
            return {n.split("/", 1)[1]: (generation, len(data))
                    for n, (generation, data) in self.server.objects.live.items()}
        tree = self.git("--git-dir", self.remote, "ls-tree", "-rl", BRANCH).decode().splitlines()
        return {parts[4]: (parts[2], int(parts[3])) for parts in map(str.split, tree)}

    def sizes(self):
        return {name: size for name, (_, size) in self.snapshot().items()}

    def start(self, pc, *args, exe=None):
        root = self.base / pc
        if args[0] in ("init", "join"):
            args = ("vault", args[0], root, "--device", pc, "--key-file",
                    self.base / "recovery.kr", *self.args, *args[1:])
        elif args[:3] != ("restore", "--from", "cloud"):
            args = ("--vault", root, *args)
        return subprocess.Popen([exe or self.exe, *args, "--json"], cwd=self.base,
                                env=dict(self.env, KAKIKAKE_HOME=str(self.base / ("home-" + pc))),
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def cli(self, pc, *args, expected=0, **kwargs):
        with self.start(pc, *args, **kwargs) as p:
            stdout, stderr = p.communicate(timeout=3600)
            self.peak = peak_kib(p)
            result = json.loads(stdout)
            assert p.returncode == expected and not stderr and not result["demo"], (
                args[0], p.returncode, result.get("error", {}).get("code"))
            return result

    def history(self, pc, count):
        ids = [item["ref"] for item in self.cli(pc, "log", "--limit", "5000")["items"]]
        assert len(set(ids)) == len(ids) == count
        out = {}
        for i in range(0, len(ids), 100):
            for item in self.cli(pc, "show", *ids[i:i + 100])["items"]:
                out[item["ref"]] = (item["previous_refs"], item["text"])
        assert len(out) == count
        return out

    def run(self, count, baseline):
        self.cli("A", "init")
        if not self.server:
            self.traffic()
        previous = self.snapshot()
        for stage, changes in [("first", count), ("edit", 2), ("noop", 0)]:
            for i in range(changes):
                (self.base / "A" / f"{i:05}.md").write_bytes(note(i, stage == "edit"))
            if self.server:
                self.server.counts.clear()
            start = perf_counter()
            sent = self.cli("A", "sync")["sent"]
            elapsed = perf_counter() - start
            snapshot = self.snapshot()
            sizes = {name: size for name, (_, size) in snapshot.items()}
            assert sent == changes
            assert all(snapshot[k] == previous[k] for k in previous if k != "head" or not sent)
            new = sizes.keys() - previous.keys()
            assert len(new) == (changes if baseline else
                                (changes + 255) // 256), (stage, changes, len(new))
            record = dict(stage=stage, sent=sent, bodies=len(new),
                          new_bytes=sum(sizes[k] for k in new), head_bytes=sizes["head"],
                          seconds=round(elapsed, 3), peak_kib=self.peak)
            if self.server:
                record.update(requests=sum(self.server.counts.values()),
                              operations=dict(self.server.counts))
                assert self.server.counts["POST_body"] == len(new)
            else:
                record["git_push_bytes"] = self.traffic() if sent else 0
            print(json.dumps(record), flush=True)
            previous = snapshot
        history = self.history("A", count + 2)
        assert sum(len(parents) for parents, _ in history.values()) == 2
        if self.server:
            self.server.counts.clear()
        start = perf_counter()
        self.cli("B", "join")
        record = dict(stage="join", seconds=round(perf_counter() - start, 3), peak_kib=self.peak)
        if self.server:
            requests = self.server.counts
            assert requests["GET_body"] == len(sizes) - 1
            record.update(requests=sum(requests.values()), operations=dict(requests))
        print(json.dumps(record), flush=True)
        assert self.history("B", count + 2) == history
        for i in range(count):
            assert (self.base / "B" / f"{i:05}.md").read_bytes() == note(i, i < 2)
        selected = next(ref for ref, (_, text) in history.items() if text.encode() == note(0))
        output = self.base / "one.md"
        self.cli("B", "restore", selected, "--to", output)
        assert output.read_bytes() == note(0)
        if self.server and count >= 3:
            # Only one unchanged, single-version file is in this device's scope.
            exclusions = [part for i in range(count) if i != 2
                          for part in ("--exclude", f"{i:05}.md")]
            self.server.read_sizes.clear()
            self.cli("C", "join", *exclusions)
            assert len(self.server.read_sizes) == 1
            assert (self.base / "C" / "00002.md").read_bytes() == note(2)
            assert len(list((self.base / "C").glob("*.md"))) == 1
            print(json.dumps(dict(stage="one", bytes=self.server.read_sizes[0])), flush=True)
        print("History, originals and single-version restore OK", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("backend", choices=["git", "gcs"])
    parser.add_argument("--count", type=int, default=1000)
    parser.add_argument("--baseline", action="store_true")
    opts = parser.parse_args()
    with TemporaryDirectory(prefix="kk-pack-") as temp, store() as server:
        trial = Trial(opts.executable.resolve(strict=True), Path(temp),
                      server if opts.backend == "gcs" else None)
        trial.run(opts.count, opts.baseline)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--receive-pack"]:
        receive_pack(sys.argv[2])
    else:
        main()
