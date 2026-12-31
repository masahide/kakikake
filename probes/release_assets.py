"""Prepare release assets for the approved previews.

--path-scripts prepares the four preview.3 scripts for all three platforms.
--windows-scripts selects the preview.2 Windows scripts in that checkout.
Both updates use the preview.1 archives and installation receipts.
For the original archives, run after third_party_notices.py. --complete
requires the original preview.1 scripts. Existing files must match exactly.
To check a separate download without the build tree or any writes, use
--verify-dir DIR --manifest-sha256 HEX with an independently obtained digest.
"""
import argparse
import gzip
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import stat
import tarfile
import zipfile
import zlib

VERSION = "v0.1.0-preview.1"
WINDOWS_UPDATE = "v0.1.0-preview.2"
PATH_UPDATE = "v0.1.0-preview.3"
ORIGINAL_MANIFEST = "e9d428776eaad952b5b726f63e25adab7372d55ae0d3a1ea0101ce3473ca96f2"
WINDOWS_ZIP = "c3714eab7c2e1705422d321dab496d3dbec0b1580e2d799f906ecb4a9c734ca7"
UNIX_ARCHIVES = {
    "ubuntu-x86_64.tar.gz": "b493e17b6f7e42219d929445455bbac93f366b0dfe176f083fef8e10afc119e0",
    "macos-arm64.tar.gz": "9d8aac56dbe48f80f16a74256316d3b848810d32dbcf2aef925e3cb031d1d9c4",
}
NOTICES = "THIRD-PARTY-NOTICES.txt"
NOTICES_DIGEST = "e340d09a864c433bd5b5765e33a951b761543cbb05d87934eab601bdbc8b8f89"
UNIX_GUIDE = "691b03f4a98f7a70a6c4755293f29d255993bfe81e1b024c9bba0b0e032d770c"
SOURCES = [
    ("m4", "windows-x64.zip",
     "a77c9ee9560b6d69ebac72d874dd3f97f147aaaf19ce7fe5c8853d91dedfc54b",
     "0c3674c154daae013e3d889bd27e95eb737bd6e478cb364628f1f7d540c1cced",
     "3cbd8c2fa3a31d1f5993b628257fbb092d56d009d5583afd9fca6fadd7bf82cf"),
    ("m3", "ubuntu-x86_64.tar.gz",
     "9380f735fddec7f82a1d959aec7234dff71dc64436b0ac5ddd2df4469c1afb28",
     "234d7da3da26cb913d423b74b67bc59ade3d21142496ba6d52935e920f2667e4", UNIX_GUIDE),
    ("m3", "macos-arm64.tar.gz",
     "df1925db385e688dfd452e14b189861255e8ccecf17907e453c34c1df91a32cd",
     "7831090f051d2ce5c110d1949fe3af61ec8d7e40555a7f4dd6c7ada6236198bc", UNIX_GUIDE),
]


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


def check_contents(data, windows, executable, guide, *, published=False):
    binary = "kakikake.exe" if windows else "kakikake"
    names = [binary, "README-ja.md"]
    if published:
        names.append(NOTICES)
    files = unpack(data, names, windows)
    require(digest(files[binary]) == executable, "executable changed")
    require(digest(files["README-ja.md"]) == guide, "guide changed")
    if published:
        require(digest(files[NOTICES]) == NOTICES_DIGEST, "unexpected notices")
    return files


def scripts_for(windows):
    extension = "ps1" if windows else "sh"
    return (f"install.{extension}", f"uninstall.{extension}")


def check_script(script, source, suffix, package_digest, executable, guide):
    require(b"\r" not in source, "publish LF scripts only")
    strings = [VERSION, NOTICES_DIGEST, executable, guide]
    if script.startswith("install."):
        strings.extend([suffix, package_digest])
    require(all(value.encode() in source for value in strings), "check " + script)


def check_windows_update(assets, update=WINDOWS_UPDATE):
    _, suffix, _, exe, guide = next(source for source in SOURCES if source[1].endswith(".zip"))
    url = f"https://github.com/masahide/kakikake/releases/download/{VERSION}/kakikake-{VERSION}-{suffix}"
    require(url.encode() in assets["install.ps1"], "unexpected Windows ZIP URL")
    for script in scripts_for(True):
        data = assets[script]
        check_script(script, data, suffix, WINDOWS_ZIP, exe, guide)
        require(update.encode() in data.split(b"\n", 1)[0] and f"$version = '{VERSION}'".encode() in data,
                "expected updated script for the original package")


def check_path_update(assets):
    check_windows_update(assets, PATH_UPDATE)
    url = b"https://github.com/masahide/kakikake/releases/download/$version/$asset"
    require(url in assets["install.sh"], "unexpected Unix archive URL")
    for name in scripts_for(False):
        data = assets[name]
        require(PATH_UPDATE.encode() in b"\n".join(data.split(b"\n", 2)[:2])
                and f"\nversion={VERSION}\n".encode() in data, "wrong Unix script or package version")
        for _, suffix, _, executable, guide in SOURCES:
            if not suffix.endswith(".zip"):
                check_script(name, data, suffix, UNIX_ARCHIVES[suffix], executable, guide)


def script_update(root, *, path_scripts=False):
    names = scripts_for(True) + (scripts_for(False) if path_scripts else ())
    assets = {}
    for name in names:
        check_path(root / name)
        assets[name] = (root / name).read_bytes()
    if path_scripts:
        check_path_update(assets)
    else:
        check_windows_update(assets)
    assets["SHA256SUMS"] = checksums(assets)
    return assets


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


