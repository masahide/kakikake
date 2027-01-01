use anyhow::{Result, ensure};

pub const NOTICE: &str = ".Kakikake-出力未完了.txt";
const MESSAGE: &str = "このフォルダの出力は完了していません。原本と既存の控えを残し、新しい出力先でもう一度実行してください。\r\n";

pub const POINTS: [&str; 28] = [
    "directory",
    "notice_open",
    "notice_half",
    "notice_written",
    "ready",
    "renaming",
    "renamed",
    "published",
    "notice_checked",
    "plain_open",
    "half",
    "plain_checked",
    "all_checked",
    "first_kept",
    "all_kept",
    "done",
    "one_done",
    "first",
    "index",
    "key_open",
    "key_half",
    "key_written",
    "key_checked",
    "key_kept",
    "key_saved",
    "first_delete",
    "before_commit",
    "committed",
];

const SINGLE: [&str; 4] = ["plain_open", "half", "plain_checked", "one_done"];
const BACKUP: [&str; 14] = [
    "directory",
    "half",
    "first",
    "index",
    "key_open",
    "key_half",
    "key_written",
    "key_checked",
    "key_kept",
    "key_saved",
    "ready",
    "renaming",
    "renamed",
    "published",
];

fn groups() -> Vec<(&'static str, Vec<&'static str>)> {
    let marked = &POINTS[..16];
    let tx = &POINTS[25..];
    vec![
        ("one_export", marked.to_vec()),
        (
            "empty_export",
            [&POINTS[..9], &["all_checked", "all_kept", "done"]].concat(),
        ),
        ("export", marked.to_vec()),
        ("restore", marked.to_vec()),
        ("single", SINGLE.to_vec()),
        ("backup", BACKUP.to_vec()),
        ("rescue", marked.to_vec()),
        ("release", tx.to_vec()),
        ("discard", tx.to_vec()),
    ]
}

pub fn check_groups() -> Result<usize> {
    let mut unique = vec![];
    let mut count = 0;
    for (_, points) in groups() {
        for point in points {
            count += 1;
            if !unique.contains(&point) {
                unique.push(point);
            }
        }
    }
    ensure!(
        count == 100 && unique == POINTS,
        "output interruption matrix"
    );
    Ok(count)
}

use super::{Tree, directory, instrument::exit_code};
use crate::{
    cli::{self, Cli, items, p, string},
    files::{check_path, digest, file_info, names, read, write_new},
};
use anyhow::Context;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

fn tree(root: &Path) -> Result<Tree> {
    directory(root)?;
    let mut result = Tree::new();
    for item in walkdir::WalkDir::new(root) {
        let item = item?;
        let file = item.path();
        if item.file_type().is_dir() {
            check_path(file, true)?;
        } else {
            let name = file
                .strip_prefix(root)?
                .to_str()
                .context("fixture path")?
                .replace('\\', "/");
            result.insert(name, read(file)?);
        }
    }
    Ok(result)
}

#[derive(PartialEq)]
struct Stamp {
    id: (u32, u32, u32),
    created: SystemTime,
    modified: SystemTime,
    size: u64,
    hash: Option<String>,
}
impl Stamp {
    fn new(path: &Path, hash: Option<String>) -> Result<Self> {
        check_path(path, hash.is_none())?;
        let f = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let id = file_info(&f)?;
        let m = f.metadata()?;
        Ok(Self {
            id: (id.dwVolumeSerialNumber, id.nFileIndexHigh, id.nFileIndexLow),
            created: m.created()?,
            modified: m.modified()?,
            size: m.len(),
            hash,
        })
    }
}

struct Protected {
    roots: Vec<PathBuf>,
    snapshot: BTreeMap<PathBuf, Stamp>,
}
impl Protected {
    fn new(paths: &[&Path]) -> Result<Self> {
        let roots: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
        let snapshot = Self::state(&roots)?;
        Ok(Self { roots, snapshot })
    }
    fn state(roots: &[PathBuf]) -> Result<BTreeMap<PathBuf, Stamp>> {
        let mut state = BTreeMap::new();
        for path in roots {
            if path.is_file() {
                state.insert(path.clone(), Stamp::new(path, Some(digest(read(path)?)))?);
            } else {
                state.insert(path.clone(), Stamp::new(path, None)?);
                for (name, bytes) in tree(path)? {
                    let file = path.join(name);
                    state.insert(file.clone(), Stamp::new(&file, Some(digest(bytes)))?);
                }
            }
        }
        Ok(state)
    }
    fn check(&self) -> Result<()> {
        ensure!(
            Self::state(&self.roots)? == self.snapshot,
            "protected input or output changed"
        );
        Ok(())
    }
}

