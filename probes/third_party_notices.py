"""Build the M4 Windows / M3 Ubuntu and macOS notices without rebuilding the app.

Run from this repository with Python 3.11+ and the original Windows Rust 1.101.0
toolchain including rust-src and its populated crates.io sparse index. The
fixed source manifests and archives are read from target/inner-review-m{3,4}.
Only target/inner-notices is written. The default is offline. --fetch-unix
permits retrieving the five missing, locked .crate files from static.crates.io.
Use --check to compare an existing file against a new independent extraction.
"""

import argparse
from collections import defaultdict
from hashlib import sha256
from html.parser import HTMLParser
import io
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import tarfile
import tomllib
import urllib.request
import zipfile

BASE = Path(__file__).resolve().parents[1]
WORK = BASE / "target/inner-notices"
OUTPUT = WORK / "THIRD-PARTY-NOTICES.txt"
REGISTRY = "index.crates.io-1949cf8c6b5b557f"
CARGO = WORK / "cargo"
RUST = Path(os.environ.get("RUSTUP_HOME", Path.home() / ".rustup")) / "toolchains/stable-x86_64-pc-windows-msvc"
CACHED = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
RUSTC = "4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25"
LOCK = "74b772a8ebfbac9bada7af74f966db703c4a62ebc6c1c9663c87c3a951234783"
MANIFESTS = {
    "m3": "834ad329e047c7c793569e41481fa62d83f8d209582d10fc3651036c78738a09",
    "m4": "16c72bad2b49bd01b61a0c3a6a342a81cb8ed7ad52de2c154521a41638f0949a",
}
# Target, archive, SHA-256 of archive and executable, expected graph sizes.
BUILDS = {
    "W": ("x86_64-pc-windows-msvc", "kakikake-m4-windows-x64.zip",
          "a77c9ee9560b6d69ebac72d874dd3f97f147aaaf19ce7fe5c8853d91dedfc54b",
          "0c3674c154daae013e3d889bd27e95eb737bd6e478cb364628f1f7d540c1cced", 108, 92),
    "U": ("x86_64-unknown-linux-gnu", "kakikake-m3-ubuntu-x86_64.tar.gz",
          "9380f735fddec7f82a1d959aec7234dff71dc64436b0ac5ddd2df4469c1afb28",
          "234d7da3da26cb913d423b74b67bc59ade3d21142496ba6d52935e920f2667e4", 104, 88),
    "M": ("aarch64-apple-darwin", "kakikake-m3-macos-arm64.tar.gz",
          "df1925db385e688dfd452e14b189861255e8ccecf17907e453c34c1df91a32cd",
          "7831090f051d2ce5c110d1949fe3af61ec8d7e40555a7f4dd6c7ada6236198bc", 103, 87),
}
UNIX = {"inotify-0.11.5", "inotify-sys-0.1.8", "mio-1.2.6",
        "objc2-core-foundation-0.3.2", "objc2-core-services-0.3.2"}
NO_FILES = {key for key in UNIX if key.startswith("objc2-")}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return sha256(data).hexdigest()


def checked(data, expected, name):
    require(digest(data) == expected, "SHA-256 mismatch for " + name)
    return data


def write_input(path, data):
    require(path.is_relative_to(WORK) and path.resolve() == path, "unexpected staging path")
    if path.exists():
        require(path.read_bytes() == data, "staged input differs for " + path.name)
    else:
        path.parent.mkdir(exist_ok=True, parents=True)
        with path.open("xb") as stream:
            stream.write(data)


