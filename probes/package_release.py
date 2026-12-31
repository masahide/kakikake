"""Assemble new release files from tested native builds. Never publish or tag."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import struct
import tomllib

from build_release import ROOT, TARGETS, output, source_info
import release_assets as assets
from release_assets import NOTICES, check_path, checksums, digest, pack, require
import third_party_notices as notices
from unix_trial import architecture


def check_binary(data, suffix):
    if suffix.endswith(".zip"):
        require(data.startswith(b"MZ") and len(data) >= 64, "expected Windows executable")
        offset = struct.unpack_from("<I", data, 60)[0]
        require(data[offset:offset + 6] == b"PE\0\0\x64\x86", "expected Windows x64")
    else:
        require(len(data) >= 20 and architecture(data) + ".tar.gz" == suffix,
                "wrong Unix executable architecture")


def read_builds(folder, info):
    binaries = {}
    roles = defaultdict(dict)
    for target, (code, exe, suffix) in TARGETS.items():
        directory = folder / ("build-" + target)
        check_path(directory, directory=True)
        check_path(directory / "build.json")
        check_path(directory / exe)
        build = json.loads((directory / "build.json").read_bytes())
        require(build["target"] == target and all(build[k] == v for k, v in info.items()),
                "different source, toolchain, version or target in " + target)
        data = (directory / exe).read_bytes()
        require(build["sha256"] == digest(data), "executable changed for " + target)
        check_binary(data, suffix)
        binaries[suffix] = data
        require(build["dependencies"], "empty dependency graph")
        for key, role in build["dependencies"].items():
            require(role in ("N", "B"), "invalid dependency role")
            roles[key][code] = role
    return binaries, roles


def third_party(info, binaries, roles):
    packages = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    locked = {p["name"] + "-" + p["version"]: p for p in packages if "source" in p}
    require(roles.keys() <= locked.keys() and all(
        locked[k]["source"] == "registry+https://github.com/rust-lang/crates.io-index"
        for k in roles), "expected locked crates.io dependencies")
    rust = dict(notices.rust_material(Path(output("rustc", "--print", "sysroot"))))
    intro = [
        "Kakikake " + info["version"] + "   |   THIRD-PARTY NOTICES",
        "Commit " + info["commit"], "Cargo.lock SHA-256 " + info["lock"], "",
        "1. 対象と実行ファイルの SHA-256",
    ]
    for target, (code, _, suffix) in TARGETS.items():
        intro.append(f"{code}  {target}  {digest(binaries[suffix])}")
    intro += [
        "", "2. 一覧の見方",
        "N は通常の依存関係、B はビルド時のみ、ハイフンは対象外です。",
        "T で始まる番号は末尾の本文を参照します。同一の本文はまとめています。",
        "", "3. 同梱ライブラリ",
        "SQLite は libsqlite3-sys、AWS-LC は aws-lc-sys の各項目を参照してください。",
        "", "4. アプリケーションの依存パッケージ",
    ]
    rust_intro = ["", "5. Rust 標準ライブラリ", f"Rust {info['rust']}   {info['rustc']}", ""]
    return notices.render(locked, roles, rust, notices.CACHED / "cache" / notices.REGISTRY,
                          intro, rust_intro)


def guide(info):
    url = f"https://github.com/masahide/kakikake/tree/{info['commit']}/docs/guide"
    help_text = (ROOT / "src/live/help.txt").read_text(encoding="utf-8").strip()
    return (f"# Kakikake {info['version']}\n\n[ユーザーガイド]({url})\n\n"
            f"```text\n{help_text}\n```\n").encode()


def replace_one(script, pattern, replacement):
    updated, count = re.subn(pattern, lambda _: replacement, script, flags=re.MULTILINE)
    require(count == 1, "missing or duplicate installer setting " + pattern)
    return updated


def scripts(version, binaries, archives, manual, licenses):
    # Only replace release fields. Never edit the installers served from main.
    result = {}
    base = "https://github.com/masahide/kakikake/releases/download/"
    for name in assets.scripts_for(True) + assets.scripts_for(False):
        check_path(ROOT / name)
        script = (ROOT / name).read_bytes().decode("utf-8")
        require("\r" not in script, "expected LF in " + name)
        if name.endswith(".ps1"):
            suffix = "windows-x64.zip"
            script = replace_one(script, r"\A# Windows [^\n]+\n# Kakikake [^\n]+",
                                 f"# Windows {name} for Kakikake {version}.\n# Kakikake {version} / Windows x64.")
            script = replace_one(script, r"^    \$version = '[^']+'$", f"    $version = '{version}'")
            for key, data in (("README-ja.md", manual), (NOTICES, licenses), ("kakikake.exe", binaries[suffix])):
                script = replace_one(script, rf"^        '{re.escape(key)}' = '[0-9a-f]{{64}}'$",
                                     f"        '{key}' = '{digest(data)}'")
            if name == "install.ps1":
                script = replace_one(script, r"^    \$archiveHash = '[0-9a-f]{64}'$",
                                     f"    $archiveHash = '{digest(archives[suffix])}'")
                script = replace_one(script, r"^            \$uri = \[uri\]'[^']+'$",
                                     f"            $uri = [uri]'{base}{version}/kakikake-{version}-{suffix}'")
            script = script.replace("Kakikake M4 ", "Kakikake ").replace(" (M4)", "")
            script = script.replace("M4 ZIP", "ZIP").replace("the isolated PowerShell 7 trial", "usage instructions")
        else:
            script = replace_one(script, r"\A#!/bin/sh\n# Kakikake [^\n]+",
                                 f"#!/bin/sh\n# Kakikake {version}. Run in a fresh sh, never source this file.")
            script = replace_one(script, r"^version=v[^\n]+$", "version=" + version)
            for key, data in (("notice_sha", licenses), ("guide_sha", manual)):
                script = replace_one(script, rf"^{key}=[0-9a-f]{{64}}$", f"{key}={digest(data)}")
            for suffix in ("ubuntu-x86_64.tar.gz", "macos-arm64.tar.gz"):
                asset = "            asset=kakikake-$version-" + suffix
                script = replace_one(script, "^" + re.escape(asset) +
                                     r"\n            archive_sha=[0-9a-f]{64}\n            binary_sha=[0-9a-f]{64}$",
                                     f"{asset}\n            archive_sha={digest(archives[suffix])}"
                                     f"\n            binary_sha={digest(binaries[suffix])}")
            if name == "install.sh":
                require("url=" + base + "$version/$asset" in script, "unexpected download URL")
            script = script.replace(" (M3)", "")
        result[name] = script.encode()
    return result


def assemble(info, binaries, licenses):
    manual = guide(info)
    archives = {}
    for _, exe, suffix in TARGETS.values():
        windows = suffix.endswith(".zip")
        files = {exe: binaries[suffix], "README-ja.md": manual, NOTICES: licenses}
        if windows:
            require(max(map(len, files.values())) <= 16 * 1024**2, "Windows entry exceeds installer limit")
        archive = pack(files, windows)
        require(len(archive) <= (6 * 1024**2 if windows else 7_000_000),
                "archive exceeds installer download limit for " + suffix)
        archives[suffix] = archive
    version = info["version"]
    result = {f"kakikake-{version}-{suffix}": data for suffix, data in archives.items()}
    result.update(scripts(version, binaries, archives, manual, licenses))
    result["SHA256SUMS"] = checksums(result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inputs", type=Path, default=ROOT / "target/release-builds")
    parser.add_argument("--output", type=Path, default=ROOT / "target/dist")
    args = parser.parse_args()
    info = source_info()
    binaries, roles = read_builds(args.inputs, info)
    files = assemble(info, binaries, third_party(info, binaries, roles))
    args.output.mkdir(parents=True, exist_ok=False)
    for name, data in sorted(files.items()):
        path = args.output / name
        with path.open("xb") as stream:
            stream.write(data)
        require(path.read_bytes() == data, "write failed for " + name)
        print(digest(data), name)


if __name__ == "__main__":
    main()
