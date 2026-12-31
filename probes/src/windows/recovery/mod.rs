//! Instrument disposable copies. Checking a case matrix never launches a child.
mod instrument;
mod ledger;
mod output;

use crate::files::{check_path, digest, read, reparse, write_new};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("mode").args(["check", "run"])))]
pub struct Inputs {
    /// Project root or a frozen source snapshot.
    #[arg(long, default_value = ".")]
    source: PathBuf,
    /// Expected SHA-256 of the supplied files.sha256.
    #[arg(long)]
    sha256: Option<String>,
    /// Inspect the input set, stop sites and case matrix only (default).
    #[arg(long)]
    check: bool,
    /// Build isolated copies and run all selected cases.
    #[arg(long)]
    run: bool,
}

#[derive(clap::Args)]
pub struct Recovery {
    #[command(flatten)]
    inputs: Inputs,
    /// Existing local parent for new trial directories.
    #[arg(long)]
    work: Option<PathBuf>,
    /// Select a case by name. Repeat for more than one.
    #[arg(long)]
    case: Vec<String>,
}

type Tree = BTreeMap<String, Vec<u8>>;

fn directory(path: &Path) -> Result<PathBuf> {
    ensure!(
        !path.components().any(|c| c == Component::ParentDir),
        "parent path component"
    );
    let path = std::path::absolute(path)?;
    ensure!(
        matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_))),
        "local path required"
    );
    for ancestor in path.ancestors() {
        check_path(ancestor, true)?;
    }
    Ok(path)
}

fn snapshot(path: &Path, bundle: Option<&str>) -> Result<Tree> {
    let source = directory(path)?;
    for name in ["docs", "docs/design", "src"] {
        check_path(&source.join(name), true)?;
    }
    let mut files = Tree::new();
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "docs/design/rust-design.md",
    ] {
        files.insert(name.into(), read(&source.join(name))?);
    }
    for entry in walkdir::WalkDir::new(source.join("src")) {
        let entry = entry?;
        let path = entry.path();
        ensure!(
            !reparse(&path.symlink_metadata()?),
            "reparse point under src"
        );
        if entry.file_type().is_dir() {
            continue;
        }
        let name = path
            .strip_prefix(&source)?
            .to_str()
            .context("source name")?
            .replace('\\', "/");
        if name.ends_with(".rs")
            || matches!(name.as_str(), "src/live/help.txt" | "src/live/help-ja.txt")
        {
            files.insert(name, read(path)?);
        }
    }
    if let Some(sha) = bundle {
        let listing = read(&source.join("files.sha256"))?;
        ensure!(digest(&listing) == sha, "bundle manifest changed");
        let mut expected = BTreeMap::new();
        for line in std::str::from_utf8(&listing)?.lines() {
            let (hash, name) = line.split_once("  ").context("invalid manifest row")?;
            if !name.starts_with("tests/") {
                ensure!(
                    expected.insert(name, hash).is_none(),
                    "duplicate source input"
                );
            }
        }
        ensure!(
            expected.len() == files.len()
                && files.iter().all(|(name, data)| expected
                    .get(name.as_str())
                    .is_some_and(|&hash| hash == digest(data))),
            "input manifest mismatch"
        );
    }
    Ok(files)
}

fn manifest(files: &Tree) -> String {
    files
        .iter()
        .map(|(name, data)| format!("{}  {name}\n", digest(data)))
        .collect()
}

fn check_work_location(opts: &Inputs, location: &Path) -> Result<()> {
    let source = directory(&opts.source)?.canonicalize()?;
    let base = PathBuf::from(source.to_string_lossy().to_lowercase());
    let work = PathBuf::from(location.to_string_lossy().to_lowercase());
    ensure!(
        !work.starts_with(&base)
            || (opts.sha256.is_none() && work.starts_with(base.join("target"))),
        "use a separate work area outside the snapshot or under target for a local build"
    );
    Ok(())
}