def fixed_inputs():
    for version, expected in MANIFESTS.items():
        folder = BASE / "target" / ("inner-review-" + version)
        manifest = checked((folder / "files.sha256").read_bytes(), expected, version)
        sums = {line[66:]: line[:64] for line in manifest.decode().splitlines()}
        require(sums["Cargo.lock"] == LOCK, "lock mismatch")
        for name in ("Cargo.lock", "Cargo.toml"):
            data = checked((folder / "source" / name).read_bytes(), sums[name], name)
            write_input(WORK / version / name, data)
        # cargo tree only needs a matching binary target and the two fixed inputs.
        write_input(WORK / version / "src/main.rs", b"")

    for code, (_, name, bundle_hash, exe_hash, _, _) in BUILDS.items():
        folder = BASE / "target" / ("inner-review-m4" if code == "W" else "inner-review-m3")
        buf = io.BytesIO(checked((folder / name).read_bytes(), bundle_hash, name))
        if code == "W":
            with zipfile.ZipFile(buf) as archive:
                require(archive.namelist() == ["kakikake.exe", "README-ja.md"], "ZIP members")
                binary = archive.read("kakikake.exe")
        else:
            with tarfile.open(fileobj=buf, mode="r:gz") as archive:
                require(archive.getnames() == ["kakikake", "README-ja.md"], "tar members")
                binary = archive.extractfile("kakikake").read()
        checked(binary, exe_hash, code)
        require(("/rustc/" + RUSTC).encode() in binary, "unexpected rustc for " + code)
        require(b"3.55.0\x00" in binary, "SQLite version not found in " + code)
        if code == "W":
            check_crt(binary)

    packages = tomllib.loads((WORK / "m3/Cargo.lock").read_text(encoding="utf-8"))["package"]
    locked = {item["name"] + "-" + item["version"]: item for item in packages if "source" in item}
    require(len(locked) == 144 and len(packages) == 145, "unexpected package count")
    return locked


def check_crt(binary):
    # The PDB is local evidence, never distributed. Require an exact match when present.
    path = BASE / "target/inner-static/x86_64-pc-windows-msvc/release/kakikake.pdb"
    if not path.exists():
        print("PDB absent. Using the original recorded M4 CRT observations.")
        return
    pdb = checked(path.read_bytes(), "52dc0c79c98b3cea7f6b405100065b0a7a3f27d7195b46874ca8bb90dbf2593f", "M4 PDB")
    pos = binary.index(b"RSDS") + 4
    require(binary[pos+16:pos+20] + binary[pos:pos+16] in pdb, "M4 PDB age/GUID")
    for name, version in (("libcmt", "14.44.35207"), ("libvcruntime", "14.44.35207"),
                          ("libucrt", "10.0.26100.0")):
        pattern = rb"([0-9]+\.[0-9]+\.[0-9.]+)[\\/](?:lib[\\/])?(?:ucrt[\\/])?x64[\\/]"
        require(set(re.findall(pattern + name.encode() + rb"\.lib", pdb, re.I)) == {version.encode()},
                "M4 CRT version mismatch for " + name)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        raise ValueError("unexpected redirect from static.crates.io")


def stage_registry(locked, fetch):
    def copy_index(name):
        rel = Path("index") / REGISTRY / name
        dst = CARGO / "registry" / rel
        if not dst.exists():
            write_input(dst, (CACHED / rel).read_bytes())

    copy_index("config.json")
    for key, item in locked.items():
        require(item["source"] == "registry+https://github.com/rust-lang/crates.io-index", "source")
        name = item["name"]
        prefix = (str(len(name)) if len(name) < 3 else "3/" + name[0] if len(name) == 3
                  else name[:2] + "/" + name[2:4])
        copy_index(".cache/" + prefix + "/" + name)
        rel = Path("cache") / REGISTRY / (key + ".crate")
        dst = CARGO / "registry" / rel
        if dst.exists():
            data = dst.read_bytes()
        elif (CACHED / rel).exists():
            data = (CACHED / rel).read_bytes()
        elif key in UNIX and fetch:
            url = "https://static.crates.io/crates/" + name + "/" + key + ".crate"
            opener = urllib.request.build_opener(NoRedirect(), urllib.request.ProxyHandler({}))
            with opener.open(url, timeout=30) as reply:
                data = reply.read(8 * 1024 * 1024)
        elif key in UNIX:
            raise ValueError("missing " + key + ", use --fetch-unix to get the locked package")
        else:
            continue  # cargo tree --frozen fails on any required missing dependency.
        write_input(dst, checked(data, item["checksum"], key))