struct Outside<'a> {
    base: &'a Path,
    before: BTreeMap<String, String>,
    markers: Vec<&'a [u8]>,
}
impl<'a> Outside<'a> {
    fn new(base: &'a Path, want: &'a Tree) -> Result<Self> {
        let before = tree(base)?
            .into_iter()
            .map(|(n, d)| (n, digest(d)))
            .collect();
        let markers = want.values().map(|d| &d[..d.len() / 2]).collect();
        Ok(Self {
            base,
            before,
            markers,
        })
    }
    fn check(&self, allowed: &[&Path]) -> Result<()> {
        for (name, data) in tree(self.base)? {
            let path = self.base.join(&name);
            if allowed.iter().any(|p| path.starts_with(p))
                || self.before.get(&name) == Some(&digest(&data))
            {
                continue;
            }
            ensure!(
                (name.starts_with("home-A/") || name.starts_with("home-B/"))
                    && matches!(
                        path.file_name().and_then(|s| s.to_str()),
                        Some("ledger.db" | "ledger.db-wal" | "ledger.db-shm")
                    ),
                "unexpected file outside destination"
            );
            ensure!(
                !self
                    .markers
                    .iter()
                    .any(|m| data.windows(m.len()).any(|b| b == *m)),
                "unexpected cleartext"
            );
        }
        Ok(())
    }
}

struct Case {
    base: PathBuf,
    a: Cli,
    b: Cli,
    check: Cli,
    stops: PathBuf,
    remote: PathBuf,
    vault_key: PathBuf,
    dest: PathBuf,
    key: PathBuf,
}

