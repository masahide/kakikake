"""Windows CLI recovery with a disposable in-memory backend and two HTTP failures.

Both listeners bind to IPv4 loopback. The only upstream is the one bucket created
by objects.emulator for this run. No cloud credentials or cloud service are used.
"""
import argparse
from contextlib import contextmanager
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

from live_gcs import Client, NOTE, PREFIX, SERVER, emulator, require


@contextmanager
def controlled(bucket):
    """Return a test endpoint able to fail exactly the next selected upload."""

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, code, payload=b"", headers=()):
            self.send_response(code)
            for key, value in headers:
                if key.lower() in {"content-type", "x-goog-generation"}:
                    self.send_header(key, value)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def endpoint(self):
            parsed = urlsplit(self.path)
            upload = self.command == "POST"
            if parsed.scheme or parsed.netloc or "Authorization" in self.headers:
                return self.reply(400)
            if upload:
                if parsed.path != "/upload" + bucket.base:
                    return self.reply(400)
            elif parsed.path != bucket.base and not parsed.path.startswith(bucket.base + "/"):
                return self.reply(400)
            size = int(self.headers.get("Content-Length", 0))
            if not 0 <= size <= 1024 * 1024 or "Transfer-Encoding" in self.headers:
                return self.reply(413)
            data = self.rfile.read(size)
            if len(data) != size:
                return self.reply(400)
            is_head = upload and parse_qs(parsed.query).get("name") == [PREFIX + "head"]
            if upload and not is_head and self.server.fault == "full":
                self.server.fault = None
                return self.reply(507)
            conn = HTTPConnection("127.0.0.1", bucket.port, timeout=5)
            try:
                headers = {"Content-Type": "application/octet-stream"}
                conn.request(self.command, self.path, data if upload else None, headers)
                response = conn.getresponse()
                body = response.read()
                if is_head and self.server.fault == "after_publish" and 200 <= response.status < 300:
                    self.server.fault = None
                    return self.reply(503)
                self.reply(response.status, body, response.getheaders())
            finally:
                conn.close()

        do_GET = do_POST = do_DELETE = endpoint

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.bucket = bucket.bucket
        server.port = server.server_port
        server.fault = None
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server
            require(server.fault is None, "a fault did not run")
        finally:
            server.shutdown()
            worker.join()


def confirm(client, args, *, expected=0):
    preview = client.run(*args, "--preview")
    return client.run(*args, "--confirm", preview["confirmation_id"], expected=expected)


def readonly_restore(exe, base, server, store, name, expected_bytes, *, pruned=False):
    fresh = Client(exe, base, name, server)
    out = base / ("復元 " + name)
    args = ["restore", "--from", "cloud", "--to", out, "--key-file", base / "recovery.kr",
            "--gcs", f"gs://{server.bucket}/{PREFIX[:-1]}", "--gcs-emulator", f"127.0.0.1:{server.port}"]
    before = store.list(PREFIX)
    bad = fresh.run(*args[:-1], "127.0.0.1:0", detached=True, expected=2)
    require(bad["error"]["code"] == "invalid_argument" and not out.exists(), "invalid emulator")
    result = fresh.run(*args, "--history", detached=True, expected=8 if pruned else 0)
    require(not result["sync_started"] and store.list(PREFIX) == before, "no writes by restore")
    require(not fresh.root.exists() and not any(len(p.name) == 64 for p in
            (fresh.home / "vaults-v1").iterdir()), "restore must not register a new device")
    if expected_bytes is None:
        require(not result["items"] and not (out / NOTE).exists(), "stopped data is absent")
    else:
        require((out / NOTE).read_bytes() == expected_bytes, "standalone restore")
        if pruned:
            require(result["omissions"]["history_pruned"] == 1 and not result["complete"], "pruned gap")
        else:
            require(len(result["items"]) == 2 and result["complete"], "two stored versions")


