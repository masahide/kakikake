"""Private copy and test-only probes. No product code is written in check mode."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess

REQUEST = "recovery-q1"
STOPS = ("prepared", "writing", "partial", "flushed", "db_in_progress", "done")
EXTRA = ("stage", "saved", "published", "created")


def require(ok, label):
    if not ok:
        raise ValueError(label)


def guarded(path, *, directory=False, cargo_binary=False):
    info = path.lstat()
    require(not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "reparse point")
    if directory:
        require(stat.S_ISDIR(info.st_mode), "expected directory")
    else:
        require(stat.S_ISREG(info.st_mode) and (cargo_binary or info.st_nlink == 1), "expected regular file")
    return path


def local_directory(path):
    require(os.name == "nt", "requires Windows")
    path = Path(path).absolute()
    require(re.fullmatch("[A-Za-z]:", path.drive) and ".." not in path.parts, "local path required")
    for component in [*reversed(path.parents), path]:
        guarded(component, directory=True)
    return path


def snapshot(source, bundle):
    """Read only build inputs. Never recurse through the project or target."""
    root = local_directory(source)
    guarded(root / "docs", directory=True)
    guarded(root / "docs/design", directory=True)
    if bundle is not None:
        listing = guarded(root / "files.sha256").read_bytes()
        require(sha(listing) == bundle, "bundle manifest changed")
        expected = {}
        for row in listing.decode("utf-8").splitlines():
            digest, name = row.split("  ", 1)
            if not name.startswith("tests/"):
                require(name not in expected, "duplicate input")
                expected[name] = digest
    paths = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "docs/design/rust-design.md"]
    stack = [root / "src"]
    while stack:
        for path in guarded(stack.pop(), directory=True).iterdir():
            require(not path.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                    "reparse in src")
            if path.is_dir():
                stack.append(path)
            elif path.suffix == ".rs" or path in (root / "src/live/help.txt", root / "src/live/help-ja.txt"):
                paths.append(path.relative_to(root).as_posix())
    files = {p: guarded(root / p).read_bytes() for p in sorted(paths)}
    if bundle is not None:
        require(set(paths) == set(expected), "input manifest mismatch")
        require(all(sha(data) == expected[p] for p, data in files.items()), "input changed")
    return files


def sha(data):
    return hashlib.sha256(data).hexdigest()


def manifest(files):
    return "".join(f"{sha(files[p])}  {p}\n" for p in sorted(files)).encode("utf-8")


def revision(files):
    return sha(manifest(files))


# The control file and marker live in the child cwd, outside its empty Vault.
# A timeout in this hook is an error, never an expected crash.
BARRIER = r"""
fn recovery_barrier(stage: &str) {
    if std::env::var("LAB_STOP").as_deref() != Ok(stage) { return; }
    std::fs::write("marker.tmp", stage).unwrap();
    std::fs::rename("marker.tmp", "marker").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(60));
    std::process::exit(87);
}
"""

# Observe the already-open, local-only ledger. No choice of Step is changed.
# Reuse the shipping send predicate but never create or contact a backend.
AUDIT = r"""
fn recovery_audit(v: &Vault) -> Result<()> {
    let s = &v.state;
    assert!(s.settings.remote.is_none());
    let integrity: String = v.db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    let foreign: i64 = v.db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
    let w = &s.writes["REQUEST_ID"];
    let observed = if let Some(id) = &w.observed {
        assert!(id != &w.h.id && s.entry(id).is_none());
        let blob = |key: &str| v.db.query_row("SELECT sealed FROM body WHERE id=?1",
            [key], |r| r.get::<_, Vec<u8>>(0));
        let clear = v.raw(id)?;
        let sealed = blob(id)?;
        assert!(sealed != clear && sealed != blob(&w.h.id)?);
        Some(digest(&clear))
    } else { None };
    let mut entries = Vec::new();
    for e in &s.versions {
        entries.push(serde_json::json!({
            "ref": e.h.id, "file": e.h.file, "parents": e.h.parents,
            "digest": digest(&v.bytes(&e.h)?), "private": e.private, "renamed": e.h.path == "moved.md",
            "eligible": super::sync::transfer::eligible(s, e), "sent": e.sent.is_some()
        }));
    }
    let summary = serde_json::json!({
        "integrity": integrity, "foreign": foreign,
        "step": w.step, "reserved": w.h.id, "file": w.h.file,
        "parents": w.h.parents, "planned": digest(&v.bytes(&w.h)?),
        "observed": observed, "entries": entries, "bound": w.identity.is_some(),
        "number": w.identity.as_deref().map(|id| digest(super::fs::file_number(id).as_bytes())),
        "seen_number": w.observed_identity.as_deref().map(|id| digest(super::fs::file_number(id).as_bytes())),
        "observed_identity": w.observed_identity.is_some(), "private": w.private,
        "generation": s.settings.generation, "planned_generation": w.generation,
        "candidates": s.candidates.values().flatten().count(),
        "local_only": s.settings.remote.is_none(), "writes": s.writes.len()
    });
    let out = std::fs::File::create_new("audit.json")?;
    serde_json::to_writer(out, &summary)?;
    Ok(())
}
""".replace("REQUEST_ID", REQUEST)


def instrument(files, *, observer=False):
    result = files.copy()

    def edit(name, anchor, *, before="", after="", replace=None):
        key = "src/live/" + name + ".rs"
        original = result[key].decode("utf-8")
        # Match tokens across rustfmt whitespace but fail on changed control flow.
        tokens = re.findall(r'\w+|[^\s\w]', anchor)
        pattern = r"(?<!\w)" + r"\s*".join(map(re.escape, tokens))
        found = list(re.finditer(pattern, original))
        require(len(found) == 1, "missing or ambiguous anchor " + name + " " + anchor)
        m = found[0]
        value = replace if replace is not None else before + m[0] + after
        result[key] = (original[:m.start()] + value + original[m.end():]).encode("utf-8")

    if observer:
        edit("sync", "mod transfer;", before="pub(super) ")
        edit("ledger", "v.check_root()?;", after=r"""
        if std::env::var_os("LAB_AUDIT").is_some() { recovery_audit(&v)?; }
        """)
        result["src/live/ledger.rs"] += AUDIT.encode()
        return result

    result["src/live/mod.rs"] += BARRIER.encode()
    edit("add", "self.prepare(w,Some(&data))?;", after=r"""
        if std::env::var_os("LAB_STOP").is_some() {
            std::fs::write("reserved", self.state.writes[&request].h.id.as_bytes()).unwrap();
            super::recovery_barrier("prepared");
        }
    """)
    edit("writer", "let mut guard=fs::create(&self.root,&temp)?;",
         after=' super::recovery_barrier("stage");')
    edit("writer", "guard.publish_new(leaf)?;",
         before='super::recovery_barrier("saved"); ',
         after=' super::recovery_barrier("published");')
    edit("writer", "let before=guard.snapshot()?;", before=r"""
        if new_file { super::recovery_barrier("created"); }
    """)
    edit("writer", "self.set_step(req,Step::Writing)?;",
         after=' super::recovery_barrier("writing");')
    edit("fs/windows", "self.file.write_all(data)?;", before=r"""
        if std::env::var("LAB_STOP").as_deref() == Ok("partial") {
            assert!(data.len() >= 2);
            self.file.write_all(&data[..data.len()/2])?;
            super::super::recovery_barrier("partial");
        }
    """)
    edit("writer", "self.finish(req,before.parent_id).map_err", before='super::recovery_barrier("flushed");\n')
    edit("ledger", "tx.commit()?;", before=r"""
        if self.state.writes.get("REQUEST_ID").is_some_and(|w| w.step == Step::Done) {
            super::recovery_barrier("db_in_progress");
        }
    """.replace("REQUEST_ID", REQUEST))
    edit("add", "self.receipt(&request,false,json)", before='super::recovery_barrier("done");\n')
    for stage in STOPS + EXTRA:
        marker = f'recovery_barrier("{stage}")'.encode()
        require(sum(data.count(marker) for data in result.values()) == 1, "marker " + stage)
    return result


def build(work, sources):
    """Build a stop-only CLI and a separate local-only status observer."""
    out = work / "build"
    temp = work / "tmp"
    home = work / "build-home"
    for folder in (out, temp, home):
        folder.mkdir()
    (work / "inputs.sha256").write_bytes(manifest(sources))
    binaries = []
    for name in ("stop", "observer"):
        tree = work / name
        tree.mkdir()
        patched = instrument(sources, observer=name == "observer")
        (work / (name + ".sha256")).write_bytes(manifest(patched))
        src = compile_copy(tree, patched, out, temp, home)
        exe = work / (name + ".exe")
        shutil.copyfile(src, exe)
        print(name, "exe sha256", sha(guarded(exe).read_bytes()), flush=True)
        binaries.append(exe)
    require(binaries[0].read_bytes() != binaries[1].read_bytes(), "identical builds")
    return binaries


def compile_copy(tree, patched, out, temp, home):
    for name, data in patched.items():
        path = tree / name
        require(path.is_relative_to(tree) and ".." not in path.parts, "copy path")
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as f:
            f.write(data)
    keep = ("SYSTEMROOT", "WINDIR", "COMSPEC", "PATH", "PATHEXT", "USERPROFILE", "LOCALAPPDATA",
            "APPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "PROGRAMDATA",
            "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "RUSTUP_HOME", "CARGO_HOME",
            "VSINSTALLDIR", "VCINSTALLDIR", "WINDOWSSDKDIR", "INCLUDE", "LIB", "LIBPATH")
    env = {key: os.environ[key] for key in keep if key in os.environ}
    env.update(TMP=str(temp), TEMP=str(temp), CARGO_NET_OFFLINE="true", KAKIKAKE_HOME=str(home))
    cargo = shutil.which("cargo.exe") or Path(env.get("CARGO_HOME", Path.home() / ".cargo")) / "bin/cargo.exe"
    cmd = [str(cargo), "build", "--offline", "--locked",
           "--release", "--bin", "kakikake", "--target-dir", str(out)]
    built = subprocess.run(cmd, cwd=tree, env=env, stdin=subprocess.DEVNULL, timeout=1800)
    require(built.returncode == 0, "offline build failed")
    require(all((tree / p).read_bytes() == b for p, b in patched.items()), "copy changed")
    return guarded(out / "release/kakikake.exe", cargo_binary=True)