fn trial_dir(opts: &Inputs, parent: &Path, prefix: &str) -> Result<PathBuf> {
    let parent = directory(parent)?;
    check_work_location(opts, &parent.canonicalize()?)?;
    let fresh = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(&parent)?;
    let work = directory(fresh.path())?;
    ensure!(
        work.parent() == Some(parent.as_path()),
        "unexpected work directory"
    );
    let _ = fresh.keep();
    println!("work {}", work.display());
    for name in ["build", "tmp", "build-home"] {
        fs::create_dir(work.join(name))?;
    }
    Ok(work)
}

fn compile(work: &Path, name: &str, files: &Tree) -> Result<PathBuf> {
    let tree = work.join(name);
    fs::create_dir(&tree)?;
    write_new(
        &work.join(format!("{name}.sha256")),
        manifest(files).as_bytes(),
    )?;
    for (key, data) in files {
        ensure!(
            Path::new(key)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "copy path"
        );
        let path = tree.join(key);
        fs::create_dir_all(path.parent().unwrap())?;
        write_new(&path, data)?;
    }
    let output = work.join("build");
    let mut cmd = Command::new(env!("CARGO"));
    cmd.current_dir(&tree).env_clear();
    for key in [
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATH",
        "PATHEXT",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "PROGRAMDATA",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "RUSTUP_HOME",
        "CARGO_HOME",
        "VSINSTALLDIR",
        "VCINSTALLDIR",
        "WINDOWSSDKDIR",
        "INCLUDE",
        "LIB",
        "LIBPATH",
    ] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    let mut child = cmd
        .env("TMP", work.join("tmp"))
        .env("TEMP", work.join("tmp"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("KAKIKAKE_HOME", work.join("build-home"))
        .args([
            "build",
            "--offline",
            "--locked",
            "--release",
            "--bin",
            "kakikake",
            "--target-dir",
        ])
        .arg(&output)
        .stdin(Stdio::null())
        .spawn()?;
    let Some(status) = child.wait_timeout(Duration::from_secs(1800))? else {
        crate::cli::terminate(&mut child)?;
        anyhow::bail!("offline build timed out");
    };
    ensure!(status.success(), "offline build failed");
    ensure!(snapshot(&tree, None)? == *files, "copy changed");
    let src = output.join("release/kakikake.exe");
    let meta = src.symlink_metadata()?;
    // Cargo may hard-link its own executable from the dependency directory.
    ensure!(meta.is_file() && !reparse(&meta), "unexpected cargo output");
    let data = fs::read(src)?;
    let path = work.join(format!("{name}.exe"));
    write_new(&path, &data)?;
    println!("{name} exe SHA-256 {}", digest(&data));
    Ok(path)
}

impl Recovery {
    pub fn execute(self) -> Result<()> {
        let mut cases = ledger::cases()?;
        if !self.case.is_empty() {
            let selected: std::collections::BTreeSet<_> = self.case.into_iter().collect();
            cases.retain(|c| selected.contains(&c.name()));
            ensure!(selected.len() == cases.len(), "unknown test case");
        }
        let opts = self.inputs;
        let original = snapshot(&opts.source, opts.sha256.as_deref())?;
        let stop = instrument::stop(&original)?;
        let observer = instrument::observer(&original)?;
        println!(
            "inputs {} {}\nstop {}\nobserver {}\nverified anchors and expectations {}",
            original.len(),
            digest(manifest(&original)),
            digest(manifest(&stop)),
            digest(manifest(&observer)),
            cases.len()
        );
        if !opts.run {
            return Ok(());
        }
        let work = trial_dir(
            &opts,
            self.work.as_deref().context("--run requires --work")?,
            "trial-",
        )?;
        write_new(&work.join("inputs.sha256"), manifest(&original).as_bytes())?;
        let a = compile(&work, "stop", &stop)?;
        let b = compile(&work, "observer", &observer)?;
        ensure!(read(&a)? != read(&b)?, "identical builds");
        let result = ledger::suite(&work, &cases);
        ensure!(
            snapshot(&opts.source, opts.sha256.as_deref())? == original,
            "source changed"
        );
        ensure!(
            snapshot(&work.join("stop"), None)? == stop
                && snapshot(&work.join("observer"), None)? == observer,
            "test copies changed"
        );
        println!("Accepted inputs unchanged");
        result
    }
}

impl Inputs {
    fn output_parent(&self, base: &Path) -> Result<PathBuf> {
        // Building probes alone creates probes/target, not the product's target.
        // Check the location before creating anything inside a source snapshot.
        let mut dir = directory(base)?;
        for name in ["target", "output-checks"] {
            check_work_location(self, &dir.canonicalize()?.join(name))?;
            dir.push(name);
            if !dir.try_exists()? {
                fs::create_dir(&dir)?;
            }
            check_path(&dir, true)?;
        }
        Ok(dir)
    }

    pub fn output(self) -> Result<()> {
        let original = snapshot(&self.source, self.sha256.as_deref())?;
        let stops = instrument::output(&original)?;
        let count = output::check_groups()?;
        println!(
            "source {}\nchecked {} files, {} stop sites, {count} cases, {}",
            digest(manifest(&original)),
            original.len(),
            output::POINTS.len(),
            digest(manifest(&stops))
        );
        if !self.run {
            return Ok(());
        }
        let target = self.output_parent(Path::new("."))?;
        let work = trial_dir(&self, &target, "run-")?;
        let a = compile(&work, "control", &original)?;
        let b = compile(&work, "stops", &stops)?;
        ensure!(read(&a)? != read(&b)?, "identical builds");
        let result = output::suite(&work);
        ensure!(
            snapshot(&self.source, self.sha256.as_deref())? == original,
            "source changed"
        );
        ensure!(
            snapshot(&work.join("control"), None)? == original
                && snapshot(&work.join("stops"), None)? == stops,
            "test copies changed"
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_area_can_start_empty_but_never_inside_a_pinned_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut opts = Inputs {
            source: dir.path().to_owned(),
            sha256: Some("0".repeat(64)),
            check: false,
            run: true,
        };
        assert!(opts.output_parent(dir.path()).is_err());
        assert!(!dir.path().join("target").try_exists()?);
        opts.sha256 = None;
        let output = opts.output_parent(dir.path())?;
        assert!(output.is_dir());
        assert_eq!(output, dir.path().join("target/output-checks"));
        assert_eq!(opts.output_parent(dir.path())?, output);
        Ok(())
    }

    #[test]
    fn both_matrices_match_the_current_product() -> Result<()> {
        let original = snapshot(crate::root(), None)?;
        assert_eq!(ledger::cases()?.len(), 98);
        assert_eq!(output::check_groups()?, 100);
        for edit in [instrument::stop, instrument::observer, instrument::output] {
            let changed = edit(&original)?;
            assert!(original.keys().eq(changed.keys()));
            assert!(changed != original);
        }
        Ok(())
    }

    #[test]
    fn pinned_snapshot_rejects_modified_or_unlisted_sources() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        fs::create_dir_all(dir.join("docs/design"))?;
        fs::create_dir(dir.join("src"))?;
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "docs/design/rust-design.md",
            "src/main.rs",
        ] {
            fs::write(dir.join(file), file)?;
        }
        let original = snapshot(dir, None)?;
        let listing = manifest(&original);
        fs::write(dir.join("files.sha256"), &listing)?;
        let hash = digest(&listing);
        assert_eq!(snapshot(dir, Some(&hash))?, original);
        assert!(snapshot(dir, Some(&"0".repeat(64))).is_err());
        fs::write(dir.join("src/other.rs"), "unused")?;
        assert!(snapshot(dir, Some(&hash)).is_err());
        fs::remove_file(dir.join("src/other.rs"))?;
        fs::write(dir.join("src/main.rs"), "changed")?;
        assert!(snapshot(dir, Some(&hash)).is_err());
        Ok(())
    }
}