def dependency_graph(locked):
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "SystemDrive", "COMSPEC", "PATHEXT")
           if k in os.environ}
    env.update(CARGO_HOME=str(CARGO), CARGO_NET_OFFLINE="true", TEMP=str(WORK), TMP=str(WORK),
               PATH=str(RUST / "bin") + os.pathsep + str(Path(env["SystemRoot"]) / "system32"),
               RUSTC=str(RUST / "bin/rustc.exe"))

    def run(*args, cwd=WORK):
        return subprocess.run(args, cwd=cwd, env=env, stdout=subprocess.PIPE, check=True,
                              timeout=90).stdout.decode("utf-8")

    require("commit-hash: " + RUSTC in run(RUST / "bin/rustc.exe", "-Vv"), "rustc version")
    require(run(RUST / "bin/cargo.exe", "-V").startswith("cargo 1.101.0 "), "cargo version")
    roles = defaultdict(dict)
    for code, (triple, _, _, _, full, regular) in BUILDS.items():
        def tree(edges):
            output = run(RUST / "bin/cargo.exe", "tree", "--frozen", "--target", triple,
                         "--edges", edges, "--prefix", "none", "--format", "{p}", "--charset", "ascii",
                         cwd=WORK / ("m4" if code == "W" else "m3"))
            return {name + "-" + version for name, version in re.findall(r"(?m)^(\S+) v(\S+)", output)
                    if name != "kakikake"}

        all_deps = tree("normal,build")
        normal = tree("normal,no-proc-macro")
        require(normal <= all_deps <= locked.keys(), "unlocked dependency")
        require((len(all_deps), len(normal)) == (full, regular), "graph count for " + code)
        for key in all_deps:
            roles[key][code] = "N" if key in normal else "B"
    require(len(roles) == 116 and sum("N" in r.values() for r in roles.values()) == 100, "graph union")
    return roles

# Standalone files and separately identified notices embedded in source comments.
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


def rust_material(root=None):
    historical = root is None
    root = RUST if historical else root
    docs = root / "share/doc/rust"
    html = (docs / "COPYRIGHT-library.html").read_bytes()
    if historical:
        checked(html, "6ff267b906703be75054cd9148037ad347f3afa78f189108e60bd9933a0e3766", "Rust library")
    parser = RustNotices()
    parser.feed(html.decode("utf-8"))
    parser.close()
    require(parser.blocks > 0 and not parser.links, "Rust library notices")
    if historical:
        require(parser.blocks == 446, "unexpected historical Rust library notices")
    yield "share/doc/rust/COPYRIGHT-library.html (plain text with link targets)", "".join(parser.parts).encode()
    # Include the toolchain's reference texts as distributed; the material covers
    # more than these targets. In particular, rust-src supplies additional texts
    # for compiler-builtins, libm, addr2line, object and the unwinder.
    for path in sorted((docs / "licenses").glob("*.txt")):
        yield path.relative_to(root).as_posix(), path.read_bytes()
    source = root / "lib/rustlib/src/rust"
    lock = (source / "library/Cargo.lock").read_bytes()
    if historical:
        checked(lock, "e3007071f73ee4fddcf817e4a19c1ecea766b590c9a5469980341aa79473914e", "rust-src lock")
    names = {x["name"] + "-" + x["version"] for x in tomllib.loads(lock.decode())["package"]}
    for path in sorted((source / "library").rglob("*")):
        if path.is_file() and NAMED.match(path.name):
            rel = path.relative_to(source)
            if rel.parts[1] == "vendor":
                require(rel.parts[2] in names, "rust-src vendor not in lock")
            yield "rust-src/" + rel.as_posix(), path.read_bytes()
    yield "rust-src/src/llvm-project/libunwind/LICENSE.TXT", (source / "src/llvm-project/libunwind/LICENSE.TXT").read_bytes()


