//! Run both release scripts without contacting GitHub or touching a real HOME.
use crate::{
    cli::{self, p},
    files::{digest, names},
    release::Distribution,
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::Path,
    process::Command,
};
use unicode_normalization::UnicodeNormalization;

const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const DEST: &str = "KAKIKAKE_INSTALL_DIR";
const ARCHIVE: &str = "KAKIKAKE_INSTALL_ARCHIVE";
const HOME: &str = "KAKIKAKE_HOME";
const INSTALLED: &str = "Installed Kakikake";
const REMOVED: &str = "Removed Kakikake";
const SOURCE: &str = r#". "$HOME/.kakikake-preview/env""#;
const HELP: &str = "cd / && kakikake --help";
const BSD_HEAD: &str = "head() { [ \"$1 $2\" != \"-c 0\" ] || return 1; command head \"$@\"; }\n";
const MOCK: &str = r##"curl() {
    test "$1 $2 $3 $4 $5 $6" = "-q --proto =https --proto-redir =https -fsSL" || exit 32
    while [ "$#" -gt 2 ] && [ "$1" != -o ]; do shift; done
    [ "$#" = 3 ] && [ "$3" = "$EXPECTED" ] || exit 33
    case "$MODE" in
        missing) return 22 ;;
        partial) printf broken > "$2"; return 18 ;;
        corrupt) printf broken > "$2" ;;
        race) mkdir "$KAKIKAKE_INSTALL_DIR"; cat "$FIXTURE" > "$2" ;;
        ok) cat "$FIXTURE" > "$2" ;;
        *) exit 34 ;;
    esac
}
"##;

type Vars<'a> = &'a [(&'a str, &'a str)];

struct Checks<'a> {
    base: &'a Path,
    install: &'a str,
    remove: &'a str,
    env: BTreeMap<&'static str, String>,
    passed: RefCell<Vec<String>>,
}

