"""Exercise the compiled Windows CLI against a disposable loopback GCS bucket.

Run explicitly after building the release executable. No real bucket, workload
identity, environment credentials or cloud command-line utility is needed.
"""
import argparse
import json
import os
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import tempfile

from objects import SERVER, emulator


PREFIX = "cli/同期/"
NOTE = "資料/計画.md"


def require(value, operation):
    if not value:
        raise AssertionError(operation)


class Client:
    def __init__(self, exe, base, name, server):
        self.exe, self.base = exe, base
        self.root = base / ("ノート " + name)
        self.home = base / ("台帳 " + name)
        self.options = [
            self.root, "--device", name,
            "--gcs", f"gs://{server.bucket}/{PREFIX[:-1]}",
            "--gcs-emulator", f"127.0.0.1:{server.port}",
            "--key-file", base / "recovery.kr",
        ]

    def run(self, *args, text="", expected=0, detached=False):
        env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR", "SystemDrive") if key in os.environ}
        env.update(KAKIKAKE_HOME=str(self.home), TEMP=str(self.base), TMP=str(self.base))
        cmd = [self.exe]
        if not detached and args[:2] not in (("vault", "init"), ("vault", "join")):
            cmd.extend(["--vault", self.root])
        result = subprocess.run(
            [*cmd, *args, "--json"], cwd=self.base, env=env,
            capture_output=True, input=text.encode(), timeout=45,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        doc = json.loads(result.stdout)
        require(result.returncode == expected and not result.stderr,
                (args[0], expected, result.returncode, doc.get("error", {}).get("code")))
        require(doc["schema_version"] == 1 and not doc["demo"], "wrong CLI mode")
        return doc

    def sync(self):
        return self.run("sync")


def run(exe):
    with tempfile.TemporaryDirectory(prefix="kakikake-gcs-") as temp, emulator() as server:
        base = Path(temp)
        a, b, c = [Client(exe, base, name, server) for name in ("自宅", "外出先", "追加")]
        a.run("vault", "init", *a.options)
        first = a.run("add", "--new", NOTE, "--stdin", text="SYNTHETIC_A 最初の一行")["ref"]
        require(a.sync()["sent"] == 1, "initial publish")
        b.run("vault", "join", *b.options)
        require((b.root / NOTE).read_bytes() == (a.root / NOTE).read_bytes(), "join")
        second = b.run("add", "--to", first, "--stdin", text="SYNTHETIC_B 追記")["ref"]
        require(b.sync()["sent"] == 1 and a.sync()["applied"] == 1, "round trip")
        b.sync()
        require(b.run("status", second)["peers"][0]["state"] == "received", "receipt")
        require((b.root / NOTE).read_bytes() == (a.root / NOTE).read_bytes(), "append")
        c.run("vault", "join", *c.options, "--exclude", "資料")
        require(not (c.root / NOTE).exists(), "excluded work file")
        require(c.run("show", second, expected=3)["error"]["code"] == "not_downloaded", "exclusion")
        a.sync()
        b.sync()
        # Both local commits share the same parent. Neither may overwrite the other.
        left = a.run("add", "--to", second, "--stdin", text="SYNTHETIC_left")["ref"]
        right = b.run("add", "--to", second, "--stdin", text="SYNTHETIC_right")["ref"]
        with ThreadPoolExecutor(2) as workers:
            results = list(workers.map(Client.sync, (a, b)))
        require(sum(item["sent"] for item in results) == 2, "two conditional publications")
        for pc, branch in ((a, left), (b, right)):
            require(pc.sync()["conflicts"] == 1, "one conflict")
            require(pc.run("show", branch)["items"][0]["text"] == (pc.root / NOTE).read_text("utf-8"),
                    "original working copy survives")
        conflict = a.run("status")["conflicts"][0]["conflict_id"]
        choice = ["sync", "resolve", conflict, "--use", right]
        token = a.run(*choice, "--preview")["confirmation_id"]
        resolved = a.run(*choice, "--confirm", token)["ref"]
        a.sync()
        b.sync()
        a.sync()
        require(b.run("show", resolved)["items"][0]["text"].endswith("SYNTHETIC_right"), "resolved")
        old = server.list(PREFIX)
        require(len(old) == 6, "five bodies, one catalog, no orphan reservations")
        (a.root / NOTE).write_text("TEST_WITHHOLD_SYNTHETIC", encoding="utf-8")
        require(a.sync()["sent"] == 0 and server.list(PREFIX) == old, "no upload for a held save")
        for name, generation in old:
            version, data = server.read(name)
            require(version == generation and data.startswith(b"KKG1"), "versioned object")
            require(all(marker.encode() not in data and marker not in name
                        for marker in ("SYNTHETIC", "TEST_WITHHOLD", "計画.md", "外出先")), "cleartext")
        # A malformed head must not be treated as an empty bucket.
        head = PREFIX + "head"
        previous, _ = server.read(head)
        pending = b.run("add", "--to", resolved, "--stdin", text="SYNTHETIC_pending")["ref"]
        changed = server.put(head, b"invalid", previous)
        require(b.run("sync", expected=4)["error"]["code"] == "verification_failed", "malformed head")
        require(server.read(head)[0] == changed, "no overwrite after failure")
        require(b.run("show", pending)["items"][0]["text"].endswith("SYNTHETIC_pending"), "offline")
        print("OK: two-way sync, receipts, exclusions, concurrent updates, conflict resolution,"
              " encrypted objects, withheld content and malformed catalog")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    opts = parser.parse_args()
    if os.name != "nt" or not SERVER.is_file():
        parser.error("Use Windows and install fake-gcs-server next to the Python interpreter.")
    run(opts.executable.resolve(strict=True))