def assemble(root, complete):
    target = root / "target"
    notices = (target / "inner-notices" / NOTICES).read_bytes()
    require(digest(notices) == NOTICES_DIGEST, "unexpected notices")
    assets = {}
    for label, suffix, expected, executable, guide in SOURCES:
        name = f"kakikake-{label}-{suffix}"
        data = (target / f"kakikake-{label}" / name).read_bytes()
        require(digest(data) == expected, "unexpected input " + name)
        windows = suffix.endswith(".zip")
        files = check_contents(data, windows, executable, guide)
        files[NOTICES] = notices
        package = pack(files, windows)
        assets[f"kakikake-{VERSION}-{suffix}"] = package
        if complete:
            package_digest = digest(package)
            for script in scripts_for(windows):
                source = (root / script).read_bytes()
                check_script(script, source, suffix, package_digest, executable, guide)
                assets[script] = source
    if complete:
        assets["SHA256SUMS"] = checksums(assets)
        require(digest(assets["SHA256SUMS"]) == ORIGINAL_MANIFEST,
                "use the preview.1 checkout for --complete, or --path-scripts for preview.3")
    return assets


def check_path(path, *, directory=False):
    info = path.lstat()
    reparse = getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    if directory:
        require(stat.S_ISDIR(info.st_mode) and not reparse, "expected a non-link directory")
    else:
        require(stat.S_ISREG(info.st_mode) and not reparse and info.st_nlink == 1,
                "expected a regular file without links: " + path.name)


def verify(folder, manifest_sha256, *, windows_scripts=False, path_scripts=False):
    require(not (windows_scripts and path_scripts), "select only one script release")
    check_path(folder, directory=True)
    names = set(scripts_for(True))
    if not windows_scripts:
        names.update(scripts_for(False))
    if not windows_scripts and not path_scripts:
        names.update(f"kakikake-{VERSION}-{suffix}" for _, suffix, *_ in SOURCES)
    expected = names | {"SHA256SUMS"}
    require({p.name for p in folder.iterdir()} == expected,
            "expected exactly the three Windows update files" if windows_scripts
            else "expected exactly the five PATH update files" if path_scripts
            else "expected exactly the eight release files")
    for name in sorted(expected):
        check_path(folder / name)
    manifest = (folder / "SHA256SUMS").read_bytes()
    require(digest(manifest) == manifest_sha256.lower(), "unexpected SHA256SUMS digest")
    assets = {name: (folder / name).read_bytes() for name in names}
    # Never open a path from the manifest. Reconstruct its exact canonical bytes
    # before decompressing anything, rejecting aliases, duplicates and bad hashes.
    require(checksums(assets) == manifest, "invalid SHA256SUMS or changed release files")
    if windows_scripts:
        check_windows_update(assets)
        return
    if path_scripts:
        check_path_update(assets)
        return
    for _, suffix, _, executable, guide in SOURCES:
        package = assets[f"kakikake-{VERSION}-{suffix}"]
        windows = suffix.endswith(".zip")
        check_contents(package, windows, executable, guide, published=True)
        package_digest = digest(package)
        for script in scripts_for(windows):
            check_script(script, assets[script], suffix, package_digest, executable, guide)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    kind = parser.add_mutually_exclusive_group()
    kind.add_argument("--complete", action="store_true")
    kind.add_argument("--windows-scripts", action="store_true")
    kind.add_argument("--path-scripts", action="store_true")
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--verify-dir", type=Path)
    parser.add_argument("--manifest-sha256")
    args = parser.parse_args()
    if args.verify_dir is not None or args.manifest_sha256 is not None:
        if args.verify_dir is None or args.manifest_sha256 is None:
            parser.error("use --verify-dir and --manifest-sha256 together")
        if args.complete or args.output_dir is not None:
            parser.error("verification cannot be combined with --complete or --output-dir")
        try:
            verify(args.verify_dir, args.manifest_sha256, windows_scripts=args.windows_scripts,
                   path_scripts=args.path_scripts)
        except ValueError as exc:
            parser.exit(1, f"verification failed: {exc}\n")
        except (OSError, EOFError, tarfile.TarError, zipfile.BadZipFile, zlib.error):
            parser.exit(1, "verification failed: unreadable release files or archive\n")
        print("Verified PATH script update." if args.path_scripts
              else "Verified Windows script update." if args.windows_scripts
              else "Verified all eight release files and archive contents.")
        return
    root = Path(__file__).resolve().parents[1]
    if args.path_scripts or args.windows_scripts:
        assets = script_update(root, path_scripts=args.path_scripts)
        version = PATH_UPDATE if args.path_scripts else WINDOWS_UPDATE
    else:
        assets, version = assemble(root, args.complete), VERSION
    folder = args.output_dir or Path("target") / version
    folder.mkdir(parents=True, exist_ok=True)
    check_path(folder, directory=True)
    require(set(p.name for p in folder.iterdir()) <= set(assets), "unrelated files in output")
    for name, data in sorted(assets.items()):
        path = folder / name
        if not path.exists():
            with path.open("xb") as stream:
                stream.write(data)
        check_path(path)
        require(path.read_bytes() == data, "refusing to replace " + name)
        print(digest(data), name, len(data))


if __name__ == "__main__":
    main()
