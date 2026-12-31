mod corpus;
mod recovery;
mod store;

use crate::{
    cli::{self, Cli, bare, git, items, p, reference, string},
    http::Loopback,
};
use anyhow::{Context, Result, ensure};
use corpus::note;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use store::Store;
use wait_timeout::ChildExt;

const BRANCH: &str = "refs/heads/kakikake-v1";
type Snapshot = BTreeMap<String, (String, usize)>;
type History = BTreeMap<String, (Vec<Value>, String)>;

#[derive(clap::ValueEnum, Clone, Copy, PartialEq)]
pub enum Backend {
    Git,
    Gcs,
}

#[derive(clap::Args)]
pub struct Options {
    executable: PathBuf,
    #[arg(value_enum)]
    backend: Backend,
    #[arg(long,default_value_t=1000,value_parser=clap::value_parser!(u32).range(2..=4998))]
    count: u32,
}

#[cfg(windows)]
fn peak_kib(child: &std::process::Child) -> Result<Option<usize>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let len = std::mem::size_of_val(&info) as u32;
    // Child owns the process handle until this function returns.
    if unsafe { GetProcessMemoryInfo(child.as_raw_handle(), &mut info, len) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(Some(info.PeakWorkingSetSize / 1024))
}
#[cfg(unix)]
fn peak_kib(_: &std::process::Child) -> Result<Option<usize>> {
    Ok(None)
}

/// Git supplies an unmodified receive-pack stream. Only the byte count is stored.
pub fn receive_pack(path: &Path) -> Result<()> {
    ensure!(
        path.file_name().is_some_and(|n| n == "meter.git") && path.join("measured").is_file(),
        "expected the test mirror"
    );
    let mut child = Command::new("git")
        .arg("receive-pack")
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().context("receive-pack stdin")?;
    let size = Arc::new(AtomicU64::new(0));
    let total = size.clone();
    // The pushing Git process closes stdin only after the server exits.
    thread::spawn(move || -> std::io::Result<()> {
        let mut buf = [0; 65536];
        let mut stdin = std::io::stdin().lock();
        loop {
            let n = stdin.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            total.fetch_add(n as u64, Ordering::Relaxed);
            input.write_all(&buf[..n])?;
            input.flush()?;
        }
    });
    let Some(status) = child.wait_timeout(Duration::from_secs(120))? else {
        cli::terminate(&mut child)?;
        anyhow::bail!("receive-pack timeout");
    };
    ensure!(status.success(), "receive-pack");
    fs::write(
        path.join("measured"),
        size.load(Ordering::Relaxed).to_string(),
    )?;
    Ok(())
}

struct Trial {
    base: PathBuf,
    exe: PathBuf,
    store: Store,
    server: Option<Loopback>,
    remote: PathBuf,
    mirror: PathBuf,
}