impl Case {
    fn new(work: &Path, base: &Path) -> Result<Self> {
        let base = directory(base)?;
        ensure!(
            base.parent() == Some(work.join("tmp").as_path()),
            "wrong test parent"
        );
        let pc = |name: &str| {
            let mut pc = Cli::new(&work.join("control.exe"), &base, name);
            pc.root = base.join(format!("work-{name}"));
            // The interrupted-output assertions compare the Japanese notice byte for byte.
            pc.language = Some("ja");
            pc.timeout = 80;
            pc
        };
        Ok(Self {
            a: pc("A"),
            b: pc("B"),
            check: pc("check"),
            stops: work.join("stops.exe"),
            remote: base.join("remote.git"),
            vault_key: base.join("vault.kr"),
            dest: base.join("result"),
            key: base.join("result.kr"),
            base,
        })
    }
    fn register(&self, pc: &Cli, name: &str, git: bool) -> Result<()> {
        fs::create_dir(&pc.root)?;
        let mut args = vec![
            "vault",
            if name == "B" { "join" } else { "init" },
            p(&pc.root),
            "--device",
            name,
        ];
        if git {
            args.extend(["--git", p(&self.remote), "--key-file", p(&self.vault_key)]);
        }
        pc.run(&args)?;
        Ok(())
    }
    fn interrupt(
        &self,
        pc: &Cli,
        args: &[&str],
        point: &str,
        confirmed: bool,
        detached: bool,
    ) -> Result<()> {
        let mut args = args.to_vec();
        let preview;
        if confirmed {
            preview = pc.run(&[&args[..], &["--preview"]].concat())?;
            args.extend(["--confirm", string(&preview["confirmation_id"])?]);
        }
        let mut special = pc.clone();
        special.exe = self.stops.clone();
        let result = cli::run(
            special
                .command(&args, detached)
                .env("KK_OUTPUT_STOP", point),
            &[],
            80,
        )?;
        ensure!(
            result.status.code() == Some(exit_code(point))
                && result.stderr.is_empty()
                && result.stdout.is_empty(),
            "wrong stop {point}, code {:?}",
            result.status.code()
        );
        Ok(())
    }
    fn stages(&self) -> Result<Vec<PathBuf>> {
        Ok(names(&self.base)?
            .iter()
            .filter(|n| n.starts_with(".kakikake-") && n.ends_with(".tmp"))
            .map(|s| self.base.join(s))
            .collect())
    }
    fn residual(&self, point: &str) -> Result<PathBuf> {
        let stages = self.stages()?;
        let public = matches!(point, "renamed" | "published");
        ensure!(
            stages.len() == usize::from(!public),
            "unexpected staging count"
        );
        ensure!(
            self.dest.symlink_metadata().is_ok() == public,
            "wrong public state"
        );
        Ok(if public {
            self.dest.clone()
        } else {
            stages[0].clone()
        })
    }
    fn verify(&self, src: &Path, key: &Path, want: &Tree) -> Result<()> {
        let doc = self.check.call(
            &["backup", "verify", "--from", p(src), "--key-file", p(key)],
            &[],
            0,
            true,
        )?;
        ensure!(doc["complete"] == true, "backup incomplete");
        let index = names(&self.base)?
            .iter()
            .filter(|s| s.starts_with("verify-"))
            .count();
        let restore = self.base.join(format!("verify-{index}"));
        let doc = self.check.call(
            &[
                "restore",
                "--from",
                p(src),
                "--key-file",
                p(key),
                "--to",
                p(&restore),
            ],
            &[],
            0,
            true,
        )?;
        ensure!(
            doc["complete"] == true && tree(&restore)? == *want,
            "backup round trip"
        );
        Ok(())
    }
    fn plain(&self, point: &str, want: &Tree) -> Result<PathBuf> {
        let staged = POINTS[..6].contains(&point);
        let root = if staged {
            let path = self.residual(point)?;
            check_path(&path, true)?;
            let expected = if point == "directory" {
                BTreeSet::new()
            } else {
                BTreeSet::from([NOTICE.to_owned()])
            };
            ensure!(names(&path)? == expected, "unexpected entry before rename");
            path
        } else {
            ensure!(self.stages()?.is_empty(), "unexpected plaintext stage");
            self.dest.clone()
        };
        let mut files = tree(&root)?;
        let notice = files.remove(NOTICE);
        let expected = match point {
            "directory" | "done" => None,
            "notice_open" => Some(&b""[..]),
            "notice_half" => Some(&MESSAGE.as_bytes()[..MESSAGE.len() / 2]),
            _ => Some(MESSAGE.as_bytes()),
        };
        ensure!(
            notice.as_deref() == expected,
            "wrong marker bytes at {point}"
        );
        match point {
            "all_kept" | "done" => ensure!(files == *want, "wrong completed output"),
            "first_kept" => ensure!(
                files.len() == 1 && files.iter().all(|(k, v)| want.get(k) == Some(v)),
                "first commit differs"
            ),
            _ => ensure!(files.is_empty(), "file survived before first commit"),
        }
        println!(
            "{} notice {:?}, visible records {}",
            if staged { "stage" } else { "destination" },
            notice.as_ref().map(Vec::len),
            files.len()
        );
        Ok(root)
    }

    fn inspect_backup(&self, point: &str, residue: &Path, want: &Tree) -> Result<()> {
        let files = tree(residue)?;
        for (name, body) in &files {
            ensure!(
                name.ends_with(".kk") && body.starts_with(b"KKG1"),
                "non-archive file in encrypted staging"
            );
            for data in want.values() {
                let marker = &data[..data.len() / 2];
                ensure!(
                    !body.windows(marker.len()).any(|s| s == marker),
                    "plaintext in archive"
                );
            }
        }
        match point {
            "directory" => ensure!(files.is_empty(), "stage not empty"),
            "half" | "first" => ensure!(
                files.len() == 1 && !files.contains_key("index.kk"),
                "unexpected index"
            ),
            _ => ensure!(
                files.contains_key("index.kk") && files.len() == 3,
                "incomplete encrypted set"
            ),
        }
        if matches!(
            point,
            "key_kept" | "key_saved" | "ready" | "renaming" | "renamed" | "published"
        ) {
            ensure!(
                read(&self.key)?.len() == self.base.join("saved.kr").metadata()?.len() as usize,
                "full key missing"
            );
            self.verify(residue, &self.key, want)?;
        } else {
            ensure!(!self.key.try_exists()?, "uncommitted key left behind");
        }
        Ok(())
    }

