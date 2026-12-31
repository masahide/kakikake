"""Build and test one native release input on a GitHub Actions runner."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from release_assets import TARGETS, digest, require, validate_version

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = "x86_64-pc-windows-msvc"


def release_version():
    return validate_version(os.environ.get("KAKIKAKE_RELEASE", ""))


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


def windows_short_path(path):
    api = ctypes.windll.kernel32.GetShortPathNameW
    api.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32]
    api.restype = ctypes.c_uint32
    text = ctypes.create_unicode_buffer(32768)
    count = api(str(path), text, len(text))
    require(0 < count < len(text), "short path unavailable")
    return text.value


def windows_environment(env, roots):
    env.pop("RUSTFLAGS", None)
    flags = ["-Clink-arg=/PDBALTPATH:%_PDB%", "-Ctarget-feature=+crt-static"]
    cflags = ["/experimental:deterministic"]
    for number, root in enumerate(roots):
        root = root.resolve(strict=True)
        for path in sorted({str(root), windows_short_path(root)}):
            target = f"C:\\build\\source{number}"
            flags.append(f"--remap-path-prefix={path}={target}")
            flags.append(f"--remap-path-prefix={path.replace(chr(92), '/')}={target}")
            cflags.append(f'"/pathmap:{path}={target}"')
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env["CL"] = " ".join(cflags)
    env["CARGO_NET_OFFLINE"] = "true"
    temp = ROOT / "target/tmp"
    temp.mkdir(exist_ok=True)
    env.update(TMP=str(temp), TEMP=str(temp))
    return env


def check_windows_paths(data):
    home = Path.home().resolve(strict=True)
    short = Path(windows_short_path(home))
    markers = {str(home), home.name, str(short), short.name, "\\Users\\", "/Users/"}
    lower = data.lower()
    for marker in markers:
        if len(marker) < 4:
            continue
        for encoding in ("utf-8", "utf-16le"):
            require(marker.encode(encoding).lower() not in lower, "possible local name in output")


def build_environment(target):
    env = os.environ.copy()
    extra = [Path(env[k]) for k in ("CARGO_HOME", "RUSTUP_HOME") if k in env]
    if target == WINDOWS:
        return windows_environment(env, [Path.home(), ROOT, *extra])
    roots = [ROOT, Path.home(), *extra]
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
    if target == WINDOWS:
        check_windows_paths(data)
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