impl Trial {
    fn new(exe: &Path, base: &Path, backend: Backend) -> Result<Self> {
        let store = Store::default();
        let remote = base.join("store.git");
        let mirror = base.join("meter.git");
        let server = if backend == Backend::Gcs {
            Some(store.serve()?)
        } else {
            bare(base, &remote)?;
            bare(base, &mirror)?;
            None
        };
        Ok(Self {
            base: base.into(),
            exe: exe.into(),
            store,
            server,
            remote,
            mirror,
        })
    }
    fn pc(&self, name: &str) -> Cli {
        let mut pc = Cli::new(&self.exe, &self.base, name);
        pc.timeout = 3600;
        pc
    }
    fn backend(&self) -> Vec<&str> {
        if let Some(server) = &self.server {
            vec![
                "--gcs",
                "gs://probe-local/pack-test",
                "--gcs-emulator",
                &server.address,
            ]
        } else {
            vec!["--git", p(&self.remote)]
        }
    }
    fn register(&self, name: &str, op: &str, extra: &[&str]) -> Result<(Value, Option<usize>)> {
        let pc = self.pc(name);
        self.measure(
            &pc,
            &[
                &[
                    "vault",
                    op,
                    p(&pc.root),
                    "--device",
                    name,
                    "--key-file",
                    p(&self.base.join("recovery.kr")),
                ][..],
                &self.backend(),
                extra,
            ]
            .concat(),
        )
    }
    fn measure(&self, pc: &Cli, args: &[&str]) -> Result<(Value, Option<usize>)> {
        let mut child = cli::spawn(&mut pc.command(args, false), false)?;
        let result = cli::collect(&mut child, &[], pc.timeout)?;
        Ok((cli::json(result, 0, args[0])?, peak_kib(&child)?))
    }
    fn traffic(&self) -> Result<u64> {
        let meter = self.mirror.join("measured");
        fs::write(&meter, "0")?;
        let path = p(&std::env::current_exe()?)
            .replace('\\', "/")
            .replace('\'', "'\\''");
        let receiver = format!("--receive-pack='{path}' receive-pack");
        git(
            &self.base,
            &[
                "--git-dir",
                p(&self.remote),
                "push",
                "--quiet",
                "--no-verify",
                &receiver,
                p(&self.mirror),
                &format!("{BRANCH}:{BRANCH}"),
            ],
        )?;
        let n = fs::read_to_string(meter)?.parse()?;
        ensure!(n > 0, "no measured Git traffic");
        Ok(n)
    }
    fn snapshot(&self) -> Result<Snapshot> {
        if self.server.is_some() {
            return Ok(self.store.snapshot());
        }
        let listing = git(
            &self.base,
            &["--git-dir", p(&self.remote), "ls-tree", "-rl", BRANCH],
        )?;
        let mut result = Snapshot::new();
        for line in std::str::from_utf8(&listing)?.lines() {
            let f: Vec<_> = line.split_whitespace().collect();
            ensure!(f.len() == 5, "ls-tree");
            result.insert(f[4].into(), (f[2].into(), f[3].parse()?));
        }
        Ok(result)
    }
    fn history(&self, name: &str, count: usize) -> Result<History> {
        let pc = self.pc(name);
        let log = pc.run(&["log", "--limit", "5000"])?;
        let ids = items(&log)?
            .iter()
            .map(reference)
            .collect::<Result<Vec<_>>>()?;
        ensure!(ids.len() == count, "history length");
        let mut history = History::new();
        for group in ids.chunks(100) {
            let mut args = vec!["show"];
            args.extend(group.iter().map(String::as_str));
            for item in items(&pc.run(&args)?)? {
                let parents = item["previous_refs"].as_array().context("previous_refs")?;
                ensure!(
                    history
                        .insert(
                            reference(item)?,
                            (parents.clone(), string(&item["text"])?.into())
                        )
                        .is_none(),
                    "duplicate version"
                );
            }
        }
        ensure!(history.len() == count, "history count");
        Ok(history)
    }
    fn report(&self, mut record: Value, elapsed: Duration, peak: Option<usize>) -> Result<()> {
        record["seconds"] = json!((elapsed.as_secs_f64() * 1000.0).round() / 1000.0);
        record["peak_kib"] = json!(peak);
        if self.server.is_some() {
            let counts = self.store.counts();
            record["requests"] = json!(counts.values().sum::<usize>());
            record["operations"] = json!(counts);
        } else if let Some(sent) = record["sent"].as_u64() {
            record["git_push_bytes"] = json!(if sent > 0 { self.traffic()? } else { 0 });
        }
        println!("{record}");
        Ok(())
    }
    fn run(&self, count: usize) -> Result<()> {
        self.register("A", "init", &[])?;
        if self.server.is_none() {
            self.traffic()?;
        }
        let a = self.pc("A");
        let b = self.pc("B");
        let mut previous = self.snapshot()?;
        for (stage, changes) in [("first", count), ("edit", 2), ("noop", 0)] {
            for i in 0..changes {
                fs::write(a.root.join(format!("{i:05}.md")), note(i, stage == "edit"))?;
            }
            self.store.clear();
            let start = Instant::now();
            let (doc, peak) = self.measure(&a, &["sync"])?;
            let elapsed = start.elapsed();
            let snapshot = self.snapshot()?;
            ensure!(doc["sent"] == changes, "{stage}: sent {}", doc["sent"]);
            for (name, item) in &previous {
                if name != "head" || changes == 0 {
                    ensure!(snapshot.get(name) == Some(item), "{stage}: changed {name}");
                }
            }
            let new: Vec<_> = snapshot
                .iter()
                .filter(|(k, _)| !previous.contains_key(*k))
                .collect();
            ensure!(
                new.len() == changes.div_ceil(256),
                "{stage}: {} bodies",
                new.len()
            );
            if self.server.is_some() {
                ensure!(
                    self.store.count("POST_body") == new.len(),
                    "uploaded bodies"
                );
            }
            let bytes = new.iter().map(|(_, v)| v.1).sum::<usize>();
            self.report(
                json!({
                    "stage": stage, "sent": changes, "bodies": new.len(),
                    "new_bytes": bytes, "head_bytes": snapshot["head"].1
                }),
                elapsed,
                peak,
            )?;
            previous = snapshot;
        }
        let history = self.history("A", count + 2)?;
        ensure!(
            history.values().map(|(p, _)| p.len()).sum::<usize>() == 2,
            "two parent links"
        );
        self.store.clear();
        let start = Instant::now();
        let (_, peak) = self.register("B", "join", &[])?;
        let elapsed = start.elapsed();
        if self.server.is_some() {
            ensure!(
                self.store.count("GET_body") == previous.len() - 1,
                "join reads"
            );
        }
        self.report(json!({"stage":"join"}), elapsed, peak)?;
        ensure!(self.history("B", count + 2)? == history, "history mismatch");
        for i in 0..count {
            ensure!(b.read(&format!("{i:05}.md"))? == note(i, i < 2), "copy {i}");
        }
        let first = note(0, false);
        let selected = history
            .iter()
            .find(|(_, (_, text))| text.as_bytes() == first)
            .context("first version")?
            .0;
        let output = self.base.join("one.md");
        b.run(&["restore", selected, "--to", p(&output)])?;
        ensure!(fs::read(output)? == first, "single restore");
        if self.server.is_some() && count >= 3 {
            let names: Vec<_> = (0..count)
                .filter(|i| *i != 2)
                .map(|i| format!("{i:05}.md"))
                .collect();
            let exclude: Vec<_> = names.iter().flat_map(|name| ["--exclude", name]).collect();
            self.store.clear();
            self.register("C", "join", &exclude)?;
            let sizes = self.store.sizes();
            let c = self.pc("C");
            ensure!(
                sizes.len() == 1 && c.read("00002.md")? == note(2, false),
                "selective download"
            );
            ensure!(
                crate::files::names(&c.root)?
                    .iter()
                    .filter(|p| p.ends_with(".md"))
                    .count()
                    == 1,
                "selective files"
            );
            println!("{}", json!({"stage":"one","bytes":sizes[0]}));
        }
        println!("History, originals and single-version restore OK");
        Ok(())
    }
}

fn trial(exe: &Path, backend: Backend, run: impl FnOnce(&Trial) -> Result<()>) -> Result<()> {
    let tmp = cli::temp("kk-pack-")?;
    let t = Trial::new(exe, tmp.path(), backend)?;
    let result = run(&t);
    if let Some(server) = &t.server {
        server.check()?;
    }
    result?;
    t.store.check()?;
    drop(t);
    tmp.close()?;
    Ok(())
}

pub fn run(args: Options) -> Result<()> {
    trial(&cli::executable(&args.executable)?, args.backend, |t| {
        t.run(args.count as usize)
    })
}

pub fn recovery(exe: &Path) -> Result<()> {
    let exe = cli::executable(exe)?;
    for scenario in [
        recovery::failures,
        recovery::single_retry,
        recovery::recheck,
        recovery::maintenance,
        recovery::competing,
        recovery::receiving_race,
    ] {
        trial(&exe, Backend::Gcs, scenario)?;
    }
    trial(&exe, Backend::Git, recovery::expanded_git)
}
