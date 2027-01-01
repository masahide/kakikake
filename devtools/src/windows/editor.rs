//! One attempt per save. Only the foreground child owned by this fixture is observed.
use super::{Archive, open_writer, query};
use crate::{
    cli::{self, Cli, items, p, string},
    files::{digest, file_info},
    root,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    os::windows::io::AsRawHandle,
    path::Path,
    process::Child,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{GetProcessIoCounters, IO_COUNTERS};

const NAME: &str = "a/b/c/d/e/f/g/note.md";
const BRANCH: &str = "refs/heads/kakikake-v1";
type Records = BTreeMap<String, Vec<u8>>;

#[derive(clap::Args)]
pub struct Editor {
    #[command(flatten)]
    zip: Archive,
    #[arg(long)]
    exe_sha256: String,
    #[arg(long,default_value="all",value_parser=["all","off","writer","pending","reader","reader_pending"])]
    case: String,
}

struct Foreground<'a> {
    pc: &'a Cli,
    child: Child,
}
impl<'a> Foreground<'a> {
    fn start(pc: &'a Cli) -> Result<Self> {
        let child = cli::spawn(
            &mut pc.command(
                &[
                    "watch",
                    "run",
                    "--interval-ms",
                    "100",
                    "--sync-interval-secs",
                    "1",
                ],
                false,
            ),
            false,
        )?;
        let mut watch = Self { pc, child };
        let started = Instant::now();
        while pc.run(&["watch", "status"])?["running"] != true {
            ensure!(
                watch.child.try_wait()?.is_none() && started.elapsed() < Duration::from_secs(45),
                "watch startup"
            );
            thread::sleep(Duration::from_millis(40));
        }
        Ok(watch)
    }
    fn stop(mut self) -> Result<()> {
        ensure!(self.child.try_wait()?.is_none(), "watch exited early");
        let stop = self.pc.run(&["watch", "stop"])?;
        let final_doc = cli::json(cli::collect(&mut self.child, &[], 60)?, 0, "watch run")?;
        ensure!(
            stop["running"] == false
                && stop["final_scan_complete"] == true
                && final_doc["final_scan_complete"] == true
                && self.pc.run(&["watch", "status"])?["running"] == false,
            "watch shutdown"
        );
        Ok(())
    }
    fn sample(&self) -> Result<(u64, u64)> {
        let mut counts = IO_COUNTERS::default();
        // No other process is opened. The Child retains its handle throughout.
        if unsafe { GetProcessIoCounters(self.child.as_raw_handle(), &mut counts) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok((counts.ReadOperationCount, counts.ReadTransferCount))
    }
    fn quiet(&self) -> Result<(u64, u64)> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            let prev = self.sample()?;
            thread::sleep(Duration::from_millis(25));
            if prev == self.sample()? {
                return Ok(prev);
            }
        }
        bail!("no quiet interval")
    }
    // Calibrate on an idle scan. This is a timing hint, not evidence of a lock.
    fn read_window(&self, size: usize) -> Result<bool> {
        let mut target = None;
        for _ in 0..2 {
            let (ops, total) = self.quiet()?;
            let mut prev = (0, 0);
            let start = Instant::now();
            loop {
                if start.elapsed() >= Duration::from_secs(2) {
                    return Ok(false);
                }
                let (count, read) = self.sample()?;
                let delta = (count - ops, read - total);
                if Some(delta) == target {
                    return Ok(true);
                }
                if delta.1 >= size as u64 / 2 {
                    if target.is_some() || prev.0 == 0 {
                        return Ok(false);
                    }
                    target = Some(prev);
                    break;
                }
                prev = delta;
                if delta.0 > 0 {
                    thread::yield_now();
                } else {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }
        Ok(false)
    }
}
impl Drop for Foreground<'_> {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.pc.run(&["watch", "stop"]);
            let _ = cli::terminate(&mut self.child);
        }
    }
}

fn history(pc: &Cli, partial: bool) -> Result<(BTreeSet<String>, bool)> {
    let (doc, incomplete) = query(pc, &["log", "--limit", "100"], false)?;
    if incomplete {
        ensure!(
            partial
                && doc["coverage"]["issues"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|i| i["code"] == "unreadable")),
            "wrong partial result"
        );
    }
    let refs = items(&doc)?
        .iter()
        .map(cli::reference)
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        doc["next_cursor"].is_null() && refs.len() == items(&doc)?.len(),
        "unexpected page or duplicate version"
    );
    Ok((refs, incomplete))
}

