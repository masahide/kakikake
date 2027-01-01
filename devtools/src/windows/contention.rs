use super::{Archive, open_writer, query};
use crate::{
    cli::{self, Cli, items, p, string},
    endurance::Watch,
    files::digest,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Seek, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub struct Contention {
    #[command(flatten)]
    zip: Archive,
    /// Fail on the first sharing or locking violation.
    #[arg(long)]
    no_retry: bool,
}

fn sample(number: usize) -> Vec<u8> {
    format!("write{number:04}\n{}", "A".repeat(4086)).into_bytes()
}
fn save(writer: &mut File, number: usize) -> Result<()> {
    writer.rewind()?;
    ensure!(writer.write(&sample(number))? == 4096, "short write");
    Ok(())
}

impl Contention {
    pub fn run(self) -> Result<()> {
        let tmp = cli::temp("kk-save-")?;
        let exe = self.zip.extract(tmp.path())?;
        let hash = digest(fs::read(&exe)?);
        for (index, mode) in [
            "held", "off", "default", "default", "off", "off", "default", "short",
        ]
        .into_iter()
        .enumerate()
        {
            self.measure(
                &exe,
                &tmp.path().join(index.to_string()),
                mode,
                if mode == "held" { 100 } else { 1000 },
            )?;
        }
        ensure!(digest(fs::read(exe)?) == hash, "executable changed");
        tmp.close()?;
        Ok(())
    }

    fn measure(&self, exe: &Path, base: &Path, mode: &str, n: usize) -> Result<()> {
        fs::create_dir(base)?;
        let pc = Cli::new(exe, base, "work");
        pc.run(&["vault", "init", p(&pc.root), "--device", "A"])?;
        let path = pc.root.join("連続保存.md");
        fs::write(&path, sample(0))?;
        ensure!(pc.run(&["scan"])?["recorded"] == 1, "baseline");
        let (mut retried, mut errors, mut partial) = (0, 0, 0);
        let mut max_wait = Duration::ZERO;
        let mut save_times = vec![];
        let held = if mode == "held" {
            Some(open_writer(&path)?)
        } else {
            None
        };
        let watcher = if mode == "off" {
            None
        } else {
            Some(Watch::start(
                &pc,
                if mode == "short" {
                    &["--interval-ms", "100"]
                } else {
                    &[]
                },
            )?)
        };
        if let Some(mut w) = held {
            query(&pc, &["search", "write"], true)?;
            for i in 1..=n {
                save(&mut w, i)?;
            }
            query(&pc, &["search", "write"], true)?;
            partial += 2;
        } else {
            for i in 1..=n {
                let begin = Instant::now();
                let mut busy = false;
                let mut writer = loop {
                    match open_writer(&path) {
                        Ok(writer) => break writer,
                        Err(e)
                            if !self.no_retry
                                && matches!(e.raw_os_error(), Some(32 | 33))
                                && begin.elapsed() <= Duration::from_secs(2) =>
                        {
                            errors += 1;
                            if !busy {
                                ensure!(
                                    fs::read(&path)? == sample(i - 1),
                                    "prior save after rejection"
                                );
                                retried += 1;
                                busy = true;
                            }
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(e) => return Err(e.into()),
                    }
                };
                if busy {
                    max_wait = max_wait.max(begin.elapsed());
                }
                save(&mut writer, i)?;
                drop(writer);
                save_times.push(begin.elapsed());
                thread::sleep(Duration::from_millis(5));
            }
        }
        let ended = Instant::now();
        if watcher.is_none() {
            pc.run(&["scan"])?;
        }
        loop {
            let (doc, missing) = query(&pc, &["search", &format!("write{n:04}")], false)?;
            if missing {
                partial += 1;
            } else if items(&doc)?.len() == 1 {
                break;
            }
            ensure!(
                ended.elapsed() < Duration::from_secs(45),
                "final save not found"
            );
            thread::sleep(Duration::from_millis(100));
        }
        let latency = ended.elapsed();
        if let Some(watch) = watcher {
            watch.stop()?;
            ensure!(
                pc.run(&["watch", "status"])?["running"] == false,
                "watch still running"
            );
        }
        ensure!(fs::read(path)? == sample(n), "latest bytes");
        let mut numbers = BTreeSet::new();
        for row in items(&pc.run(&["log", "--limit", "5000"])?)? {
            let shown = pc.run(&["show", string(&row["ref"])?])?;
            let data = string(&shown["items"][0]["text"])?;
            let number: usize = data.get(5..9).context("save number")?.parse()?;
            ensure!(
                number <= n && numbers.insert(number) && data.as_bytes() == sample(number),
                "incomplete or unexpected record"
            );
        }
        ensure!(
            numbers.contains(&0) && numbers.contains(&n),
            "first or final version missing"
        );
        save_times.sort();
        let ms = |d: &Duration| d.as_micros() as f64 / 1000.0;
        println!(
            "{}",
            json!({
                "mode": mode,
                "saves": n,
                "retry_saves": retried,
                "retry_attempts": errors,
                "longest_retry_ms": ms(&max_wait),
                "partial_queries": partial,
                "p99_save_ms": save_times.get((99 * n).div_ceil(100) - 1).map(ms),
                "longest_save_ms": save_times.last().map(ms),
                "last_found_s": latency.as_millis() as f64 / 1000.0,
                "versions": numbers.len()
            })
        );
        Ok(())
    }
}
