"""Package one identified native binary and the standalone Japanese trial guide.

Run after compiling the frozen inputs on each target. The package never includes
a checkout, management folder, test inputs, local paths or connection settings.
"""
import argparse
import gzip
import hashlib
from io import BytesIO
from pathlib import Path
import struct
import tarfile
import re


def require(value, label):
    if not value:
        raise ValueError(label)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def architecture(data):
    if data.startswith(b"\x7fELF\x02\x01") and struct.unpack_from("<H", data, 18)[0] == 62:
        return "ubuntu-x86_64"
    if data.startswith(b"\xcf\xfa\xed\xfe") and struct.unpack_from("<I", data, 4)[0] == 0x0100000C:
        return "macos-arm64"
    raise ValueError("expected a Linux x86_64 or macOS arm64 executable")


def encode(files):
    output = BytesIO()
    with gzip.GzipFile(fileobj=output, mode="wb", mtime=0) as zipped:
        with tarfile.open(fileobj=zipped, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name, (content, mode) in files.items():
                member = tarfile.TarInfo(name)
                member.size = len(content)
                member.mode = mode
                tar.addfile(member, BytesIO(content))
    return output.getvalue()


def verify(package, files):
    with tarfile.open(fileobj=BytesIO(package), mode="r:gz") as tar:
        require(tar.getnames() == list(files), "package layout")
        for entry in tar:
            expected, mode = files[entry.name]
            require(entry.isfile() and entry.mode == mode and entry.mtime == 0, "metadata")
            require(not entry.uname and not entry.gname, "owner names")
            require(tar.extractfile(entry).read() == expected, "package content")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("label")
    parser.add_argument("binary", type=Path)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--manual", type=Path, default=Path("docs/development/trials/unix.md"))
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    require(re.fullmatch(r"[a-z0-9]{2,16}", args.label), "invalid trial label")
    binary = args.binary.read_bytes()
    require(sha(binary) == args.sha256, "unexpected executable")
    manual = args.manual.read_bytes()
    manual.decode("utf-8")
    require(not any(token in binary or token in manual for token in
                    (b"/Users/", b"\\Users\\", b"/tmp/kakikake-", b"/home/")), "local build path")
    target = architecture(binary)
    files = {"kakikake": (binary, 0o755), "README-ja.md": (manual, 0o644)}
    archive = args.output_dir / f"kakikake-{args.label}-{target}.tar.gz"
    args.output_dir.mkdir(parents=True, exist_ok=True)
    data = encode(files)
    verify(data, files)
    if not archive.exists():
        with archive.open("xb") as dst:
            dst.write(data)
    require(archive.is_file() and not archive.is_symlink(), "output path")
    verify(archive.read_bytes(), files)
    for label, value in (("exe", binary), ("manual", manual), ("tar.gz", archive.read_bytes())):
        print(target, label, len(value), sha(value))


if __name__ == "__main__":
    main()