fn verify(pc: &Cli, records: &Records) -> Result<()> {
    ensure!(
        history(pc, false)?.0.iter().eq(records.keys()),
        "unexpected or missing version"
    );
    for (id, expected) in records {
        let doc = pc.run(&["show", id])?;
        ensure!(
            items(&doc)?.len() == 1 && string(&doc["items"][0]["text"])?.as_bytes() == expected,
            "record differs from complete save"
        );
    }
    Ok(())
}

fn split(pc: &Cli, mut writer: File, before: &Records, after: &[u8], mode: &str) -> Result<usize> {
    let mut partial = 0;
    if mode == "pending" {
        writer.set_len(0)?;
    }
    let mut offset = 0;
    for end in [after.len() / 3, 2 * after.len() / 3, after.len()] {
        if offset > 0 || mode == "pending" {
            writer.sync_all()?;
            thread::sleep(Duration::from_millis(240));
            if mode != "off" {
                let (refs, incomplete) = history(pc, true)?;
                ensure!(
                    refs.iter().eq(before.keys()),
                    "intermediate version committed"
                );
                partial += usize::from(incomplete);
            }
        }
        ensure!(
            writer.write(&after[offset..end])? == end - offset,
            "short editor write"
        );
        offset = end;
    }
    writer.sync_all()?;
    Ok(partial)
}

fn replacement_reason(pc: &Cli, mode: &str, operation: &str) -> Result<Option<&'static str>> {
    let manual = operation == "replace_hold";
    if mode == "off" {
        return Ok(manual.then_some("manual"));
    }
    let logs = pc.run(&["watch", "logs", "-n", "100"])?;
    let mut incomplete = false;
    for event in items(&logs)?.iter().filter(|e| e["event"] == "scan") {
        if event["held"] != 0 || event["recorded"] != 0 {
            let gap = mode.starts_with("reader") && incomplete;
            let reason = if manual {
                Some("manual")
            } else {
                gap.then_some("observation_gap")
            };
            ensure!(
                event["replacement_blocked"] == json!(reason.iter().collect::<Vec<_>>()),
                "replacement reason"
            );
            ensure!(
                event["held"] == usize::from(reason.is_some())
                    && event["recorded"] == usize::from(reason.is_none()),
                "replacement outcome"
            );
            return Ok(reason);
        }
        incomplete = event["incomplete"] == true;
    }
    Ok(Some("waiting"))
}

fn settle(
    pc: &Cli,
    before: &Records,
    after: &[u8],
    mode: &str,
    operation: &str,
    saved: bool,
) -> Result<(Records, Vec<Value>, Option<&'static str>)> {
    let start = Instant::now();
    loop {
        let (refs, incomplete) = history(pc, true)?;
        ensure!(
            before.keys().all(|id| refs.contains(id)),
            "lost earlier version"
        );
        let added: Vec<_> = refs.iter().filter(|id| !before.contains_key(*id)).collect();
        let status = pc.run(&["status"])?;
        let holds = status["holds"].as_array().context("holds")?;
        let reason = if saved && operation != "split" {
            replacement_reason(pc, mode, operation)?
        } else {
            None
        };
        ensure!(added.len() <= usize::from(saved), "extra version");
        if !incomplete && reason != Some("waiting") {
            ensure!(
                reason.is_none() || added.is_empty(),
                "held replacement entered history"
            );
            if added.len() == usize::from(saved && reason.is_none())
                && holds.is_empty() == reason.is_none()
            {
                if reason.is_some() {
                    ensure!(
                        holds.len() == 1 && holds[0]["reason"] == "identity_unknown",
                        "replacement hold"
                    );
                }
                let mut records = before.clone();
                if let Some(id) = added.first() {
                    records.insert((*id).clone(), after.to_vec());
                }
                verify(pc, &records)?;
                return Ok((records, holds.clone(), reason));
            }
        }
        ensure!(
            start.elapsed() < Duration::from_secs(20),
            "final save or identity hold missing"
        );
        thread::sleep(Duration::from_millis(120));
    }
}

