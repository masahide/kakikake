"""Build settings for the Windows release executable."""
import ctypes
import os
from pathlib import Path

from release_assets import require

BASE = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"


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
