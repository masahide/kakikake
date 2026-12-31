"""Collect notices for the actual Cargo dependencies and Rust toolchain of a build."""
from collections import defaultdict
from html.parser import HTMLParser
import io
import os
from pathlib import Path, PurePosixPath
import re
import tarfile
import tomllib

from release_assets import TARGETS, digest, require

BASE = Path(__file__).resolve().parents[1]
REGISTRY = "index.crates.io-1949cf8c6b5b557f"
CACHED = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
NO_FILES = {"objc2-core-foundation-0.3.2", "objc2-core-services-0.3.2"}


def checked(data, expected, name):
    require(digest(data) == expected, "SHA-256 mismatch for " + name)
    return data


NAMED = re.compile(r"^(?:licen[cs]es?|copyright|copying|authors|notice[s]?|patents?|unlicense|"
                   r"credits|attributions?|third[-_ ]party[-_ ]notices?)(?:[._ -].*)?$", re.I)
MARK = re.compile(rb"copyright\b|public domain|SPDX-license-identifier|permission (?:is hereby|to use)|"
                  rb"redistribution and use|all rights reserved|licensed under|(?:^| )\(c\) [12]\d{3}", re.I)
COMMENT = re.compile(rb"(?m)^[ \t]*/\*.*?\*/|(?:^[ \t]*(?://|#+(?:[ \t]|$)|@[ \t]|;[ \t]|[Rr][Ee][Mm] )"
                     rb"[^\n]*(?:\n|$))+", re.S)
# These statements are in prose. Keep only the relevant sections, not whole manuals.
PROSE = {
    "inotify-0.11.5": (121, 135), "inotify-sys-0.1.8": (6, 20),
    "notify-8.2.2": (38, 44), "notify-types-2.3.1": (54, 60),
    "regex-1.13.2": (326, 339), "rusqlite-0.44.0": (253, 261),
    "libsqlite3-sys-0.41.0": (253, 261), "rand_core-0.6.4": (75, 81),
    "rustls-webpki-0.103.17": (68, 72), "aws-lc-rs-1.20.0": (267, 269),
    "objc2-core-foundation-0.3.2": (4, 4), "objc2-core-services-0.3.2": (4, 4),
}


def comments(key, path, data):
    """Capture whole source comment blocks, including embedded third-party notices."""
    if key == "ureq-3.6.1" and path == "CONTRIBUTING.md":
        yield f"{path} lines 1-12", b"".join(data.splitlines(True)[:12])
    if path == "README.md" and key in PROSE:
        start, end = PROSE[key]
        yield f"{path} lines {start}-{end}", b"".join(data.splitlines(True)[start-1:end])
    if key in NO_FILES:
        return  # MDItem's copyright field describes user metadata, not its own authors.
    if key.startswith("libsqlite3-sys-") and not path.startswith("sqlite3/"):
        return  # SQLCipher is not the selected bundled SQLite implementation.
    if b"\x00" in data or not MARK.search(data):
        return
    for match in COMMENT.finditer(data):
        block = match[0]
        if MARK.search(block):
            if key.startswith("libsqlite3-sys-"):
                # Retain each dated dedication, stopping before internal implementation notes.
                header = re.split(rb"(?m)^\*{8,}", block)[0]
                require(MARK.findall(block) == MARK.findall(header), "SQLite header changed")
                block = header
            yield f"{path} byte {match.start()}", block


def crate_material(key, package, cache):
    path = cache / (key + ".crate")
    blob = checked(path.read_bytes(), package["checksum"], key)
    docs, statements = {}, {}
    manifest = None
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        for item in archive:
            if not item.isfile():
                continue
            require(item.name.startswith(key + "/"), "archive prefix")
            name = item.name[len(key)+1:]
            data = archive.extractfile(item).read()
            if name == "Cargo.toml":
                manifest = tomllib.loads(data.decode("utf-8"))["package"]
            elif NAMED.match(PurePosixPath(name).name):
                docs[name] = data
            else:
                statements.update(comments(key, name, data))
            if name == "sqlite3/sqlite3.c":
                require(re.search(rb'#define SQLITE_VERSION\s+"3\.55\.0"', data), "SQLite")
            if name == "aws-lc/include/openssl/base.h":
                require(b'#define AWSLC_VERSION_NUMBER_STRING "5.16.0"' in data, "AWS-LC")
            if key == "jiff-tzdb-0.1.10" and name == "tzname.rs":
                require(b'Some(r"2026f")' in data, "tzdb")
    require(manifest and manifest["name"] == package["name"] and manifest["version"] == package["version"],
            "package version")
    require(bool(docs) == (key not in NO_FILES), "unexpected notice file inventory for " + key)
    if key in NO_FILES:
        require(manifest["license"] == "Zlib OR Apache-2.0 OR MIT", "objc2 metadata")
    return manifest["license"], docs, statements