fn identity(path: &Path) -> Result<(u32, u32, u32)> {
    let info = file_info(&File::open(path)?)?;
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}
fn draft(start: &str, c: char) -> Vec<u8> {
    let line = format!("{}\n", c.to_string().repeat(1023));
    format!("{start} draft\n{}", line.repeat(4096)).into_bytes()
}

fn measure(pc: &Cli, mode: &str, operation: &str) -> Result<(bool, Option<bool>)> {
    let watching = mode != "off";
    let pending = mode.ends_with("pending");
    let replace = operation != "split";
    let path = pc.root.join(NAME);
    let remote = pc.base.join("bare");
    let tip = || {
        cli::git(
            &remote,
            &[
                "-c",
                "core.hooksPath=/dev/null",
                "--git-dir=.",
                "rev-parse",
                "--verify",
                BRANCH,
            ],
        )
    };
    let bodies = || -> Result<Vec<String>> {
        let tree = cli::git(
            &remote,
            &[
                "-c",
                "core.hooksPath=/dev/null",
                "--git-dir=.",
                "ls-tree",
                "-r",
                BRANCH,
            ],
        )?;
        Ok(std::str::from_utf8(&tree)?
            .lines()
            .filter(|s| !s.ends_with("\thead"))
            .map(str::to_owned)
            .collect())
    };
    let old = draft("old", 'a');
    let after = draft("new", 'b');
    let mut before = Records::new();
    let mut local = BTreeSet::new();
    let mut head = vec![];
    let mut init = vec!["vault", "init", p(&pc.root), "--device", "A"];
    let key = pc.base.join("test.kr");
    if pending {
        cli::bare(&pc.base, &remote)?;
        init.extend(["--git", p(&remote), "--key-file", p(&key)]);
    }
    pc.run(&init)?;
    if pending {
        let (sent, rest) = std::str::from_utf8(&old)?.split_once('\n').unwrap();
        let first = pc.add("--new", NAME, sent)?;
        ensure!(pc.sync()?["sent"] == 1, "Git baseline");
        pc.run(&["sync", "pause"])?;
        let second = pc.add("--to", &first, rest)?;
        ensure!(
            pc.run(&["status", &second])?["cloud"]["state"] == "pending",
            "pending baseline"
        );
        before.insert(first, sent.as_bytes().to_vec());
        before.insert(second.clone(), old.clone());
        local.insert(second);
        head = tip()?;
    } else {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, &old)?;
        ensure!(pc.run(&["scan"])?["recorded"] == 1, "local baseline");
        let (mut refs, _) = history(pc, false)?;
        ensure!(refs.len() == 1, "baseline record");
        before.insert(refs.pop_first().unwrap(), old.clone());
    }
    if operation == "replace_hold" {
        ensure!(
            pc.confirm(&["replacement", "hold", "--path", NAME], 0)?["hold"] == true,
            "hold rule"
        );
    }
    ensure!(fs::read(&path)? == old, "unexpected initial file");
    let original = identity(&path)?;
    let staged = pc.base.join("edited.tmp");
    let replacement = if replace {
        fs::write(&staged, &after)?;
        let id = identity(&staged)?;
        ensure!(id != original, "replacement identity");
        id
    } else {
        original
    };
    let mut window = None;
    let mut watch = None;
    if mode.starts_with("reader") {
        let reader = Foreground::start(pc)?;
        window = Some(reader.read_window(old.len())?);
        watch = Some(reader);
    } else if pending && replace {
        watch = Some(Foreground::start(pc)?);
    }
    let attempt = if replace {
        fs::rename(&staged, &path).map(|_| None)
    } else {
        open_writer(&path).map(Some)
    };
    let mut partial = 0;
    let refused = match attempt {
        Ok(Some(writer)) => {
            if matches!(mode, "pending" | "writer") {
                watch = Some(Foreground::start(pc)?);
            }
            partial = split(pc, writer, &before, &after, mode)?;
            None
        }
        Ok(None) => None,
        Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => e.raw_os_error(),
        Err(e) => return Err(e.into()),
    };
    if !watching {
        pc.run(&["scan"])?;
    } else {
        thread::sleep(Duration::from_millis(if pending { 1200 } else { 250 }));
    }
    let replaced = replace && refused.is_none();
    let expected = if refused.is_some() { &old } else { &after };
    let id = if replaced { replacement } else { original };
    let unchanged =
        || -> Result<bool> { Ok(fs::read(&path)? == *expected && identity(&path)? == id) };
    ensure!(unchanged()?, "original changed");
    if replace && refused.is_some() {
        ensure!(fs::read(&staged)? == after, "refused replacement lost");
    }
    let (records, holds, reason) = settle(pc, &before, &after, mode, operation, refused.is_none())?;
    if pending {
        ensure!(
            tip()? == head && pc.run(&["status"])?["sync_stop"]["reason"] == "sync_paused",
            "paused destination changed"
        );
        local.extend(
            records
                .keys()
                .filter(|id| !before.contains_key(*id))
                .cloned(),
        );
        for id in &local {
            ensure!(
                pc.run(&["status", id])?["cloud"]["state"] == "pending",
                "unsent lost"
            );
        }
    }
    let started = watch.is_some();
    if let Some(w) = watch {
        w.stop()?;
    }
    if watching {
        ensure!(
            pc.run(&["status"])?["holds"] == json!(holds),
            "hold changed at shutdown"
        );
        verify(pc, &records)?;
    }
    let mut delivery = None;
    if pending {
        ensure!(tip()? == head, "paused Git changed at shutdown");
        if !holds.is_empty() {
            let prior = bodies()?;
            ensure!(!prior.is_empty(), "missing original object");
            ensure!(
                pc.run(&["sync", "resume"])?["sent"] == 0 && bodies()? == prior,
                "held file published"
            );
            ensure!(
                pc.run(&["status"])?["holds"] == json!(holds),
                "hold lost after resume"
            );
            verify(pc, &records)?;
        } else if replaced {
            ensure!(
                pc.run(&["sync", "resume"])?["sent"] == local.len() && tip()? != head,
                "pending edits not sent"
            );
            verify(pc, &records)?;
        }
        let state = if replaced && holds.is_empty() {
            "sent"
        } else {
            "pending"
        };
        for id in &local {
            ensure!(
                pc.run(&["status", id])?["cloud"]["state"] == state,
                "delivery status"
            );
        }
        delivery = Some(state);
    }
    ensure!(unchanged()?, "final bytes or identity");
    println!(
        "{}",
        json!({
            "mode": mode, "operation": operation, "window": window,
            "winerror": refused, "partial_queries": partial,
            "versions": records.len(), "held": !holds.is_empty(), "reason": reason,
            "stopped": started.then_some(true), "delivery": delivery
        })
    );
    Ok((refused.is_some(), window))
}