def run(exe):
    with tempfile.TemporaryDirectory(prefix="kk-fault-") as temp, emulator() as store, controlled(store) as server:
        base = Path(temp)
        a, b, c = [Client(exe, base, name, server) for name in ("甲", "乙", "丙")]
        a.run("vault", "init", *a.options)
        before = store.list(PREFIX)
        first = a.run("add", "--new", NOTE, "--stdin", text="SYNTHETIC_first")["ref"]
        server.fault = "full"
        require(a.run("sync", expected=7)["error"]["code"] == "quota_exceeded", "507")
        status = a.run("status")
        require(server.fault is None and status["sync_stop"]["reason"] == "cloud_full"
                and status["next_steps"], "quota diagnosis")
        require(store.list(PREFIX) == before and (a.root / NOTE).read_bytes() == b"SYNTHETIC_first",
                "full store must leave the original local")
        require(a.sync()["sent"] == 1 and a.run("status")["sync_stop"] is None, "quota recovery")
        b.run("vault", "join", *b.options)
        a.sync()
        second = a.run("add", "--to", first, "--stdin", text="SYNTHETIC_second")["ref"]
        server.fault = "after_publish"
        require(a.run("sync", expected=7)["error"]["code"] == "sync_unavailable", "503 after publish")
        since = store.list(PREFIX)
        require(server.fault is None and len(since) == 3, "one publication at the backend")
        require(a.sync()["sent"] == 0 and store.list(PREFIX) == since, "no duplicate publication")
        require(b.sync()["received"] == 1, "one downloaded version")
        a.sync()
        content = b"SYNTHETIC_first\nSYNTHETIC_second"
        require((b.root / NOTE).read_bytes() == content, "recovered content")
        readonly_restore(exe, base, server, store, "未登録1", content)

        args = ["vault", "prune", "--shared", "--text-days", "0"]
        prior_objects = {item for item in store.list(PREFIX) if item[0] != PREFIX + "head"}
        server.fault = "after_publish"
        require(confirm(a, args, expected=7)["error"]["code"] == "sync_unavailable", "prune response lost")
        require(server.fault is None, "prune committed before response loss")
        a.sync()
        b.sync()
        c.run("vault", "join", *c.options)
        for pc in (a, b, c):
            require(pc.run("show", first, expected=3)["error"]["code"] == "history_pruned", "pruned")
            require((pc.root / NOTE).read_bytes() == content, "kept version")
            storage = pc.run("status")["storage"]["cloud"]
            require(storage["reclaimable_bytes"] is None and storage["reason"] == "gcs_retention_unverified",
                    "unknown physical reclamation")
        require(prior_objects.issubset(store.list(PREFIX)), "older GCS bodies may still be retained")
        readonly_restore(exe, base, server, store, "未登録2", content, pruned=True)

        a.sync()
        b.run("add", "--to", second, "--stdin", text="SYNTHETIC_offline")
        server.fault = "after_publish"
        stopped = confirm(a, ["vault", "purge", "--file", second], expected=7)
        require(server.fault is None and stopped["error"]["code"] == "sync_unavailable", "purge response lost")
        require("stop_unconfirmed" in a.run("status")["erasure"]["reasons"], "unconfirmed stop")
        a.sync()
        require(b.sync()["sent"] == 0, "no republication after stop")
        status = b.run("status")
        reasons = set(status["erasure"]["reasons"])
        require(status["erasure"]["erased"] is False and {
            "device_erasure_unverified", "gcs_objects_unverified", "gcs_generations_unverified",
            "gcs_retention_unverified", "quarantine_pending"
        } <= reasons, "limits to erasure")
        quarantine = status["quarantines"][0]["quarantine_id"]
        new = base / "救出"
        result = confirm(b, ["sync", "resolve", quarantine, "--rescue", new])
        require((new / result["items"][0]["output"]).read_bytes() == content + b"\nSYNTHETIC_offline",
                "saved offline edit")
        require(confirm(b, ["sync", "resolve", quarantine, "--release", new])["resolved"], "release")
        require("quarantine_pending" not in b.run("status")["erasure"]["reasons"], "released on one PC")
        require(prior_objects.issubset(store.list(PREFIX)), "purge did not erase old objects")
        readonly_restore(exe, base, server, store, "未登録3", None)
        print("OK: quota recovery, lost sync/prune/stop replies, no duplicate, retained objects,"
              " no redistribution, offline rescue, read-only restore before and after pruning and stop."
              " Loopback only.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    opts = parser.parse_args()
    if os.name != "nt" or not SERVER.is_file():
        parser.error("Use Windows and install fake-gcs-server next to the Python interpreter.")
    run(opts.executable.resolve(strict=True))