impl Checks<'_> {
    fn run(
        &self,
        args: &[&str],
        input: &str,
        success: bool,
        expected: &str,
        vars: Vars,
    ) -> Result<Vec<u8>> {
        let mut cmd = Command::new(args[0]);
        cmd.args(&args[1..])
            .current_dir(self.base)
            .env_clear()
            .envs(&self.env)
            .envs(vars.iter().copied());
        let output = cli::run(&mut cmd, input.as_bytes(), 45)?;
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        ensure!(
            output.status.success() == success && log.contains(expected),
            "expected success={success} and {expected:?}, got {}: {log}",
            output.status
        );
        Ok(output.stdout)
    }
    fn invoke(
        &self,
        script: &str,
        label: &str,
        text: &str,
        success: bool,
        vars: Vars,
    ) -> Result<()> {
        self.run(&["/bin/sh"], script, success, text, vars)
            .with_context(|| label.to_owned())?;
        self.passed.borrow_mut().push(label.into());
        Ok(())
    }
    fn refuse(&self, label: &str, vars: Vars) -> Result<()> {
        self.invoke(
            self.install,
            &format!("{label}-install"),
            "Kakikake:",
            false,
            vars,
        )?;
        self.invoke(
            self.remove,
            &format!("{label}-remove"),
            "Kakikake:",
            false,
            vars,
        )
    }
    fn shell(&self, args: &[&str], label: &str, vars: Vars) -> Result<()> {
        self.run(args, "", true, "vault init", vars)
            .with_context(|| label.to_owned())?;
        self.passed.borrow_mut().push(label.into());
        Ok(())
    }
    fn history(&self, binary: &Path) -> Result<()> {
        let area = tempfile::tempdir_in(self.base)?;
        let notes = area.path().join("notes");
        fs::create_dir(&notes)?;
        let file = notes.join("plan.txt");
        let home = area.path().join("history");
        let vars = &[(HOME, p(&home))];
        fs::write(&file, "予定\n集合は北口\n")?;
        self.run(
            &[
                p(binary),
                "vault",
                "init",
                p(&notes),
                "--device",
                "Unix",
                "--include-existing",
            ],
            "",
            true,
            "",
            vars,
        )?;
        fs::write(&file, "予定\n集合は南口\n")?;
        let call = |args: &[&str], check: &str| {
            self.run(
                &[&[p(binary), "--vault", p(&notes)][..], args].concat(),
                "",
                true,
                check,
                vars,
            )
        };
        call(&["scan"], "")?;
        let results: serde_json::Value =
            serde_json::from_slice(&call(&["search", "北口", "--history", "--json"], "")?)?;
        call(
            &[
                "show",
                cli::string(&results["items"][0]["ref"])?,
                "--lines",
                "2-2",
            ],
            "2  集合は北口",
        )?;
        ensure!(
            fs::read_to_string(file)? == "予定\n集合は南口\n",
            "reading history changed the working copy"
        );
        area.close()?;
        Ok(())
    }

    fn transport(&mut self, dest: &Path, version: &str) -> Result<()> {
        let archive = self.env.remove(ARCHIVE).context("archive")?;
        let filename = Path::new(&archive)
            .file_name()
            .unwrap()
            .to_str()
            .context("asset")?;
        self.env.insert(
            "EXPECTED",
            format!("https://github.com/masahide/kakikake/releases/download/{version}/{filename}"),
        );
        self.env.insert("FIXTURE", archive);
        ensure!(
            self.install.contains("curl -q "),
            "review transport fixture"
        );
        let initial = names(self.base)?;
        for (mode, message) in [
            ("missing", "Download failed"),
            ("partial", "Download failed"),
            ("corrupt", "SHA-256 mismatch"),
            ("race", "Nothing overwritten"),
            ("ok", INSTALLED),
        ] {
            self.invoke(
                &format!("{MOCK}{}", self.install),
                &format!("transport-{mode}"),
                message,
                mode == "ok",
                &[("MODE", mode)],
            )?;
            if mode == "race" {
                fs::remove_dir(dest)?;
            }
            if mode == "ok" {
                self.run(&["/bin/sh"], self.remove, true, REMOVED, &[])?;
            }
            ensure!(names(self.base)? == initial, "leftovers from {mode}");
        }
        Ok(())
    }
    fn layout(&mut self, version: &str) -> Result<()> {
        let root = self.base;
        let leaf = "データ専用 Trial";
        let dest = root.join(leaf);
        let binary = dest.join("kakikake");
        let guide = dest.join("README.md");
        let guide_ja = dest.join("README-ja.md");
        let notices = dest.join("THIRD-PARTY-NOTICES.txt");
        let receipt = dest.join(".kakikake-preview");
        self.env.insert(DEST, p(&dest).into());
        let install = self.install;
        let remove = self.remove;
        ensure!(
            install
                .split_once("\ncheck_runtime()")
                .context("check_runtime")?
                .0
                == remove.split_once("\ncheck_idle()").context("check_idle")?.0,
            "shared checks diverged"
        );
        let outside = root.join("unrelated");
        fs::create_dir(&outside)?;
        let note = outside.join("notes.md");
        fs::write(&note, b"leave this other file alone")?;
        let original = entries(&outside)?;
        self.invoke(remove, "absent", "Nothing removed", true, &[])?;
        for choice in [
            "",
            "relative",
            p(&root.join("missing/folder")),
            &format!("{}/../x", p(root)),
        ] {
            self.refuse("invalid-path", &[(DEST, choice)])?;
        }
        self.refuse("existing-data", &[(DEST, p(&outside))])?;
        let other = outside.join("new");
        self.refuse("data-dir", &[(HOME, p(&outside)), (DEST, p(&other))])?;
        let alias = root.join("alias");
        symlink(&outside, &alias)?;
        for data in [
            format!("{}//unrelated", p(root)),
            format!("{}/./unrelated", p(root)),
            format!("{}//", p(&outside)),
            format!("{}/././/", p(&outside)),
            p(&alias).into(),
            p(&alias.join("new/more")).into(),
        ] {
            self.refuse("aliased-storage", &[(HOME, &data), (DEST, p(&other))])?;
        }
        fs::remove_file(alias)?;
        self.refuse("parent-of-data", &[(HOME, p(&dest.join("records")))])?;
        fs::create_dir(&dest)?;
        let aliases: Vec<_> = [
            root.join(leaf.to_lowercase()),
            root.join(leaf.nfd().collect::<String>()),
        ]
        .into_iter()
        .filter(|s| same_file(s, &dest))
        .collect();
        fs::remove_dir(&dest)?;
        for spelling in &aliases {
            self.invoke(
                install,
                "future-alias",
                "Kakikake:",
                false,
                &[(HOME, p(&spelling.join("data")))],
            )?;
        }
        self.refuse("reserved-ledger", &[(DEST, p(&root.join("vaults-v1")))])?;
        ensure!(entries(&outside)? == original, "wrote to management folder");
        symlink(&outside, &dest)?;
        self.refuse("directory-link", &[])?;
        self.refuse("ancestor-link", &[(DEST, p(&dest.join("new")))])?;
        fs::remove_file(&dest)?;
        symlink(root.join("missing"), &dest)?;
        self.refuse("broken-link", &[])?;
        fs::remove_file(&dest)?;
        self.invoke(
            install,
            "wrong-archive",
            "SHA-256 mismatch",
            false,
            &[(ARCHIVE, p(&note))],
        )?;
        self.invoke(
            install,
            "missing-archive",
            "regular archive",
            false,
            &[(ARCHIVE, p(&root.join("missing")))],
        )?;
        self.invoke(
            &format!("uname() {{ echo unknown; }}\n{install}"),
            "unsupported",
            "Supported targets",
            false,
            &[],
        )?;
        self.invoke(
            install
                .strip_suffix("install_preview\n")
                .context("installer entry point")?,
            "interrupted-script",
            "",
            true,
            &[],
        )?;
        let initial = std::collections::BTreeSet::from(["unrelated".to_string()]);
        ensure!(names(root)? == initial, "unexpected staging");
        self.invoke(install, "first", INSTALLED, true, &[])?;
        ensure!(
            names(&dest)?
                == [
                    "kakikake",
                    "README.md",
                    "README-ja.md",
                    "THIRD-PARTY-NOTICES.txt",
                    ".kakikake-preview"
                ]
                .map(String::from)
                .into(),
            "unexpected install layout"
        );
        let installed = entries(&dest)?;
        self.invoke(install, "same", "already installed", true, &[])?;
        self.run(&[p(&binary), "--help"], "", true, "Kakikake", &[])?;
        ensure!(!root.join("unused").exists(), "help created a working area");
        self.history(&binary)?;
        self.passed
            .borrow_mut()
            .extend(["help".into(), "read-history".into()]);
        ensure!(entries(&dest)? == installed, "reinstall changed files");
        {
            let _held = File::open(&binary)?;
            self.invoke(remove, "in-use", "in use", false, &[])?;
        }
        for name in [".hidden", "unrelated.txt"] {
            let extra = dest.join(name);
            fs::write(&extra, b"keep")?;
            self.refuse("extra", &[])?;
            ensure!(fs::read(&extra)? == b"keep", "extra file lost");
            fs::remove_file(extra)?;
        }
        let backup = root.join("stored-guide");
        fs::rename(&guide, &backup)?;
        self.refuse("missing", &[])?;
        symlink(&backup, &guide)?;
        self.refuse("link", &[])?;
        fs::remove_file(&guide)?;
        fs::rename(&backup, &guide)?;
        fs::hard_link(&guide, &backup)?;
        self.refuse("hard-link", &[])?;
        fs::remove_file(backup)?;
        for file in [&guide, &guide_ja, &notices] {
            let name = file.file_name().unwrap().to_string_lossy();
            let content = fs::read(file)?;
            fs::write(file, b"changed")?;
            self.refuse(&format!("changed-{name}"), &[])?;
            ensure!(fs::read(file)? == b"changed", "modified file lost");
            fs::write(file, content)?;
            let _held = File::open(file)?;
            self.invoke(remove, &format!("{name}-in-use"), "in use", false, &[])?;
        }
        self.refuse("overlap-after-install", &[(HOME, p(&dest))])?;
        for data in [
            format!("{}//", p(root)),
            format!("{}/./", p(root)),
            format!("{}//", p(&dest)),
            format!("{}/./records", p(&dest)),
        ] {
            self.refuse("overlap-alias-after-install", &[(HOME, &data)])?;
        }
        self.invoke(
            install,
            "similar-name",
            "already installed",
            true,
            &[(HOME, &format!("{}-notes", p(&dest)))],
        )?;
        let interrupted = root.join(format!(".kakikake-removing-{leaf}"));
        for spelling in &aliases {
            self.refuse(
                "existing-alias",
                &[(HOME, p(spelling)), (DEST, p(&dest.join("pkg")))],
            )?;
            self.refuse("ancestor-alias", &[(HOME, p(&spelling.join("records")))])?;
        }
        fs::create_dir(&interrupted)?;
        self.refuse("partial-removal", &[])?;
        let detached = interrupted.join(leaf);
        fs::rename(&dest, &detached)?;
        for spelling in std::iter::once(&dest).chain(&aliases) {
            self.refuse("detached-alias", &[(DEST, p(spelling))])?;
            ensure!(
                !dest.exists() && entries(&detached)? == installed,
                "detached files changed"
            );
        }
        fs::rename(detached, &dest)?;
        fs::remove_dir(interrupted)?;
        let old = root.join("stored-receipt");
        fs::rename(&receipt, &old)?;
        self.refuse("unmanaged", &[])?;
        fs::rename(old, &receipt)?;
        let moved = root.join("moved");
        fs::rename(&dest, &moved)?;
        self.refuse("moved", &[(DEST, p(&moved))])?;
        fs::rename(moved, &dest)?;
        self.invoke(
            remove
                .strip_suffix("remove_preview\n")
                .context("uninstaller entry point")?,
            "interrupted-removal-script",
            "",
            true,
            &[],
        )?;
        ensure!(
            entries(&dest)? == installed,
            "refused operation changed files"
        );
        self.invoke(remove, "remove", REMOVED, true, &[])?;
        self.invoke(remove, "again", "Nothing removed", true, &[])?;
        ensure!(names(root)? == initial, "incomplete removal");
        self.transport(&dest, version)?;
        ensure!(entries(&outside)? == original, "unrelated file changed");
        fs::remove_file(note)?;
        fs::remove_dir(outside)?;
        self.report("installation");
        Ok(())
    }

    fn report(&self, group: &str) {
        let passed = self.passed.borrow();
        println!(
            "{} {group} checks passed: {}",
            passed.len(),
            passed.join(", ")
        );
    }

    fn path(&mut self, version: &str) -> Result<()> {
        let root = self.base;
        let home = root.join("ホーム test '[]");
        fs::create_dir(&home)?;
        self.env.insert("HOME", p(&home).into());
        self.env.insert("SHELL", "/bin/bash".into());
        let parent = home.join(".kakikake-preview");
        let dest = parent.join(version);
        let bin = parent.join("bin");
        let command = bin.join("kakikake");
        let env = parent.join("env");
        let marker = parent.join(".kakikake-path");
        let bashrc = home.join(".bashrc");
        let profile = home.join(".profile");
        let login = home.join(".bash_profile");
        let zshrc = home.join(".zshrc");
        let original = b"# No trailing newline";
        fs::write(&bashrc, original)?;
        fs::write(&login, b"# bash login\n")?;
        fs::write(&profile, b"# never touch this\n")?;
        let old = (profile.metadata()?.ino(), fs::read(&profile)?);
        let (install, remove) = (self.install, self.remove);
        let reject =
            |label: &str, vars: Vars| self.invoke(install, label, "Kakikake:", false, vars);
        self.invoke(install, "first-path", SOURCE, true, &[])?;
        let installed = entries(&dest)?;
        ensure!(
            same_file(&command, &dest.join("kakikake")),
            "unexpected command"
        );
        ensure!(
            fs::read(&profile)? == b"# never touch this\n" && !zshrc.exists(),
            "changed unrelated shell"
        );
        let snapshot = || -> Result<Vec<_>> {
            [&bashrc, &login, &profile, &marker, &env, &command]
                .iter()
                .map(|f| Ok((f.symlink_metadata()?.ino(), f.metadata()?.modified()?)))
                .collect()
        };
        let before = snapshot()?;
        self.invoke(
            install,
            "path-again",
            SOURCE,
            true,
            &[("PATH", &format!("{}:{PATH}", p(&bin)))],
        )?;
        ensure!(
            before == snapshot()?,
            "idempotent install changed PATH files"
        );
        self.shell(
            &[
                "/bin/bash",
                "--noprofile",
                "--norc",
                "-c",
                &format!(r#"{SOURCE}; first=$PATH; {SOURCE}; test "$first" = "$PATH" && {HELP}"#),
            ],
            "immediate",
            &[],
        )?;
        self.shell(
            &["/bin/bash", "--noprofile", "-ic", HELP],
            "bash-interactive",
            &[],
        )?;
        self.shell(
            &[
                "/bin/bash",
                "-c",
                &format!(r#". "$HOME/.bash_profile"; {HELP}"#),
            ],
            "bash-login",
            &[],
        )?;
        for item in [&bin, &env, &bashrc, &marker] {
            self.refuse("reserved-path", &[(HOME, p(&item.join("records")))])?;
        }
        for item in [&bashrc, &marker, &env] {
            let data = fs::read_to_string(item)?;
            let changed = if item == &bashrc {
                data.replace("PATH", "changed")
            } else {
                format!("{data}# extra\n")
            };
            fs::write(item, &changed)?;
            self.refuse("changed-path", &[])?;
            ensure!(
                fs::read_to_string(item)? == changed,
                "lost modified PATH file"
            );
            fs::write(item, data)?;
        }
        for item in [&bashrc, &marker, &env, &command] {
            let saved = root.join("away");
            fs::rename(item, &saved)?;
            symlink(&saved, item)?;
            self.refuse("linked-path", &[])?;
            ensure!(item.is_symlink(), "removed a replacement link");
            fs::remove_file(item)?;
            fs::rename(saved, item)?;
        }
        let stop = parent.join(".kakikake-path-changing");
        fs::create_dir(&stop)?;
        self.refuse("unfinished-path", &[])?;
        fs::remove_dir(stop)?;
        ensure!(entries(&dest)? == installed, "PATH checks modified package");
        let tail = b"export EXTRA=1";
        let append = |file: &Path| {
            fs::OpenOptions::new()
                .append(true)
                .open(file)?
                .write_all(tail)
        };
        append(&login)?;
        self.invoke(remove, "path-remove", REMOVED, true, &[(DEST, p(&dest))])?;
        ensure!(
            fs::read(&bashrc)? == original
                && fs::read(&login)? == [b"# bash login\n".as_slice(), tail].concat(),
            "lost original or additions"
        );
        ensure!(
            (profile.metadata()?.ino(), fs::read(&profile)?) == old,
            "changed inactive profile"
        );
        ensure!(names(&parent)?.is_empty(), "PATH remnants");
        for item in [&bashrc, &profile, &login] {
            fs::remove_file(item)?;
        }
        for item in [&bin, &env, &bashrc, &marker] {
            reject("planned-path-overlap", &[(HOME, p(&item.join("records")))])?;
        }
        let conflict = root.join("kakikake");
        let body = b"#!/bin/sh\nexit 1\n";
        fs::write(&conflict, body)?;
        fs::set_permissions(&conflict, fs::Permissions::from_mode(0o700))?;
        reject("other-command", &[("PATH", &format!("{}:{PATH}", p(root)))])?;
        symlink(&conflict, &bashrc)?;
        reject("profile-link", &[])?;
        fs::remove_file(&bashrc)?;
        fs::hard_link(&conflict, &bashrc)?;
        reject("profile-hardlink", &[])?;
        fs::remove_file(&bashrc)?;
        ensure!(fs::read(&conflict)? == body, "changed unrelated file");
        fs::remove_file(conflict)?;
        ensure!(names(&parent)?.is_empty(), "published despite conflict");
        reject("unsupported-shell", &[("SHELL", "/usr/bin/fish")])?;
        reject(
            "custom-zdotdir",
            &[("SHELL", "/bin/zsh"), ("ZDOTDIR", p(root))],
        )?;
        let zsh = &[("SHELL", "/bin/zsh")];
        let bsd_install = format!("{BSD_HEAD}{install}");
        let bsd_remove = format!("{BSD_HEAD}{remove}");
        self.invoke(install, "path-zsh", SOURCE, true, zsh)?;
        ensure!(
            zshrc.is_file() && !bashrc.exists() && !profile.exists(),
            "zsh startup files"
        );
        let first = fs::read(&zshrc)?;
        self.invoke(&bsd_install, "first-line-repeat", SOURCE, true, zsh)?;
        ensure!(
            fs::read(&zshrc)? == first,
            "first line changed on reinstall"
        );
        self.shell(
            &["/bin/sh", "-c", &format!(r#". "$HOME/.zshrc"; {HELP}"#)],
            "zsh-hook-in-sh",
            &[],
        )?;
        if Path::new("/bin/zsh").is_file() {
            self.shell(&["/bin/zsh", "-d", "-ic", HELP], "zsh-interactive", zsh)?;
        }
        append(&zshrc)?;
        self.invoke(&bsd_install, "first-line-repeat-tail", SOURCE, true, zsh)?;
        ensure!(
            fs::read(&zshrc)? == [first.as_slice(), tail].concat(),
            "text after first line"
        );
        self.invoke(&bsd_remove, "path-zsh-remove", REMOVED, true, &[])?;
        ensure!(fs::read(&zshrc)? == tail, "lost user text");
        fs::remove_file(&zshrc)?;
        fs::write(&bashrc, b"")?;
        fs::write(&profile, original)?;
        self.invoke(install, "empty-bash", SOURCE, true, &[])?;
        self.invoke(&bsd_install, "empty-bash-repeat", SOURCE, true, &[])?;
        append(&profile)?;
        self.invoke(&bsd_remove, "empty-bash-remove", REMOVED, true, &[])?;
        ensure!(
            fs::read(&bashrc)?.is_empty()
                && fs::read(&profile)? == [original.as_slice(), b"\n", tail].concat(),
            "empty file or line endings"
        );
        fs::remove_file(bashrc)?;
        fs::remove_file(profile)?;
        self.invoke(install, "new-bash", SOURCE, true, &[])?;
        self.invoke(&bsd_install, "new-bash-repeat", SOURCE, true, &[])?;
        self.invoke(&bsd_remove, "new-bash-remove", REMOVED, true, &[])?;
        fs::remove_dir(parent)?;
        fs::remove_dir(home)?;
        self.report("PATH");
        Ok(())
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.metadata(),b.metadata()),(Ok(x),Ok(y)) if x.ino()==y.ino() && x.dev()==y.dev())
}
fn entries(path: &Path) -> Result<BTreeMap<String, (u64, String)>> {
    names(path)?
        .into_iter()
        .map(|name| {
            let file = path.join(&name);
            Ok((name, (file.metadata()?.ino(), digest(fs::read(&file)?))))
        })
        .collect()
}

pub fn run(dist: Distribution) -> Result<()> {
    dist.verify()?;
    let suffix = match std::env::consts::OS {
        "macos" => "macos-arm64",
        "linux" => "ubuntu-x86_64",
        _ => anyhow::bail!("macOS or Linux required"),
    };
    let dir = dist.dir.canonicalize()?;
    let archive = dir.join(format!("kakikake-{}-{suffix}.tar.gz", dist.version));
    let install = fs::read_to_string(dir.join("install.sh"))?;
    let remove = fs::read_to_string(dir.join("uninstall.sh"))?;
    let tmp = cli::temp("kakikake-inst-check-")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))?;
    let base = tmp.path();
    let checks = || Checks {
        base,
        install: &install,
        remove: &remove,
        env: BTreeMap::from([
            ("PATH", PATH.to_owned()),
            (ARCHIVE, p(&archive).to_owned()),
            (HOME, p(&base.join("unused")).to_owned()),
        ]),
        passed: RefCell::default(),
    };
    let result = checks()
        .layout(&dist.version)
        .and_then(|_| checks().path(&dist.version))
        .and_then(|_| {
            ensure!(names(base)?.is_empty(), "unexpected test leftovers");
            Ok(())
        });
    if let Err(err) = result {
        let dir = tmp.keep();
        return Err(err.context(format!("inspect the isolated fixture at {}", dir.display())));
    }
    tmp.close()?;
    Ok(())
}