    fn output(&self, action: &str, point: &str) -> Result<()> {
        self.register(&self.a, "A", false)?;
        let empty = self.base.join("empty");
        let empty_control = matches!(action, "one_export" | "empty_export");
        if empty_control {
            let doc = self.a.confirm(&["vault", "export", "--to", p(&empty)], 0)?;
            ensure!(
                doc["complete"] == true && items(&doc)?.is_empty() && names(&empty)?.is_empty(),
                "empty control"
            );
        }
        let mut want = Tree::from([
            ("first.md".into(), b"local draft one.".to_vec()),
            ("second.md".into(), b"local draft two.".to_vec()),
        ]);
        if action == "one_export" {
            want.remove("second.md");
        }
        if action == "empty_export" {
            want.clear();
        }
        let mut ids = BTreeMap::new();
        for (name, bytes) in &want {
            ids.insert(
                name.clone(),
                self.a.add("--new", name, std::str::from_utf8(bytes)?)?,
            );
        }
        let old = self.base.join("saved");
        let old_key = self.base.join("saved.kr");
        self.a.confirm(
            &[
                "backup",
                "create",
                "--to",
                p(&old),
                "--key-file",
                p(&old_key),
            ],
            0,
        )?;
        let previous = self.base.join("previous");
        self.a
            .confirm(&["vault", "export", "--to", p(&previous)], 0)?;
        ensure!(tree(&previous)? == want, "invalid existing output");
        let mut inputs = vec![self.a.root.as_path(), &old, &old_key, &previous];
        if empty_control {
            inputs.push(&empty);
        }
        let protect = Protected::new(&inputs)?;
        let log = self.a.run(&["log"])?;
        let outside = Outside::new(&self.base, &want)?;
        if action == "single" {
            let dest = self.base.join("one.md");
            let args = ["restore", &ids["first.md"], "--to", p(&dest)];
            self.interrupt(&self.a, &args, point, false, false)?;
            outside.check(&[&dest])?;
            ensure!(self.stages()?.is_empty(), "unexpected single-file stage");
            let complete = point == "one_done";
            ensure!(
                dest.try_exists()? == complete && !self.key.try_exists()?,
                "wrong single-file state"
            );
            if complete {
                let left = Protected::new(&[&dest])?;
                self.a.expect(&args, 6)?;
                left.check()?;
            } else {
                self.a.run(&args)?;
            }
            ensure!(read(&dest)? == want["first.md"], "single-file retry");
            outside.check(&[&dest])?;
            protect.check()?;
            ensure!(
                log["items"] == self.a.run(&["log"])?["items"],
                "versions changed"
            );
            return Ok(());
        }

        let attempt =
            |dest: &Path, key: &Path, stop: Option<&str>, exists: bool| -> Result<Value> {
                let args = match action {
                    "restore" => vec![
                        "restore",
                        "--from",
                        p(&old),
                        "--key-file",
                        p(&old_key),
                        "--to",
                        p(dest),
                    ],
                    "backup" => vec!["backup", "create", "--to", p(dest), "--key-file", p(key)],
                    _ => vec!["vault", "export", "--to", p(dest)],
                };
                let detached = action == "restore";
                if let Some(stage) = stop {
                    self.interrupt(
                        if detached { &self.check } else { &self.a },
                        &args,
                        stage,
                        !detached,
                        detached,
                    )?;
                    return Ok(Value::Null);
                }
                if detached {
                    return self
                        .check
                        .call(&args, &[], if exists { 6 } else { 0 }, true);
                }
                if exists {
                    return self.a.expect(&[&args[..], &["--preview"]].concat(), 6);
                }
                self.a.confirm(&args, 0)
            };
        attempt(&self.dest, &self.key, Some(point), false)?;
        let refuse = || -> Result<()> {
            ensure!(
                attempt(&self.dest, &self.key, None, true)?["error"]["code"] == "already_exists",
                "no overwrite protection"
            );
            Ok(())
        };
        if action != "backup" {
            let residue = self.plain(point, &want)?;
            outside.check(&[&residue])?;
            if empty_control {
                let looks_complete = self.dest.try_exists()? && names(&self.dest)?.is_empty();
                ensure!(
                    looks_complete == (want.is_empty() && point == "done"),
                    "mistaken for a successful empty export"
                );
            }
            let left = Protected::new(&[&residue])?;
            let retry = if residue == self.dest {
                refuse()?;
                self.base.join("new")
            } else {
                self.dest.clone()
            };
            if point != "done" {
                ensure!(
                    attempt(&retry, &self.key, None, false)?["complete"] == true
                        && tree(&retry)? == want,
                    "retry mismatch"
                );
                outside.check(&[&residue, &retry])?;
            }
            left.check()?;
        } else {
            let residue = self.residual(point)?;
            outside.check(&[&residue, &self.key])?;
            let kept = self.key.try_exists()?;
            let mut paths = vec![residue.as_path()];
            if kept {
                paths.push(&self.key);
            }
            let left = Protected::new(&paths)?;
            protect.check()?;
            self.inspect_backup(point, &residue, &want)?;
            if residue == self.dest || kept {
                refuse()?;
            }
            if residue != self.dest {
                let new_key = if kept {
                    self.base.join("new.kr")
                } else {
                    self.key.clone()
                };
                ensure!(
                    attempt(&self.dest, &new_key, None, false)?["complete"] == true,
                    "retry incomplete"
                );
                self.verify(&self.dest, &new_key, &want)?;
                if matches!(point, "key_half" | "key_kept") {
                    self.check.call(
                        &[
                            "backup",
                            "verify",
                            "--from",
                            p(&residue),
                            "--key-file",
                            p(&new_key),
                        ],
                        &[],
                        4,
                        true,
                    )?;
                }
            }
            left.check()?;
        }
        ensure!(
            log["items"] == self.a.run(&["log"])?["items"],
            "versions changed"
        );
        self.verify(&old, &old_key, &want)?;
        protect.check()
    }

