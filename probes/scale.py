"""Count requests and bytes; this is deliberately not a network latency benchmark."""
import json
import os

from model import Version
from objects import Objects
from sync import Peer


class Counted(Objects):
    def __init__(self):
        super().__init__()
        self.gets = self.puts = self.head_writes = 0

    def read(self, name):
        self.gets += 1
        return super().read(name)

    def put(self, name, data, expected):
        self.puts += 1
        self.head_writes += int(name.endswith("/head"))
        return super().put(name, data, expected)


def example_versions():
    versions = [Version("r2", "scratch", "商品名を短くしてみよう".encode(), recorded=1)]
    for i in range(1, 26):
        versions.append(Version(f"v{i}", "scratch", f"review {i}".encode(),
                                (versions[-1].ref,), recorded=i+1))
    versions.extend(Version(f"x{i}", f"other{i}", b"image fixture", name=f"{i}.png",
                            recorded=26+i) for i in range(1, 1001))
    return versions


def trial():
    store = Counted()
    key = os.urandom(32)
    a, b = Peer(store, key, "A"), Peer(store, key, "B")
    a.init()
    versions = example_versions()
    a.batch(versions)
    counts = {"versions": len(versions), "head_updates": store.head_writes - 1,
              "puts_including_empty_slots": store.puts - 1, "gets": store.gets,
              "encrypted_head_bytes": len(store.live[a.head][1])}
    restored = b.receive("scratch")
    if (restored.nodes["r2"] != versions[0] or restored.heads("scratch") != ("v25",)
            or len(b.read().data["files"]) != 1001 or counts["head_updates"] != 1):
        raise RuntimeError("batch did not preserve history")
    return counts


if __name__ == "__main__":
    print(json.dumps(trial(), indent=2))
