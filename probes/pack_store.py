"""Loopback JSON API subset for the CLI pack probes. All data stays in memory."""
from collections import Counter
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from threading import Lock, Thread
from urllib.parse import parse_qs, unquote, urlsplit

from objects import Changed, Missing

PREFIX = "pack-test/"
HEAD = PREFIX + "head"


class _Bucket:
    """Keep generation checks and writes atomic for concurrent CLI processes."""
    def __init__(self):
        self.lock = Lock()
        self.live = {}
        self.generation = 0

    def read(self, name):
        with self.lock:
            if name not in self.live:
                raise Missing()
            return self.live[name]

    def put(self, name, data, expected):
        with self.lock:
            if self.live.get(name, (0,))[0] != expected:
                raise Changed()
            self.generation += 1
            self.live[name] = self.generation, data
            return self.generation

    def delete(self, name, expected):
        with self.lock:
            if name not in self.live:
                raise Missing()
            if self.live[name][0] != expected:
                raise Changed()
            del self.live[name]

    def first(self, prefix):
        with self.lock:
            return next(([{"name": n}] for n in self.live if n.startswith(prefix)), [])


@contextmanager
def store():
    objects = _Bucket()

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        disable_nagle_algorithm = True

        def log_message(self, *_):
            pass

        def reply(self, code, data=b"", generation=None):
            if isinstance(data, dict):
                data = json.dumps(data).encode()
            self.send_response(code)
            if generation:
                self.send_header("x-goog-generation", str(generation))
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def request_object(self):
            url = urlsplit(self.path)
            args = {k: v[0] for k, v in parse_qs(url.query).items()}
            base = "/storage/v1/b/" + server.bucket + "/o"
            if "Authorization" in self.headers or "Transfer-Encoding" in self.headers:
                return self.reply(400)
            if self.command == "GET" and url.path == base:
                server.counts["list"] += 1
                return self.reply(200, {"kind": "storage#objects",
                                        "items": objects.first(args["prefix"])})
            if self.command == "POST" and url.path == "/upload" + base:
                name = args["name"]
            elif url.path.startswith(base + "/"):
                name = unquote(url.path[len(base) + 1:])
            else:
                return self.reply(400)
            if not name.startswith(PREFIX):
                return self.reply(400)
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 <= size <= 32 * 1024 * 1024:
                return self.reply(413)
            data = self.rfile.read(size)
            what = "head" if name == HEAD else "body"
            if self.command == "POST" and not data:
                what = "reserve"
            op = self.command + "_" + what
            server.counts[op] += 1
            if server.intercept and server.intercept(self, op, name, data):
                return
            try:
                if self.command == "POST":
                    gen = objects.put(name, data, int(args["ifGenerationMatch"]))
                    if server.after_write and server.after_write(self, op, name, data):
                        return
                    return self.reply(200, {"name": name, "bucket": server.bucket,
                                            "generation": str(gen), "size": str(len(data))})
                gen, data = objects.read(name)
                if "generation" in args and not (
                        str(gen) == args["generation"] == args["ifGenerationMatch"]):
                    return self.reply(412)
                if self.command == "DELETE":
                    objects.delete(name, int(args["ifGenerationMatch"]))
                    return self.reply(204)
                if name != HEAD:
                    server.read_sizes.append(len(data))
                return self.reply(200, data, gen)
            except Changed:
                return self.reply(412)
            except Missing:
                return self.reply(404)

        do_GET = do_POST = do_DELETE = request_object

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.counts = Counter()
        server.read_sizes = []
        server.intercept = server.after_write = None
        server.bucket = "probe-local"
        server.objects = objects
        server.args = ["--gcs", f"gs://{server.bucket}/{PREFIX[:-1]}",
                       "--gcs-emulator", f"127.0.0.1:{server.server_port}"]
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server
        finally:
            server.shutdown()
            worker.join()
