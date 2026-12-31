"""Archive and verify a single three-platform Kakikake release."""
import argparse
import gzip
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import re
import stat
import struct
import tarfile
import zipfile
import zlib

NOTICES = "THIRD-PARTY-NOTICES.txt"
GUIDES = ("README.md", "README-ja.md")
# Letter in the third-party notices, executable name, public archive suffix.
TARGETS = {
    "x86_64-pc-windows-msvc": ("W", "kakikake.exe", "windows-x64.zip"),
    "x86_64-unknown-linux-gnu": ("U", "kakikake", "ubuntu-x86_64.tar.gz"),
    "aarch64-apple-darwin": ("M", "kakikake", "macos-arm64.tar.gz"),
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return sha256(data).hexdigest()


def checksums(assets):
    return "".join(
        f"{digest(data)}  {name}\n" for name, data in sorted(assets.items())
    ).encode("ascii")


def unpack(contents, names, windows):
    if windows:
        with zipfile.ZipFile(BytesIO(contents)) as z:
            require(z.namelist() == list(names), "unexpected Windows archive layout")
            require(not z.comment, "unexpected ZIP metadata")
            for i in z.infolist():
                require(i.file_size <= 16 * 1024**2, "ZIP entry exceeds installer limit")
                require(i.orig_filename == i.filename and i.external_attr == 0x20
                        and not i.extra and not i.comment, "unexpected ZIP metadata")
            return {name: z.read(name) for name in names}
    with tarfile.open(fileobj=BytesIO(contents), mode="r:gz") as tar:
        require(tar.getnames() == list(names), "unexpected Unix archive layout")
        for i in tar.getmembers():
            require(i.isfile() and not (i.uid or i.gid or i.uname or i.gname or i.pax_headers),
                    "unexpected tar metadata")
            require(i.mode == (0o755 if i.name == "kakikake" else 0o644), "unexpected mode")
        return {name: tar.extractfile(name).read() for name in names}


def validate_version(value):
    number = r"(?:0|[1-9][0-9]*)"
    require(len(value) <= 64 and re.fullmatch(
        rf"v{number}\.{number}\.{number}(?:-[a-z][a-z0-9]*(?:\.{number})?)?", value
    ), "expected a version such as v0.1.0-preview.4 or v1.0.0")
    return value


def scripts_for(windows):
    extension = "ps1" if windows else "sh"
    return (f"install.{extension}", f"uninstall.{extension}")


def architecture(data):
    if data.startswith(b"\x7fELF\x02\x01") and struct.unpack_from("<H", data, 18)[0] == 62:
        return "ubuntu-x86_64"
    if data.startswith(b"\xcf\xfa\xed\xfe") and struct.unpack_from("<I", data, 4)[0] == 0x0100000C:
        return "macos-arm64"
    raise ValueError("expected a Linux x86_64 or macOS arm64 executable")


def check_binary(data, suffix):
    if suffix.endswith(".zip"):
        require(data.startswith(b"MZ") and len(data) >= 64, "expected Windows executable")
        offset = struct.unpack_from("<I", data, 60)[0]
        require(data[offset:offset + 6] == b"PE\0\0\x64\x86", "expected Windows x64")
    else:
        require(len(data) >= 20 and architecture(data) + ".tar.gz" == suffix,
                "wrong Unix executable architecture")


def windows_executable(contents):
    """Read the same four-file archive in every Windows CLI test."""
    binary = unpack(contents, ["kakikake.exe", *GUIDES, NOTICES], True)["kakikake.exe"]
    check_binary(binary, "windows-x64.zip")
    return binary


def pack(files, windows):
    stream = BytesIO()
    if windows:
        with zipfile.ZipFile(stream, "w") as z:
            for name, data in files.items():
                item = zipfile.ZipInfo(name)
                item.create_system = 0
                item.external_attr = 0x20
                z.writestr(item, data, zipfile.ZIP_DEFLATED, compresslevel=9)
    else:
        with gzip.GzipFile(fileobj=stream, mode="wb", mtime=0) as gz:
            with tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
                for name, data in files.items():
                    item = tarfile.TarInfo(name)
                    item.mode = 0o755 if name == "kakikake" else 0o644
                    item.size = len(data)
                    tar.addfile(item, BytesIO(data))
    result = stream.getvalue()
    require(unpack(result, files, windows) == files, "packaging changed file contents")
    return result


def check_path(path, *, directory=False):
    info = path.lstat()
    reparse = getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    if directory:
        require(stat.S_ISDIR(info.st_mode) and not reparse, "expected a non-link directory")
    else:
        require(stat.S_ISREG(info.st_mode) and not reparse and info.st_nlink == 1,
                "expected a regular file without links: " + path.name)


def verify(folder, manifest_sha256, version):
    """Check a download against the build log without trusting names from the manifest."""
    validate_version(version)
    check_path(folder, directory=True)
    names = set(scripts_for(True) + scripts_for(False))
    names.update(f"kakikake-{version}-{suffix}" for _, _, suffix in TARGETS.values())
    expected = names | {"SHA256SUMS"}
    require({p.name for p in folder.iterdir()} == expected, "expected exactly the eight release files")
    for name in expected:
        check_path(folder / name)
    manifest = (folder / "SHA256SUMS").read_bytes()
    require(digest(manifest) == manifest_sha256.lower(), "unexpected SHA256SUMS digest")
    assets = {name: (folder / name).read_bytes() for name in names}
    require(checksums(assets) == manifest, "invalid SHA256SUMS or changed release files")
    common = None
    for _, exe, suffix in TARGETS.values():
        windows = suffix.endswith(".zip")
        name = f"kakikake-{version}-{suffix}"
        package = assets[name]
        files = unpack(package, [exe, *GUIDES, NOTICES], windows)
        check_binary(files[exe], suffix)
        texts = tuple(files[key] for key in (*GUIDES, NOTICES))
        require(common is None or texts == common, "different guide or notices")
        common = texts
        for script in scripts_for(windows):
            source = assets[script]
            fields = [f"$version = '{version}'" if windows else f"version={version}"]
            fields.extend(digest(data) for data in files.values())
            if script.startswith("install."):
                path = f"{version}/{name}" if windows else "$version/$asset"
                fields += ["https://github.com/masahide/kakikake/releases/download/" + path,
                           suffix, digest(package)]
            require(b"\r" not in source and all(v.encode() in source for v in fields),
                    "check " + script)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-dir", type=Path, required=True)
    parser.add_argument("--manifest-sha256", required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args()
    try:
        verify(args.verify_dir, args.manifest_sha256, args.version)
    except ValueError as exc:
        parser.exit(1, f"verification failed: {exc}\n")
    except (OSError, EOFError, tarfile.TarError, zipfile.BadZipFile, zlib.error):
        parser.exit(1, "verification failed: unreadable release files or archive\n")
    print("Verified all eight release files and archive contents.")


if __name__ == "__main__":
    main()
