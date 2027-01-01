use crate::{
    cli::{self, Cli, items, p, reference, string},
    files::digest,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub struct Options {
    /// Executable, or a Windows release ZIP.
    binary: PathBuf,
    /// How long device B should stay offline.
    #[arg(long,value_parser=clap::value_parser!(u64).range(0..=86400))]
    seconds: u64,
}

pub struct Watch<'a> {
    pc: &'a Cli,
    running: bool,
}
impl<'a> Watch<'a> {
    pub fn start(pc: &'a Cli, extra: &[&str]) -> Result<Self> {
        let doc = pc.run(&[&["watch", "start"][..], extra].concat())?;
        ensure!(doc["running"] == true, "watch start");
        Ok(Self { pc, running: true })
    }
    pub fn stop(mut self) -> Result<()> {
        let doc = self.pc.run(&["watch", "stop"])?;
        ensure!(
            doc["running"] == false && doc["final_scan_complete"] == true,
            "stop and final scan"
        );
        self.running = false;
        Ok(())
    }
}
impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if self.running
            && let Err(e) = self.pc.run(&["watch", "stop"])
        {
            eprintln!("watch cleanup failed in {}: {e:#}", self.pc.base.display());
        }
    }
}

fn eventually(mut predicate: impl FnMut() -> Result<bool>) -> Result<()> {
    let start = Instant::now();
    while !predicate()? {
        ensure!(start.elapsed() < Duration::from_secs(100), "watch timeout");
        thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}
fn ids(pc: &Cli) -> Result<BTreeSet<String>> {
    items(&pc.run(&["log", "--limit", "5000"])?)?
        .iter()
        .map(reference)
        .collect()
}
fn peer(pc: &Cli, id: &str, device: &str, state: &str) -> Result<bool> {
    let doc = pc.run(&["status", id])?;
    Ok(doc["peers"]
        .as_array()
        .context("peers")?
        .iter()
        .any(|p| p["device"] == device && p["state"] == state))
}
fn contains(pc: &Cli, name: &str, text: &str) -> Result<bool> {
    match fs::read(pc.root.join(name)) {
        Ok(b) => Ok(b == text.as_bytes()),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

pub fn run(opts: Options) -> Result<()> {
    let tmp = cli::temp("kk-run-")?;
    let base = tmp.path();
    let exe = cli::executable(&opts.binary)?;
    let exe = if exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        #[cfg(unix)]
        anyhow::bail!("supply an extracted executable on Unix");
        #[cfg(windows)]
        {
            let binary = crate::release::windows_executable(&fs::read(&exe)?)?;
            let path = base.join("kakikake.exe");
            crate::files::write_new(&path, &binary)?;
            path
        }
    } else {
        exe
    };
    println!("exe SHA-256 {}", digest(fs::read(&exe)?));
    let remote = base.join("bare.git");
    cli::bare(base, &remote)?;
    let register = |name: &str, op: &str| -> Result<Cli> {
        let mut pc = Cli::new(&exe, base, name);
        pc.timeout = 90;
        fs::create_dir(&pc.root)?;
        pc.run(&[
            "vault",
            op,
            p(&pc.root),
            "--device",
            name,
            "--git",
            p(&remote),
            "--key-file",
            p(&base.join("test.key")),
        ])?;
        Ok(pc)
    };
    let a = register("A", "init")?;
    let b = register("B", "join")?;
    let wa = Watch::start(&a, &[])?;
    let wb = Watch::start(&b, &[])?;
    let started = Instant::now();
    fs::write(a.root.join("朝.md"), "第一稿")?;
    eventually(|| contains(&b, "朝.md", "第一稿"))?;
    let first = ids(&b)?;
    ensure!(first.len() == 1, "initial version");
    let id = first.first().unwrap();
    eventually(|| peer(&a, id, "B", "received"))?;
    wb.stop()?;
    let idle = Instant::now();
    fs::write(b.root.join("留守.md"), "中間")?;
    fs::write(b.root.join("留守.md"), "停止中の最終稿")?;
    fs::write(a.root.join("朝.md"), "第二稿")?;
    eventually(|| Ok(ids(&a)?.len() == 2))?;
    let versions = ids(&a)?;
    ensure!(
        versions.contains(id) && versions.len() == 2,
        "second version"
    );
    let second = versions
        .difference(&first)
        .next()
        .context("second version")?;
    eventually(|| Ok(a.run(&["status", second])?["cloud"]["state"] == "sent"))?;
    ensure!(
        peer(&a, second, "B", "unconfirmed")?,
        "pending while stopped"
    );
    println!("Initial exchange, stop and pending OK");
    let seconds = Duration::from_secs(opts.seconds);
    while idle.elapsed() < seconds {
        thread::sleep(
            seconds
                .saturating_sub(idle.elapsed())
                .min(Duration::from_secs(600)),
        );
        ensure!(
            a.run(&["watch", "status"])?["running"] == true
                && b.run(&["watch", "status"])?["running"] == false,
            "watch state"
        );
        ensure!(
            peer(&a, second, "B", "unconfirmed")?
                && ids(&b)? == first
                && contains(&b, "朝.md", "第一稿")?,
            "idle version"
        );
        println!("Idle seconds {:.1}", idle.elapsed().as_secs_f64());
    }
    let wb = Watch::start(&b, &[])?;
    eventually(|| {
        Ok(contains(&b, "朝.md", "第二稿")? && contains(&a, "留守.md", "停止中の最終稿")?)
    })?;
    eventually(|| peer(&a, second, "B", "received"))?;
    let doc = b.run(&["add", "--to", second, "再開後の追記"])?;
    let last = string(&doc["ref"])?;
    eventually(|| contains(&a, "朝.md", "第二稿\n再開後の追記"))?;
    eventually(|| peer(&b, last, "A", "received"))?;
    wa.stop()?;
    wb.stop()?;
    let duration = started.elapsed();
    let expected = ids(&a)?;
    ensure!(
        expected.len() == 4 && ids(&b)? == expected,
        "four matching versions"
    );
    for pc in [&a, &b] {
        ensure!(
            pc.run(&["show", id])?["items"][0]["text"] == "第一稿",
            "first text"
        );
        Watch::start(pc, &[])?.stop()?;
        ensure!(ids(pc)? == expected, "restart changed the history");
    }
    println!(
        "PASS duration_s {:.1} versions {}",
        duration.as_secs_f64(),
        expected.len()
    );
    tmp.close()?;
    Ok(())
}