    fn rescue(
        &self,
        point: &str,
        chosen: &str,
        want: &Tree,
        check: &impl Fn(bool) -> Result<()>,
    ) -> Result<()> {
        let rescue = ["sync", "resolve", chosen, "--rescue", p(&self.dest)];
        let release = [
            "sync",
            "resolve",
            chosen,
            "--release",
            p(&self.dest),
            "--preview",
        ];
        let outside = Outside::new(&self.base, want)?;
        self.interrupt(&self.b, &rescue, point, true, false)?;
        let residue = self.plain(point, want)?;
        outside.check(&[&residue])?;
        let left = Protected::new(&[&residue])?;
        check(true)?;
        if residue == self.dest {
            self.b.expect(&[&rescue[..], &["--preview"]].concat(), 6)?;
        } else {
            let missing = self.b.expect(&release, 1)?;
            ensure!(
                missing.get("confirmation_id").is_none(),
                "absent destination authorized"
            );
        }
        if point == "done" {
            self.b.run(&release)?;
        } else {
            let code = if point == "directory" { 6 } else { 1 };
            let rejected = self.b.expect(
                &[
                    "sync",
                    "resolve",
                    chosen,
                    "--release",
                    p(&residue),
                    "--preview",
                ],
                code,
            )?;
            if code == 1 {
                ensure!(
                    string(&rejected["error"]["message"])?.contains("未完了"),
                    "missing warning on release"
                );
            }
            ensure!(
                rejected.get("confirmation_id").is_none(),
                "incomplete rescue authorized"
            );
            check(true)?;
            let retry = if residue == self.dest {
                self.base.join("retried")
            } else {
                self.dest.clone()
            };
            self.b
                .confirm(&["sync", "resolve", chosen, "--rescue", p(&retry)], 0)?;
            ensure!(tree(&retry)? == *want, "repeated rescue incomplete");
            outside.check(&[&residue, &retry])?;
            let ticket = self.b.run(&[
                "sync",
                "resolve",
                chosen,
                "--release",
                p(&retry),
                "--preview",
            ])?;
            if point == "all_kept" {
                write_new(&retry.join(NOTICE), &read(&self.dest.join(NOTICE))?)?;
                self.b.expect(
                    &[
                        "sync",
                        "resolve",
                        chosen,
                        "--release",
                        p(&retry),
                        "--confirm",
                        string(&ticket["confirmation_id"])?,
                    ],
                    1,
                )?;
                check(true)?;
            }
        }
        left.check()?;
        check(true)
    }

