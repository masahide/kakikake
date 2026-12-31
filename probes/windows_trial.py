"""Build or test a local Windows trial from a frozen, explicitly limited input.

No upload or configuration change. Outputs are kept under target/inner-review-*.
The default build excludes the development manual and all test results from the
ZIP. Use --package only for a manual that can be read without the source tree.
"""
import argparse
import ctypes
import hashlib
import os
from pathlib import Path
import re
import subprocess
import zipfile

BASE = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"


def require(value, reason):
    if not value:
        raise RuntimeError(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def sources(root):
    names = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "docs/design/rust-design.md", "src/live/help.txt"}
    for subdir in ("src", "tests"):
        for file in (root / subdir).rglob("*.rs"):
            names.add(file.relative_to(root).as_posix())
    inputs = {}
    for name in sorted(names):
        path = root / name
        require(path.resolve(strict=True) == path and path.is_file(), "unexpected source path")
        inputs[name] = path.read_bytes()
    return inputs


def manifest(inputs):
    return "".join(f"{sha(data)}  {name}\n" for name, data in inputs.items()).encode()


def create(path, data):
    if path.exists():
        require(path.resolve() == path and path.read_bytes() == data,
                "existing output differs; choose a fresh label")
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as stream:
        stream.write(data)


def short(path):
    api = ctypes.windll.kernel32.GetShortPathNameW
    api.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32]
    api.restype = ctypes.c_uint32
    text = ctypes.create_unicode_buffer(32768)
    count = api(str(path), text, len(text))
    require(0 < count < len(text), "short path unavailable")
    return text.value


def environment(work):
    home = Path.home().resolve(strict=True)
    env = os.environ.copy()
    env.pop("RUSTFLAGS", None)
    flags = ["-Clink-arg=/PDBALTPATH:%_PDB%", "-Ctarget-feature=+crt-static"]
    cflags = ["/experimental:deterministic"]
    roots = [home, BASE]
    for folder in ("CARGO_HOME", "RUSTUP_HOME"):
        if folder in env:
            roots.append(Path(env[folder]).resolve(strict=True))
    for number, root in enumerate(roots):
        for path in sorted({str(root), short(root)}):
            target = f"C:\\build\\source{number}"
            flags.append(f"--remap-path-prefix={path}={target}")
            flags.append(f"--remap-path-prefix={path.replace(chr(92), '/')}={target}")
            cflags.append(f'"/pathmap:{path}={target}"')
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env["CL"] = " ".join(cflags)
    env["CARGO_NET_OFFLINE"] = "true"
    temp = work / "tmp"
    temp.mkdir(exist_ok=True)
    env.update(TMP=str(temp), TEMP=str(temp))
    return env


def check_private_paths(data):
    home = Path.home().resolve(strict=True)
    markers = {str(home), home.name, short(home), Path(short(home)).name, "\\Users\\", "/Users/"}
    lower = data.lower()
    for marker in markers:
        if len(marker) < 4:
            continue
        for encoding in ("utf-8", "utf-16le"):
            require(marker.encode(encoding).lower() not in lower, "possible local name in output")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("label", help="new local identifier, e.g. m1")
    parser.add_argument("--test", action="store_true", help="also run the frozen release tests")
    parser.add_argument("--package", action="store_true", help="include the standalone Japanese manual")
    parser.add_argument("--watch-guide", action="store_true",
                        help="with --package, include the isolated background recording trial")
    args = parser.parse_args()
    if args.watch_guide and not args.package:
        parser.error("--watch-guide needs --package")
    if os.name != "nt" or not re.fullmatch("[a-z0-9]{2,16}", args.label):
        parser.error("use Windows and a short lowercase alphanumeric label")
    target = BASE / "target"
    work = target / ("inner-review-" + args.label)
    build = target / "inner-static"
    source = work / "source"
    for folder in (target, work, build, source):
        require(folder.resolve() == folder, "unexpected output location")
        folder.mkdir(exist_ok=True)
    files = sources(BASE)
    inputs = manifest(files)
    create(work / "files.sha256", inputs)
    for name, content in files.items():
        create(source / name, content)
    require(sources(source) == files, "copy mismatch")
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin/cargo.exe"
    require(cargo.is_file(), "cargo.exe required")
    env = environment(build)
    options = ["--quiet", "--release", "--frozen", "--target", TARGET, "--target-dir", build]
    for action in (["build", "test"] if args.test else ["build"]):
        subprocess.run([cargo, action, *options], cwd=source, env=env, check=True, timeout=1800)
    require(sources(source) == files, "build inputs changed")
    binary = (build / TARGET / "release/kakikake.exe").read_bytes()
    check_private_paths(binary)
    create(work / "kakikake.exe", binary)
    print("inputs", len(files), sha(inputs))
    print("exe", len(binary), sha(binary))
    if args.package:
        guide = "windows-watch.md" if args.watch_guide else "windows-maintenance.md"
        manual = (BASE / "docs" / "development" / "trials" / guide).read_bytes()
        check_private_paths(manual)
        contents = {"kakikake.exe": binary, "README-ja.md": manual}
        archive = work / f"kakikake-{args.label}-windows-x64.zip"
        if not archive.exists():
            with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as bundle:
                for name, data in contents.items():
                    info = zipfile.ZipInfo(name)
                    info.create_system = 0
                    info.external_attr = 0x20
                    bundle.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)
        with zipfile.ZipFile(archive) as bundle:
            require(bundle.namelist() == list(contents) and bundle.testzip() is None, "ZIP layout")
            for name, data in contents.items():
                require(data == bundle.read(name), "ZIP contents")
        print("manual", len(manual), sha(manual))
        print("zip", archive.stat().st_size, sha(archive.read_bytes()))


if __name__ == "__main__":
    main()
