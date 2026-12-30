"""Encrypted, detached history snapshot. Synthetic small files only."""
import os
import uuid

from model import Box, Graph, Stop, Version, scan


def backup(graph: Graph, box: Box, target):
    allowed = {v.ref for v in graph.nodes.values() if v.visible and scan(v.body, v.name) == "ok"}
    if not allowed:
        raise Stop("nothing_to_backup")
    versions = [graph.publish(ref, allowed).pack() for ref in graph.nodes if ref in allowed]
    # The outer random identifier is the only cleartext field besides a format marker.
    archive_id = uuid.uuid4().hex
    data = {"schema": 1, "versions": versions, "incomplete": len(allowed) != len(graph.nodes)}
    packet = b"KA1" + archive_id.encode("ascii") + box.seal(["backup", archive_id], data)
    with target.open("xb") as f:
        if f.write(packet) != len(packet):
            raise OSError("short_write")
        f.flush()
        os.fsync(f.fileno())
    confirmed, incomplete = verify(box, target)
    if [v.pack() for v in confirmed.nodes.values()] != versions:
        raise Stop("backup_mismatch")
    return incomplete


def verify(box, target):
    packet = target.read_bytes()
    if packet[:3] != b"KA1":
        raise Stop("unsupported_format")
    archive_id = packet[3:35].decode("ascii")
    content = box.open(["backup", archive_id], packet[35:])
    if content["schema"] != 1:
        raise Stop("unsupported_format")
    graph = Graph()
    for item in content["versions"]:
        v = Version.unpack(item)
        if not v.visible or scan(v.body, v.name) != "ok":
            raise Stop("content_withheld")
        graph.add(v)
    return graph, content["incomplete"]


def restore_flat(box, source, empty_root):
    """Exercise no-overwrite file materialization, not device enrollment."""
    from windows_io import components, guarded, write_checked

    graph, incomplete = verify(box, source)
    if any(empty_root.iterdir()):
        raise Stop("not_empty")
    outputs = {}
    for fid in {v.fid for v in graph.nodes.values()}:
        heads = graph.current(fid)
        if len(heads) != 1:
            raise Stop("conflict")
        v = graph.nodes[next(iter(heads))]
        if v.action == "deleted":
            continue
        if len(components(v.name)) != 1 or v.name.casefold() in outputs:
            raise Stop("path_conflict")
        outputs[v.name.casefold()] = v
    # A withheld latest version must never promote an old version to the current file.
    if incomplete:
        raise Stop("incomplete_backup")
    for v in outputs.values():
        with guarded(empty_root, v.name, new=True) as (f, _):
            write_checked(f, b"", v.body, lambda _: None)
    return {v.name: v.ref for v in outputs.values()}