impl Editor {
    pub fn run(self) -> Result<()> {
        let target = root().join("target");
        fs::create_dir_all(&target)?;
        crate::files::check_path(&target, true)?;
        let temp = tempfile::Builder::new()
            .prefix("editor-")
            .tempdir_in(target)?;
        let exe = self.zip.extract(temp.path())?;
        let hash = digest(fs::read(&exe)?);
        ensure!(
            hash.eq_ignore_ascii_case(&self.exe_sha256),
            "executable SHA-256"
        );
        println!("{}", json!({"archive":self.zip.sha256,"exe":hash}));
        let (mut attempts, mut refusals, mut missed) = (0usize, 0, 0);
        for mode in [
            "off",
            "writer",
            "pending",
            "reader",
            "reader",
            "reader",
            "reader_pending",
        ] {
            if self.case != "all" && self.case != mode {
                continue;
            }
            for operation in ["split", "replace", "replace_hold"] {
                if mode == "writer" && operation != "split" {
                    continue;
                }
                let base = temp.path().join(attempts.to_string());
                fs::create_dir(&base)?;
                let pc = Cli::new(&exe, &base, "work");
                let (refused, window) =
                    measure(&pc, mode, operation).with_context(|| format!("{mode} {operation}"))?;
                attempts += 1;
                refusals += usize::from(refused);
                missed += usize::from(window == Some(false));
            }
        }
        ensure!(
            digest(fs::read(exe)?) == hash && digest(self.zip.binary()?) == hash,
            "executable or archive changed"
        );
        temp.close()?;
        println!(
            "{}",
            json!({"attempts":attempts,"retries":0,"refused":refusals,"missed_windows":missed,"cleaned":true})
        );
        ensure!(missed == 0, "read timing inconclusive");
        if refusals != 0 {
            std::process::exit(3);
        }
        Ok(())
    }
}