class RustNotices(HTMLParser):
    """Render all text, including closed details, preserving preformatted blocks and links."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []
        self.links = []
        self.blocks = 0

    def handle_starttag(self, tag, attrs):
        if tag == "a":
            self.links.append(dict(attrs)["href"])
        elif tag == "pre":
            self.blocks += 1
        elif tag in {"p", "li", "div", "h1", "h2", "h3", "summary"}:
            self.parts.append("\n")

    def handle_endtag(self, tag):
        if tag == "a":
            self.parts.append(" <" + self.links.pop() + ">")
        if tag in {"pre", "p", "h1", "h2", "h3", "summary"}:
            self.parts.append("\n")

    def handle_data(self, data):
        self.parts.append(data)


def rust_material(root):
    docs = root / "share/doc/rust"
    html = (docs / "COPYRIGHT-library.html").read_bytes()
    parser = RustNotices()
    parser.feed(html.decode("utf-8"))
    parser.close()
    require(parser.blocks > 0 and not parser.links, "Rust library notices")
    yield "share/doc/rust/COPYRIGHT-library.html (plain text with link targets)", "".join(parser.parts).encode()
    # Include the toolchain's reference texts as distributed; the material covers
    # more than these targets. In particular, rust-src supplies additional texts
    # for compiler-builtins, libm, addr2line, object and the unwinder.
    for path in sorted((docs / "licenses").glob("*.txt")):
        yield path.relative_to(root).as_posix(), path.read_bytes()
    source = root / "lib/rustlib/src/rust"
    lock = (source / "library/Cargo.lock").read_bytes()
    names = {x["name"] + "-" + x["version"] for x in tomllib.loads(lock.decode())["package"]}
    for path in sorted((source / "library").rglob("*")):
        if path.is_file() and NAMED.match(path.name):
            rel = path.relative_to(source)
            if rel.parts[1] == "vendor":
                require(rel.parts[2] in names, "rust-src vendor not in lock")
            yield "rust-src/" + rel.as_posix(), path.read_bytes()
    yield "rust-src/src/llvm-project/libunwind/LICENSE.TXT", (source / "src/llvm-project/libunwind/LICENSE.TXT").read_bytes()


def render(locked, roles, rust, cache, intro, rust_intro):
    """Assemble the notice index and texts for the supplied build inputs."""
    # Reuse only byte-identical texts. Each original source gets a reference,
    # including multiple occurrences in a single source file.
    records = {}
    index = []
    metrics = defaultdict(int)

    def add(data):
        data.decode("utf-8")  # No replacement characters on encoding errors.
        require(data and b"\x00" not in data, "invalid notice")
        return records.setdefault(data, f"T{len(records)+1:04d}")

    def entry(items, category):
        for name, data in sorted(items.items()):
            index.append(f"    {add(data)}  {name}")
            metrics[category] += 1

    common = add(rust["share/doc/rust/licenses/Apache-2.0.txt"])
    for key in sorted(roles):
        package = locked[key]
        license_id, docs, extra = crate_material(key, package, cache)
        role = "  ".join(code + "=" + roles[key].get(code, "-") for code, _, _ in TARGETS.values())
        index += ["", key + "    " + role, "    " + license_id,
                  "    https://crates.io/crates/" + package["name"] + "/" + package["version"],
                  "    .crate SHA-256   " + package["checksum"]]
        entry(docs, "crate files")
        if key in NO_FILES:
            index.append(f"    {common}  Apache-2.0 (declared option, common text from Rust)")
            index.append("    No separate license file in this crate. See Cargo.toml and README.md.")
        entry(extra, "embedded notices")

    index += rust_intro
    entry(rust, "rust records")
    output = bytearray(("\n".join(intro + index + ["", "6. 表示本文", ""])).encode("utf-8"))
    for data, ref in records.items():
        output.extend(f"\n===== {ref}    {len(data)} bytes    SHA-256 {digest(data)} =====\n".encode())
        output.extend(data)
        output.extend(b"\n")
    for marker in (b"\\Users\\", b"/Users/", b"/home/", b"\\AppData\\", b".cargo/registry/",
                   str(BASE).encode(), str(Path.home()).encode()):
        require(marker not in output, "possible local build path in notices")
    print("Verified", len(roles), "packages,", dict(metrics), len(records), "unique texts")
    return bytes(output)
