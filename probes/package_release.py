"""Assemble new release files from tested native builds. Never publish or tag."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import tomllib

from build_release import ROOT, TARGETS, output, source_info
import release_assets as assets
from release_assets import NOTICES, check_binary, check_path, checksums, digest, pack, require
import third_party_notices as notices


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
        "1. Targets and executable SHA-256 digests",
    ]
    for target, (code, _, suffix) in TARGETS.items():
        intro.append(f"{code}  {target}  {digest(binaries[suffix])}")
    intro += [
        "", "2. Reading the index",
        "N marks a normal dependency, B a build-only dependency and a dash an unused dependency.",
        "T identifiers refer to texts at the end. Identical texts share one entry.",
        "", "3. Bundled libraries",
        "See libsqlite3-sys for SQLite and aws-lc-sys for AWS-LC.",
        "", "4. Application dependencies",
    ]
    rust_intro = ["", "5. Rust standard library", f"Rust {info['rust']}   {info['rustc']}", ""]
    return notices.render(locked, roles, rust, notices.CACHED / "cache" / notices.REGISTRY,
                          intro, rust_intro)


def guides(info):
    base = f"https://github.com/masahide/kakikake/blob/{info['commit']}/docs/guide"
    result = {}
    for name, help_file, label, alternate in (
        ("README.md", "help.txt", "User guide", "[日本語](./README-ja.md)"),
        ("README-ja.md", "help-ja.txt", "ユーザーガイド", "[English](./README.md)"),
    ):
        help_text = (ROOT / "src/live" / help_file).read_text(encoding="utf-8").strip()
        result[name] = (f"# Kakikake {info['version']}\n\n"
                        f"[{label}]({base}/{name}) · {alternate}\n\n"
                        f"```text\n{help_text}\n```\n").encode()
    return result


def replace_one(script, pattern, replacement):
    updated, count = re.subn(pattern, lambda _: replacement, script, flags=re.MULTILINE)
    require(count == 1, "missing or duplicate installer setting " + pattern)
    return updated


def scripts(version, binaries, archives, manuals, licenses):
    # Fill in the release fields in memory and leave the templates unchanged.
    result = {}
    base = "https://github.com/masahide/kakikake/releases/download/"
    for name in assets.scripts_for(True) + assets.scripts_for(False):
        check_path(ROOT / name)
        script = (ROOT / name).read_bytes().decode("utf-8")
        require("\r" not in script, "expected LF in " + name)
        if name.endswith(".ps1"):
            suffix = "windows-x64.zip"
            script = replace_one(script, r"^    \$version = '[^']+'$", f"    $version = '{version}'")
            script = replace_one(script, r"^    \$englishGuideHash = ''$",
                                 f"    $englishGuideHash = '{digest(manuals['README.md'])}'")
            for key, data in (("README-ja.md", manuals["README-ja.md"]), (NOTICES, licenses),
                              ("kakikake.exe", binaries[suffix])):
                script = replace_one(script, rf"^        '{re.escape(key)}' = '[0-9a-f]{{64}}'$",
                                     f"        '{key}' = '{digest(data)}'")
            if name == "install.ps1":
                script = replace_one(script, r"^    \$archiveHash = '[0-9a-f]{64}'$",
                                     f"    $archiveHash = '{digest(archives[suffix])}'")
                script = replace_one(script, r"^            \$uri = \[uri\]'[^']+'$",
                                     f"            $uri = [uri]'{base}{version}/kakikake-{version}-{suffix}'")
        else:
            script = replace_one(script, r"^version=v[^\n]+$", "version=" + version)
            script = replace_one(script, r"^guide_en_sha=$", "guide_en_sha=" + digest(manuals["README.md"]))
            for key, data in (("notice_sha", licenses), ("guide_sha", manuals["README-ja.md"])):
                script = replace_one(script, rf"^{key}=[0-9a-f]{{64}}$", f"{key}={digest(data)}")
            for suffix in ("ubuntu-x86_64.tar.gz", "macos-arm64.tar.gz"):
                asset = "            asset=kakikake-$version-" + suffix
                script = replace_one(script, "^" + re.escape(asset) +
                                     r"\n            archive_sha=[0-9a-f]{64}\n            binary_sha=[0-9a-f]{64}$",
                                     f"{asset}\n            archive_sha={digest(archives[suffix])}"
                                     f"\n            binary_sha={digest(binaries[suffix])}")
            if name == "install.sh":
                require("url=" + base + "$version/$asset" in script, "unexpected download URL")
        result[name] = script.encode()
    return result


def assemble(info, binaries, licenses):
    manuals = guides(info)
    archives = {}
    for _, exe, suffix in TARGETS.values():
        windows = suffix.endswith(".zip")
        files = {exe: binaries[suffix], **manuals, NOTICES: licenses}
        if windows:
            require(max(map(len, files.values())) <= 16 * 1024**2, "Windows entry exceeds installer limit")
        archive = pack(files, windows)
        require(len(archive) <= (6 * 1024**2 if windows else 7_000_000),
                "archive exceeds installer download limit for " + suffix)
        archives[suffix] = archive
    version = info["version"]
    result = {f"kakikake-{version}-{suffix}": data for suffix, data in archives.items()}
    result.update(scripts(version, binaries, archives, manuals, licenses))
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
    assets.verify(args.output, digest(files["SHA256SUMS"]), info["version"])


if __name__ == "__main__":
    main()
