"""Build and test one native release input on a GitHub Actions runner."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from release_assets import digest, require
import windows_trial

ROOT = Path(__file__).resolve().parents[1]
# Letter in the third-party notices, executable name, public archive suffix.
TARGETS = {
    "x86_64-pc-windows-msvc": ("W", "kakikake.exe", "windows-x64.zip"),
    "x86_64-unknown-linux-gnu": ("U", "kakikake", "ubuntu-x86_64.tar.gz"),
    "aarch64-apple-darwin": ("M", "kakikake", "macos-arm64.tar.gz"),
}


def release_version():
    value = os.environ.get("KAKIKAKE_RELEASE", "")
    number = r"(?:0|[1-9][0-9]*)"
    require(len(value) <= 64 and re.fullmatch(
        rf"v{number}\.{number}\.{number}(?:-[a-z][a-z0-9]*(?:\.{number})?)?", value
    ), "expected a version such as v0.1.0-preview.4 or v1.0.0")
    return value


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def source_info():
    rust = dict(line.split(": ", 1) for line in output("rustc", "-vV").splitlines() if ": " in line)
    return dict(version=release_version(), commit=output("git", "rev-parse", "HEAD"),
                rustc=rust["commit-hash"], rust=rust["release"],
                lock=digest((ROOT / "Cargo.lock").read_bytes().replace(b"\r\n", b"\n")))


def dependencies(target):
    def tree(edges):
        lines = output("cargo", "tree", "--frozen", "--target", target, "--edges", edges,
                       "--prefix", "none", "--format", "{p}", "--charset", "ascii")
        return {name + "-" + version for name, version in re.findall(r"(?m)^(\S+) v(\S+)", lines)
                if name != "kakikake"}

    full = tree("normal,build")
    normal = tree("normal,no-proc-macro")
    require(normal and normal <= full, "inconsistent Cargo dependency graph")
    return {key: "N" if key in normal else "B" for key in sorted(full)}


def build_environment(target):
    if target == windows_trial.TARGET:
        return windows_trial.environment(ROOT / "target")
    env = os.environ.copy()
    roots = [ROOT, Path.home(), *(Path(env[k]) for k in ("CARGO_HOME", "RUSTUP_HOME") if k in env)]
    maps = [f"{p}=/build/{i}" for i, p in enumerate(roots)]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join("--remap-path-prefix=" + m for m in maps)
    env["CFLAGS"] = " ".join("-ffile-prefix-map=" + m for m in maps)
    if target == "aarch64-apple-darwin":
        env["MACOSX_DEPLOYMENT_TARGET"] = "11.0"
        # macOS exposes /var through a symlink. Vault paths reject symlinks.
        env["TMPDIR"] = str(Path(tempfile.gettempdir()).resolve(strict=True))
    return env


def build(target):
    info = source_info()
    require(f"host: {target}" in output("rustc", "-vV").splitlines(), "native builds only")
    stage = ROOT / "target/release-input"
    stage.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cargo", "fetch", "--locked", "--target", target], cwd=ROOT, check=True)
    env = build_environment(target)
    for command in ("build", "test"):
        subprocess.run(["cargo", command, "--release", "--frozen", "--target", target],
                       cwd=ROOT, env=env, check=True)

    _, exe, _ = TARGETS[target]
    binary = ROOT / "target" / target / "release" / exe
    subprocess.run([binary, "--help"], cwd=ROOT, check=True)
    data = binary.read_bytes()
    if target == windows_trial.TARGET:
        windows_trial.check_private_paths(data)
    else:
        require(b"/Users/" not in data and b"/home/" not in data, "local build path")
    info.update(target=target, sha256=digest(data), dependencies=dependencies(target))
    stage.mkdir(exist_ok=False)
    (stage / exe).write_bytes(data)
    (stage / "build.json").write_text(json.dumps(info, sort_keys=True), encoding="ascii")
    print(info["sha256"], exe)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=TARGETS)
    build(parser.parse_args().target)