def generate(locked, roles):
    rust = dict(rust_material())
    apache = "share/doc/rust/licenses/Apache-2.0.txt"
    require(apache in rust and len(rust) == 91, "incomplete Rust notices")
    require(all(any(x in path for path in rust) for x in
                ["addr2line-0.27.1/", "object-0.39.1/", "compiler-builtins/", "libunwind/"]),
            "missing rust-src supplement")
    intro = [
        "Kakikake   |   THIRD-PARTY NOTICES",
        "Windows M4 / Ubuntu M3 / macOS M3",
        "",
        "この資料は以下の固定アーカイブと一緒に保管してください。",
        "第三者の表示を収録しています。Kakikake 本体の利用許諾は定めません。",
        "",
        "1. 対象のアーカイブと実行物",
    ]
    for code, (triple, name, archive, binary, full, normal) in BUILDS.items():
        intro += ["", f"{code}   {name}   ({triple})", "    Archive SHA-256   " + archive,
                  "    Binary SHA-256    " + binary, f"    Normal {normal}    Build only {full-normal}"]
    intro += [
        "",
        "Cargo.lock SHA-256    " + LOCK,
        "Rust 1.101.0          " + RUSTC,
        "",
        "2. 収録範囲と読み方",
        "",
        "W は Windows、U は Ubuntu、M は macOS を表します。",
        "各列の N は通常の依存関係、B はビルド時のみの依存関係や手続きマクロ、",
        "ハイフンは対象外です。固定したマニフェストとロックファイルから Windows 上で",
        "Cargo の対象別依存関係を再現しました。最終実行物に残る関数の一覧ではありません。",
        "同じ版はまとめて数え、通常の依存関係が100件、ビルド時のみが16件です。",
        "開発用テストや他の対象のためだけにロックされた28件はこの一覧に含めていません。",
        "",
        "各パッケージには crates.io の版、配布ファイルの SHA-256、Cargo.toml にある",
        "ライセンス表記を載せました。T で始まる番号は後半の本文を参照します。",
        "同一バイト列は一度だけ掲載し、元ファイル名を索引に記しています。",
        "byte は元ファイル先頭からのバイト位置、lines は先頭を1とする行番号です。",
        "単独の表示ファイルに加え、ソース中の権利表示や付属資料の該当箇所も収録しました。",
        "",
        "3. ネイティブ資材とデータ",
        "",
        "全対象   libsqlite3-sys 0.41.0 が同梱する SQLite 3.55.0 (sqlite3/)",
        "全対象   aws-lc-sys 0.48.0 が同梱する AWS-LC 5.16.0 (aws-lc/、Fiat を含む)",
        "全対象   webpki-roots 1.0.12。データの表示は同パッケージの LICENSE を参照。",
        "Windows  jiff-tzdb 0.1.10 のタイムゾーンデータ 2026f",
        "Windows  MSVC 14.44.35207 (libcmt.lib、libvcruntime.lib) および",
        "         Windows SDK 10.0.26100.0 (libucrt.lib) の静的ランタイムを使用。",
        "         Microsoft 製品の契約文書はこの資料に含めていません。",
        "各 OS に備わる別配布のシステムライブラリやフレームワークは対象外です。",
        "",
        "4. アプリケーションの依存パッケージ",
    ]
    rust_intro = [
        "",
        "5. Rust 標準ライブラリ",
        "",
        "Rust 1.101.0 の COPYRIGHT-library.html の全文をリンク先を含めてテキスト化し、",
        "同版のライセンス文書と rust-src 内の表示を補いました。公式資料には、他の対象や",
        "ビルド用の資材など今回の実行物に含まれない項目も掲載されています。",
        "Rust の依存関係の版とアプリケーション側の版は個別に記載しています。",
        "https://static.rust-lang.org/dist/channel-rust-1.101.0.toml",
        "COPYRIGHT-library.html SHA-256    6ff267b906703be75054cd9148037ad347f3afa78f189108e60bd9933a0e3766",
        "",
    ]
    return render(locked, roles, rust, CARGO / "registry/cache" / REGISTRY, intro, rust_intro)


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
        role = "  ".join(code + "=" + roles[key].get(code, "-") for code in BUILDS)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare against the existing file")
    parser.add_argument("--fetch-unix", action="store_true", help="allow five locked downloads")
    args = parser.parse_args()
    require(WORK.resolve() == WORK and OUTPUT.resolve() == OUTPUT, "unexpected work directory")
    locked = fixed_inputs()
    stage_registry(locked, args.fetch_unix)
    roles = dependency_graph(locked)
    result = generate(locked, roles)
    if args.check:
        require(OUTPUT.read_bytes() == result, "existing notices differ")
    else:
        with OUTPUT.open("wb") as stream:
            stream.write(result)
        require(OUTPUT.read_bytes() == result, "written notices differ")
    print(OUTPUT.name, len(result), "bytes, SHA-256", digest(result))


if __name__ == "__main__":
    main()
