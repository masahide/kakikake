"""Loopback-only GCS emulator for the Rust CLI integration tests."""
import http.client
import json
import os
import socket
import subprocess
import sys
import time
import uuid
from contextlib import contextmanager
from pathlib import Path
from urllib.parse import quote, urlencode


class Changed(Exception):
    """The caller's snapshot is stale."""


class Missing(Exception):
    pass


class Loopback:
    """Always use an ephemeral local bucket. No access to real credentials or hosts."""
    def __init__(self, port):
        self.port = port
        self.bucket = "probe-" + uuid.uuid4().hex
        self.base = "/storage/v1/b/" + self.bucket + "/o"

    def _call(self, method, route, data=None, content="application/octet-stream"):
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            connection.request(method, route, data, {"Content-Type": content})
            res = connection.getresponse()
            body = res.read()
            if res.status == 404:
                raise Missing()
            if res.status == 412:
                raise Changed()
            if not 200 <= res.status < 300:
                raise RuntimeError(f"unexpected HTTP {res.status} for {method}")
            return res, body
        finally:
            connection.close()

    def create_bucket(self):
        self._call("POST", "/storage/v1/b?project=probe",
                   json.dumps({"name": self.bucket}).encode(), "application/json")

    def read(self, name):
        res, data = self._call("GET", self.base + "/" + quote(name, safe="") + "?alt=media")
        return int(res.getheader("x-goog-generation")), data

    def put(self, name, data, expected):
        q = urlencode({"uploadType": "media", "name": name, "ifGenerationMatch": expected})
        _, info = self._call("POST", "/upload" + self.base + "?" + q, data)
        return int(json.loads(info)["generation"])

    def list(self, prefix):
        values, query = [], {"prefix": prefix}
        while True:
            _, data = self._call("GET", self.base + "?" + urlencode(query))
            page = json.loads(data)
            values.extend((item["name"], int(item["generation"])) for item in page.get("items", []))
            if not page.get("nextPageToken"):
                return values
            query["pageToken"] = page["nextPageToken"]


SERVER = Path(sys.executable).with_name("fake-gcs-server" + (".exe" if os.name == "nt" else ""))


@contextmanager
def emulator():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    proc = subprocess.Popen([str(SERVER), "-host", "127.0.0.1", "-port", str(port),
                             "-scheme", "http", "-backend", "memory", "-log-level", "error"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    try:
        bucket = Loopback(port)
        for _ in range(100):
            if proc.poll() is not None:
                raise RuntimeError("emulator exited")
            try:
                bucket.create_bucket()
                break
            except ConnectionRefusedError:
                time.sleep(0.05)
        else:
            raise RuntimeError("emulator not ready")
        yield bucket
    finally:
        if proc.poll() is None:
            proc.terminate()
        proc.wait(timeout=10)