    fn quarantine(&self, action: &str, point: &str) -> Result<()> {
        cli::bare(&self.base, &self.remote)?;
        self.register(&self.a, "A", true)?;
        let x = self.a.add("--new", "a.md", "base")?;
        let y = self.a.add("--new", "b.md", "base")?;
        ensure!(self.a.sync()?["sent"] == 2, "initial publication");
        self.register(&self.b, "B", true)?;
        let first = self.b.add("--to", &x, "red")?;
        self.b.add("--to", &first, "blue")?;
        self.b.add("--to", &y, "other")?;
        let purge = |id: &str| -> Result<String> {
            Ok(string(&self.a.confirm(&["vault", "purge", "--file", id], 0)?["file_id"])?.into())
        };
        let (chosen, other) = (purge(&x)?, purge(&y)?);
        ensure!(self.b.sync()?["sent"] == 0, "pending data published");
        let protect = Protected::new(&[&self.a.root, &self.b.root, &self.vault_key])?;
        let tip = || {
            cli::git(
                &self.remote,
                &[
                    "-c",
                    "core.hooksPath=/dev/null",
                    "--git-dir=.",
                    "rev-parse",
                    "--verify",
                    "refs/heads/kakikake-v1",
                ],
            )
        };
        let head = tip()?;
        let check = |pending: bool| -> Result<()> {
            let doc = self.b.run(&["status"])?;
            let list = doc["quarantines"].as_array().context("quarantines")?;
            let ids = list
                .iter()
                .map(|q| string(&q["quarantine_id"]))
                .collect::<Result<BTreeSet<_>>>()?;
            let mut expected = BTreeSet::from([other.as_str()]);
            if pending {
                expected.insert(&chosen);
            }
            ensure!(
                ids == expected && list.len() == expected.len(),
                "unexpected quarantine state"
            );
            protect.check()
        };
        check(true)?;
        let want = Tree::from([
            ("0001-edit.md".into(), b"base\nred".to_vec()),
            ("0002-edit.md".into(), b"base\nred\nblue".to_vec()),
        ]);
        ensure!(
            tree(&self.b.root)?
                == Tree::from([
                    ("a.md".into(), want["0002-edit.md"].clone()),
                    ("b.md".into(), b"base\nother".to_vec())
                ]),
            "unexpected local bytes"
        );
        let pending = action == "rescue";
        if pending {
            self.rescue(point, &chosen, &want, &check)?;
        } else {
            let mut args = vec!["sync", "resolve", &chosen];
            let rescue = if action == "release" {
                self.b
                    .confirm(&["sync", "resolve", &chosen, "--rescue", p(&self.dest)], 0)?;
                ensure!(tree(&self.dest)? == want, "wrong rescue before release");
                args.extend(["--release", p(&self.dest)]);
                Some(Protected::new(&[&self.dest])?)
            } else {
                args.push("--discard");
                None
            };
            self.interrupt(&self.b, &args, point, true, false)?;
            let rolled_back = point != "committed";
            check(rolled_back)?;
            if rolled_back {
                let replay = self.base.join("recovered");
                self.b
                    .confirm(&["sync", "resolve", &chosen, "--rescue", p(&replay)], 0)?;
                ensure!(tree(&replay)? == want, "rollback did not retain both edits");
                check(true)?;
                ensure!(
                    self.b.confirm(&args, 0)?["resolved"] == true,
                    "retry did not resolve"
                );
            }
            args.push("--preview");
            self.b.expect(&args, 3)?;
            self.b.expect(
                &[
                    "sync",
                    "resolve",
                    &chosen,
                    "--rescue",
                    p(&self.base.join("unexpected")),
                    "--preview",
                ],
                3,
            )?;
            check(false)?;
            if let Some(saved) = rescue {
                saved.check()?;
            }
        }
        ensure!(
            tip()? == head && self.b.sync()?["sent"] == 0,
            "remote changed or unexpected redistribution"
        );
        check(pending)?;
        let spare = self.base.join("independent");
        self.b
            .confirm(&["sync", "resolve", &other, "--rescue", p(&spare)], 0)?;
        ensure!(
            tree(&spare)? == Tree::from([("0001-edit.md".into(), b"base\nother".to_vec())]),
            "unrelated edit changed"
        );
        check(pending)
    }
}

pub fn suite(work: &Path) -> Result<()> {
    let tmp = directory(&work.join("tmp"))?;
    let mut count = 0;
    for (action, points) in groups() {
        for point in points {
            let folder = tempfile::Builder::new().prefix("lab-").tempdir_in(&tmp)?;
            let c = Case::new(work, folder.path())?;
            println!("case {action} {point}");
            let result = if matches!(action, "rescue" | "release" | "discard") {
                c.quarantine(action, point)
            } else {
                c.output(action, point)
            };
            result.with_context(|| format!("{action} {point}"))?;
            folder.close()?;
            count += 1;
        }
    }
    ensure!(count == 100, "case count");
    println!("Reproduced {count} isolated cases");
    Ok(())
}
