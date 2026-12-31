mod case;
mod disk;
use super::instrument::REQUEST;
use crate::{
    cli::{self, items, p, reference, string},
    files::{check_path, digest, names, read, write_new},
};
use anyhow::{Context, Result, bail, ensure};
use case::Case;
pub use case::cases;
use disk::{Disk, disk};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const MEMO: &str = "memo.md";
const SEED: &[u8] = b"seed";
const TAIL: &[u8] = b"tail-data";

fn valid(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
fn array<'a>(doc: &'a Value, key: &str) -> Result<&'a [Value]> {
    Ok(doc[key]
        .as_array()
        .with_context(|| format!("missing {key}"))?)
}
fn count(records: &[Value], key: &str) -> usize {
    records.iter().filter(|v| v[key] == true).count()
}
fn ids(records: &[Value]) -> Result<Vec<String>> {
    records.iter().map(reference).collect()
}
fn expected_hold(doc: &Value, reason: &str) -> bool {
    doc["holds"]
        .as_array()
        .is_some_and(|h| h.len() == 1 && h[0]["reason"] == reason)
}

enum Action<'a> {
    Read,
    Audit,
    Write(Option<&'a [u8]>),
    Stop(&'a str, Option<&'a [u8]>),
}

struct Trial {
    c: Case,
    work: PathBuf,
    dir: PathBuf,
    root: PathBuf,
    home: PathBuf,
    memo: PathBuf,
    held: Option<File>,
    last: Disk,
    initial: Disk,
    moved: Option<Disk>,
    stage: Option<(PathBuf, Disk)>,
    seed: String,
    reserved: String,
    scan_ref: String,
    operation: String,
    calls: usize,
    stopped: bool,
    placeholder: bool,
    busy: Value,
    details: Value,
}

impl Trial {
    fn new(work: &Path, parent: &Path, c: Case) -> Result<Self> {
        let folder = parent.join(c.name());
        fs::create_dir(&folder)?;
        let dir = folder.join("probe");
        let root = folder.join("vault");
        let home = folder.join("home");
        for path in [&dir, &root, &home, &dir.join("tmp")] {
            fs::create_dir(path)?;
        }
        let memo = root.join(MEMO);
        let last = disk(&memo, None)?;
        Ok(Self {
            work: work.into(),
            c,
            dir,
            root,
            home,
            memo,
            last,
            initial: Disk::default(),
            held: None,
            moved: None,
            stage: None,
            seed: String::new(),
            reserved: String::new(),
            scan_ref: String::new(),
            operation: "init".into(),
            calls: 0,
            stopped: false,
            placeholder: false,
            busy: json!({}),
            details: json!({}),
        })
    }
    fn command(&self, args: &[&str], audit: bool) -> Result<Command> {
        let win = PathBuf::from(env::var_os("SYSTEMROOT").context("system root")?);
        let tmp = self.dir.join("tmp");
        let mut cmd = Command::new(
            self.work
                .join(if audit { "observer.exe" } else { "stop.exe" }),
        );
        cmd.current_dir(&self.dir)
            .env_clear()
            .env("SYSTEMROOT", &win)
            .env("WINDIR", &win)
            .env("PATH", win.join("System32"))
            .env("KAKIKAKE_HOME", &self.home);
        for name in [
            "TMP",
            "TEMP",
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
        ] {
            cmd.env(name, &tmp);
        }
        if audit {
            ensure!(args == ["status"], "observer scope");
            cmd.env("LAB_AUDIT", "1");
        }
        if !args.starts_with(&["vault", "init"]) {
            cmd.arg("--vault").arg(&self.root);
        }
        cmd.args(args).arg("--json");
        Ok(cmd)
    }
    fn unchanged(&self) -> Result<()> {
        if let Some(expected) = &self.moved {
            ensure!(
                disk(&self.root.join("moved.md"), None)? == *expected,
                "renamed file changed"
            );
        }
        if let Some((path, expected)) = &self.stage {
            ensure!(disk(path, None)? == *expected, "stage changed");
        }
        Ok(())
    }
    fn call(
        &mut self,
        args: &[&str],
        payload: &[u8],
        errors: &[&str],
        action: Action,
    ) -> Result<Value> {
        self.operation = if matches!(args[0], "add" | "status") && args.len() > 1 {
            args[..2].join(" ")
        } else {
            args[0].into()
        };
        ensure!(
            matches!(
                args,
                ["sync", "resolve", _, "--cancel", "--preview"]
                    | ["sync", "resolve", _, "--cancel", "--confirm", _]
                    | ["replacement", "hold", "--path", MEMO, ..]
            ) || matches!(
                args[0],
                "vault" | "add" | "scan" | "status" | "log" | "show"
            ),
            "unexpected command"
        );
        check_path(&self.home, true)?;
        let before = disk(&self.memo, self.held.as_ref())?;
        ensure!(before == self.last, "file changed between commands");
        self.unchanged()?;
        let mut cmd = self.command(args, matches!(action, Action::Audit))?;
        self.calls += 1;
        let output = if let Action::Stop(stage, _) = action {
            disk::stop(&mut cmd, &self.dir, payload, stage)?;
            self.stopped = true;
            None
        } else {
            Some(cli::run(&mut cmd, payload, 30)?)
        };
        let after = disk(&self.memo, self.held.as_ref())?;
        self.unchanged()?;
        let expected = match action {
            Action::Stop(_, data) | Action::Write(data) => data,
            _ => before.data.as_deref(),
        };
        if expected == before.data.as_deref() {
            ensure!(after == before, "unexpected write, deletion or replacement");
        } else {
            ensure!(
                after.data.as_deref() == expected,
                "file bytes after operation"
            );
            ensure!(
                before.data.is_none() || after.id == before.id,
                "unexpected identity change"
            );
        }
        self.last = after;
        let Some(output) = output else {
            return Ok(Value::Null);
        };
        ensure!(output.stderr.is_empty(), "unexpected stderr");
        let doc: Value = serde_json::from_slice(&output.stdout)?;
        ensure!(
            doc["schema_version"] == 1 && doc["command"] == args[0],
            "wrong JSON envelope"
        );
        let code = doc["error"]["code"].as_str().unwrap_or("");
        ensure!(
            if errors.is_empty() {
                code.is_empty()
            } else {
                errors.contains(&code)
            },
            "unexpected error {code}"
        );
        let status = match code {
            "io_error" => 1,
            "request_id_reused" | "stale_ref" | "already_exists" => 6,
            _ => 0,
        };
        ensure!(
            output.status.code() == Some(status),
            "exit and error code disagree"
        );
        if !matches!(args[0], "log" | "show") {
            for body in [TAIL, SEED] {
                ensure!(
                    !output.stdout.windows(body.len()).any(|b| b == body),
                    "unexpected body in response"
                );
            }
        }
        Ok(doc)
    }
    fn run_cli(&mut self, args: &[&str]) -> Result<Value> {
        self.call(args, &[], &[], Action::Read)
    }
    fn confirm(&mut self, args: &[&str]) -> Result<Value> {
        let preview = self.run_cli(&[args, &["--preview"]].concat())?;
        self.run_cli(&[args, &["--confirm", string(&preview["confirmation_id"])?]].concat())
    }
    fn add(&mut self, id: &str, data: &[u8], errors: &[&str], action: Action) -> Result<Value> {
        let seed = self.seed.clone();
        let (op, target) = if self.c.existing() {
            ("--to", seed.as_str())
        } else {
            ("--new", MEMO)
        };
        self.call(
            &["add", op, target, "--stdin", "--request-id", id],
            data,
            errors,
            action,
        )
    }
    fn start(&mut self) -> Result<()> {
        let c = self.c;
        ensure!(
            names(&self.root)?.is_empty() && names(&self.home)?.is_empty(),
            "nonempty input"
        );
        let root = self.root.clone();
        let init = self.run_cli(&["vault", "init", p(&root), "--device", "A"])?;
        ensure!(
            init["backend"] == "local" && init["recorded"] == 0 && init["watching"] == false,
            "init"
        );
        let prior = if c.first == "recent" || c.change == "recent" {
            write_new(&self.memo, b"old")?;
            let before = disk(&self.memo, None)?;
            fs::remove_file(&self.memo)?;
            Some(before)
        } else {
            None
        };
        if c.existing() {
            let doc = self.call(
                &["add", "--new", MEMO, "--stdin", "--request-id", "base-q0"],
                SEED,
                &[],
                Action::Write(Some(SEED)),
            )?;
            self.seed = reference(&doc)?;
            ensure!(
                valid(&self.seed) && doc["replayed"] == false,
                "seed receipt"
            );
        }
        if c.hold {
            ensure!(
                self.confirm(&["replacement", "hold", "--path", MEMO])?["hold"] == true,
                "replacement hold"
            );
        }
        self.add(REQUEST, TAIL, &[], Action::Stop(c.stage, c.stopped()))?;
        self.reserved = String::from_utf8(read(&self.dir.join("reserved"))?)?;
        ensure!(
            valid(&self.reserved) && self.reserved != self.seed,
            "reserved ID"
        );
        self.initial = self.last.clone();
        if let Some(old) = prior {
            ensure!(
                self.last.number()? != old.number()?,
                "previous file number reused"
            );
            self.details["birth_time_reused"] = json!(self.last.birth()? == old.birth()?);
        }
        if c.staging() {
            let files = names(&self.root)?;
            ensure!(files.len() == 1, "expected a single private stage");
            let name = files.first().unwrap();
            ensure!(
                name.strip_prefix(".kakikake-")
                    .and_then(|s| s.strip_suffix(".tmp"))
                    .is_some_and(valid),
                "stage name"
            );
            let path = self.root.join(name);
            let staged = disk(&path, None)?;
            ensure!(
                staged.data.as_deref() == Some(&b""[..]) && self.last.data.is_none(),
                "stage not empty or published"
            );
            self.initial = staged.clone();
            self.stage = Some((path, staged));
            self.details["empty_stage"] = true.into();
            self.details["published"] = false.into();
        }
        if c.published() {
            ensure!(
                names(&self.root)? == BTreeSet::from([MEMO.into()])
                    && self.last.data.as_deref() == Some(&b""[..]),
                "expected empty final name only"
            );
            self.details["empty_final"] = true.into();
            self.details["published"] = true.into();
        }
        if c.first == "scan" || (c.stage == "published" && c.first != "add") {
            self.inspect(c.durable(), false)?;
        }
        Ok(())
    }

    fn mutate(&mut self) -> Result<()> {
        let c = self.c;
        if matches!(c.change, "none" | "recent") || (c.lock() && c.stopped().is_some()) {
            return Ok(());
        }
        self.operation = format!("external-{}", c.change);
        let old = self.last.clone();
        ensure!(old == disk(&self.memo, None)?, "before external change");
        if let Some(data) = c.restart() {
            match c.change {
                "recreate" => {
                    fs::remove_file(&self.memo)?;
                    write_new(&self.memo, data)?;
                }
                "replace" => {
                    let path = self.root.join("temporary.tmp");
                    write_new(&path, data)?;
                    fs::rename(path, &self.memo)?;
                }
                _ if old.data.is_none() => write_new(&self.memo, data)?,
                _ => {
                    let mut file = File::options().read(true).write(true).open(&self.memo)?;
                    file.write_all(data)?;
                    file.set_len(data.len() as u64)?;
                }
            }
            if let Some(time) = old.modified {
                File::options()
                    .write(true)
                    .open(&self.memo)?
                    .set_times(fs::FileTimes::new().set_accessed(time).set_modified(time))?;
            }
        } else {
            fs::remove_file(&self.memo)?;
        }
        self.last = disk(&self.memo, None)?;
        ensure!(self.last.data.as_deref() == c.restart(), "external bytes");
        if c.restart().is_some() && old.id.is_some() {
            ensure!(
                (old.id != self.last.id) == matches!(c.change, "replace" | "recreate"),
                "external identity"
            );
            if c.change == "recreate" {
                ensure!(
                    old.number()? != self.last.number()?,
                    "replacement reused file number"
                );
                self.details["birth_time_reused"] = json!(old.birth()? == self.last.birth()?);
            }
            ensure!(old.modified == self.last.modified, "external timestamp");
        }
        Ok(())
    }

    fn audit(&mut self) -> Result<(Value, Value)> {
        let path = self.dir.join("audit.json");
        if path.try_exists()? {
            check_path(&path, false)?;
            fs::remove_file(&path)?;
        }
        let status = self.run_cli(&["status"])?;
        let second = self.call(&["status"], &[], &[], Action::Audit)?;
        ensure!(status["holds"] == second["holds"], "observer disagreement");
        let state: Value = serde_json::from_slice(&read(&path)?)?;
        ensure!(
            state["integrity"] == "ok" && state["foreign"] == 0,
            "SQLite consistency"
        );
        ensure!(
            state["local_only"] == true && array(&status, "pending")?.is_empty(),
            "unexpected send queue"
        );
        if state["bound"] == true {
            let expected = if self.c.resumable() {
                &self.last
            } else {
                &self.initial
            };
            ensure!(
                state["number"] == expected.number()?,
                "ledger file number differs from Windows"
            );
        }
        if state["observed_identity"] == true {
            ensure!(
                state["seen_number"] == self.moved.as_ref().unwrap_or(&self.last).number()?,
                "observed Windows identity"
            );
        }
        if self.c.staging() || self.c.published() {
            self.details["last_step"] = state["step"].clone();
            self.details["saved_number"] = state["bound"].clone();
            let entries = array(&state, "entries")?;
            self.details["entries"] = entries.len().into();
            self.details["sendable"] = count(entries, "eligible").into();
            if state["step"] == "prepared" {
                self.details["at_stop"] = state["step"].clone();
                self.details["bound_at_stop"] = state["bound"].clone();
            }
        }
        Ok((status, state))
    }

    fn inspect(&mut self, step: &str, scanned: bool) -> Result<()> {
        let c = self.c;
        let (status, state) = self.audit()?;
        ensure!(
            state["step"] == step,
            "durable operation state, expected {step}"
        );
        ensure!(
            state["bound"]
                == (step == "done"
                    || c.durable() == "writing"
                    || c.stage == "saved"
                    || c.published()),
            "write identity"
        );
        ensure!(
            state["reserved"] == self.reserved && state["planned"] == digest(c.planned()),
            "reservation or protected plan changed"
        );
        ensure!(
            state["writes"] == 1 + usize::from(c.existing()),
            "write registration"
        );
        let parents = if c.existing() {
            json!({(self.seed.clone()):true})
        } else {
            json!({})
        };
        ensure!(state["parents"] == parents, "planned ancestry");
        let observed = c
            .restart()
            .filter(|_| step == "blocked" && !c.lock())
            .map(digest);
        ensure!(
            state["observed"] == json!(observed)
                && state["observed_identity"] == observed.is_some(),
            "blocked content or identity"
        );
        let entries = array(&state, "entries")?;
        let mut content = vec![];
        if c.existing() {
            content.push((self.seed.clone(), SEED));
        }
        if step == "done" {
            content.push((self.reserved.clone(), c.planned()));
        }
        if scanned && c.independent() {
            if self.scan_ref.is_empty() {
                self.scan_ref = reference(entries.last().context("independent save")?)?;
            }
            ensure!(
                valid(&self.scan_ref)
                    && self.scan_ref != self.seed
                    && self.scan_ref != self.reserved,
                "independent save requires fresh ID"
            );
            content.push((self.scan_ref.clone(), c.restart().context("restart")?));
        }
        if scanned && c.stage == "created" {
            self.placeholder |= count(entries, "eligible") > 0;
        }
        ensure!(
            entries.len() == content.len(),
            "unexpected or duplicate history"
        );
        let hold = if matches!(step, "prepared" | "writing" | "blocked") {
            Some("write_in_doubt")
        } else if scanned && c.held_replacement() {
            Some("identity_unknown")
        } else {
            None
        };
        let mut previous = json!({});
        for (entry, (id, data)) in entries.iter().zip(&content) {
            ensure!(
                entry["ref"] == *id
                    && entry["parents"] == previous
                    && entry["digest"] == digest(data),
                "history integrity"
            );
            ensure!(
                entry["file"] == state["file"]
                    && entry["sent"] == false
                    && entry["eligible"] == hold.is_none(),
                "lineage, send predicate or receipt"
            );
            previous = json!({(id.clone()):true});
        }
        let holds = array(&status, "holds")?;
        ensure!(holds.len() == usize::from(hold.is_some()), "hold count");
        if let Some(reason) = hold {
            ensure!(
                holds[0]["hold_id"] == state["file"] && holds[0]["reason"] == reason,
                "overview hold"
            );
        }
        let path = self.call(
            &["status", "--path", MEMO],
            &[],
            if hold.is_some() { &["io_error"] } else { &[] },
            Action::Read,
        )?;
        let work = &path["working_copy"];
        if let Some(reason) = hold {
            ensure!(
                work["state"] == "unverifiable"
                    && work["reason"] == reason
                    && work["hold_id"] == state["file"],
                "path hold"
            );
            for k in ["ref", "local", "cloud", "peers", "attachments"] {
                ensure!(
                    path.get(k).is_some_and(Value::is_null),
                    "hold exposed delivery data"
                );
            }
        } else {
            ensure!(
                work["state"] == "matched"
                    && path["ref"] == content.last().context("matched version")?.0
                    && path["cloud"]["state"] == "local_only",
                "path mismatch"
            );
        }
        if !scanned {
            return Ok(());
        }
        let log = self.run_cli(&["log"])?;
        let mut found = ids(items(&log)?)?;
        found.sort();
        let mut expected: Vec<_> = content.iter().map(|(id, _)| id.clone()).collect();
        expected.sort();
        ensure!(
            found == expected && log["next_cursor"].is_null(),
            "log references"
        );
        for (id, data) in content {
            let doc = self.run_cli(&["show", &id])?;
            let rows = items(&doc)?;
            ensure!(
                rows.len() == 1
                    && rows[0]["ref"] == id
                    && string(&rows[0]["text"])?.as_bytes() == data,
                "recorded bytes"
            );
        }
        Ok(())
    }

    fn retry(&mut self, resume: bool) -> Result<Value> {
        let errors: &[&str] = match self.c.outcome {
            "done" => &[],
            "cancelled" => &["stale_ref"],
            "blocked" => &["io_error"],
            _ => bail!("outcome"),
        };
        let action = if resume {
            Action::Write(Some(self.c.planned()))
        } else {
            Action::Read
        };
        let reply = self.add(REQUEST, TAIL, errors, action)?;
        if self.c.outcome != "done" {
            ensure!(
                reply.get("ref").is_none() && items(&reply)?.is_empty(),
                "unconfirmed receipt"
            );
            return Ok(Value::Null);
        }
        ensure!(
            reply["request_id"] == REQUEST
                && reply["ref"] == self.reserved
                && reply["replayed"] == true
                && reply["cloud"] == json!({"state":"local_only","at":null}),
            "replay receipt"
        );
        Ok(reply)
    }

    fn scan(&mut self, first: bool) -> Result<()> {
        let stats = self.run_cli(&["scan"])?;
        ensure!(
            stats["incomplete"] == false
                && stats["recorded"] == usize::from(first && self.c.independent())
                && stats["held"] == usize::from(first && self.c.held_replacement()),
            "unexpected scan statistics"
        );
        Ok(())
    }

    fn while_busy(&mut self) -> Result<()> {
        let c = self.c;
        self.held = Some(disk::lock(&self.memo, c.change == "exclusive")?);
        if c.first == "add" {
            let doc = self.add(
                REQUEST,
                TAIL,
                &["io_error", "already_exists", "stale_ref"],
                Action::Read,
            )?;
            self.busy["error"] = doc["error"]["code"].clone();
        } else {
            self.scan(true)?;
        }
        let (status, state) = self.audit()?;
        self.busy["step"] = state["step"].clone();
        self.busy["holds"] = array(&status, "holds")?.len().into();
        if state["step"] != "cancelled" {
            let path = self.call(
                &["status", "--path", MEMO],
                &[],
                &["io_error"],
                Action::Read,
            )?;
            ensure!(
                path["working_copy"]["reason"] == "write_in_doubt" && path["cloud"].is_null(),
                "busy path should be unresolved"
            );
        }
        self.held = None;
        ensure!(
            self.last == disk(&self.memo, None)?,
            "changed during contention"
        );
        if state["step"] == "cancelled" {
            let stats = self.run_cli(&["scan"])?;
            let (_, after) = self.audit()?;
            let path = self.run_cli(&["status", "--path", MEMO])?;
            let rows = self.run_cli(&["log"])?;
            let entries = array(&after, "entries")?;
            self.busy["recorded"] = stats["recorded"].clone();
            self.busy["rows"] = items(&rows)?.len().into();
            self.busy["matched"] = (path["working_copy"]["state"] == "matched").into();
            self.busy["eligible"] = count(entries, "eligible").into();
            self.busy["sent"] = count(entries, "sent").into();
            self.placeholder = c.stage == "created" && count(entries, "eligible") > 0;
            self.add(REQUEST, TAIL, &["stale_ref"], Action::Read)?;
            self.scan(false)?;
            self.operation = "busy".into();
            bail!("retry dropped hold while file was busy");
        }
        ensure!(
            state["step"] == if c.existing() { "writing" } else { "blocked" }
                && state["observed"].is_null()
                && expected_hold(&status, "write_in_doubt")
                && array(&state, "entries")?
                    .iter()
                    .all(|e| e["eligible"] == false && e["sent"] == false),
            "missing hold during contention"
        );
        ensure!(
            self.busy.get("error").is_none_or(|e| e == "io_error"),
            "unexpected busy retry"
        );
        Ok(())
    }

    fn move_case(&mut self) -> Result<()> {
        let c = self.c;
        match c.first {
            "candidate" => {
                let other = self.root.join("candidate.tmp");
                write_new(&other, b"independent")?;
                fs::rename(other, &self.memo)?;
                let current = disk(&self.memo, None)?;
                ensure!(current.id != self.last.id, "replacement identity");
                self.last = current;
                let scan = self.run_cli(&["scan"])?;
                ensure!(
                    scan["held"] == 1 && scan["recorded"] == 0,
                    "replacement must be held"
                );
            }
            "held" => self.scan(true)?,
            "recreated" => {
                fs::remove_file(&self.memo)?;
                write_new(&self.memo, c.planned())?;
                self.last = disk(&self.memo, None)?;
                ensure!(
                    self.last.number()? != self.initial.number()?,
                    "recreated file number"
                );
                self.scan(true)?;
            }
            "locked" => {
                self.held = Some(disk::lock(&self.memo, true)?);
                self.scan(true)?;
                self.held = None;
            }
            "immediate" | "recent" => {}
            _ => bail!("unexpected rename case"),
        }
        if !matches!(c.first, "immediate" | "recent") {
            let (status, initial) = self.audit()?;
            ensure!(
                array(&status, "holds")?.len() == 1,
                "hold absent before move"
            );
            if c.first == "candidate" {
                ensure!(initial["candidates"] == 1, "pending replacement");
            } else {
                ensure!(
                    initial["step"] == "blocked"
                        && initial["observed_identity"] == matches!(c.first, "held" | "recreated"),
                    "pre-move identity"
                );
            }
        }
        self.operation = "rename".into();
        let moved = self.root.join("moved.md");
        ensure!(
            disk(&self.memo, None)? == self.last && !moved.try_exists()?,
            "before rename"
        );
        fs::rename(&self.memo, &moved)?;
        let moved_disk = disk(&moved, None)?;
        ensure!(
            moved_disk == self.last,
            "rename must retain entity and bytes"
        );
        let hash = digest(moved_disk.data.as_ref().context("moved file")?);
        self.moved = Some(moved_disk);
        self.last = disk(&self.memo, None)?;
        ensure!(self.last.data.is_none(), "old path after rename");
        let captured = self.run_cli(&["scan"])?;
        let (status, state) = self.audit()?;
        let visible = self.run_cli(&["log"])?;
        let moved: Vec<_> = array(&state, "entries")?
            .iter()
            .filter(|e| e["renamed"] == true)
            .cloned()
            .collect();
        let moved_ids = ids(&moved)?;
        let logged = ids(items(&visible)?)?
            .iter()
            .filter(|id| moved_ids.contains(id))
            .count();
        self.details.as_object_mut().unwrap().extend(json!({
            "recorded":captured["recorded"],"held":captured["held"],"holds":array(&status,"holds")?.len(),
            "step":state["step"],"bound":state["bound"],"observed":state["observed_identity"],"moved":moved.len(),
            "in_log":logged,"eligible":count(&moved,"eligible"),"sent":count(&moved,"sent")
        }).as_object().unwrap().clone());
        self.placeholder = c.published() && count(&moved, "eligible") > 0;
        ensure!(
            captured["incomplete"] == false && moved.iter().all(|e| e["digest"] == hash),
            "incomplete or wrong renamed bytes"
        );
        if state["step"] == "prepared" && c.stage == "created" {
            let doc = self.add(REQUEST, TAIL, &[], Action::Write(Some(c.planned())))?;
            ensure!(
                doc["ref"] == self.reserved && doc["replayed"] == true,
                "recreated ID"
            );
            self.details["recreated"] = true.into();
            ensure!(
                doc == self.add(REQUEST, TAIL, &[], Action::Read)?,
                "recreated replay changed"
            );
        } else {
            ensure!(self.retry(false)? == self.retry(false)?, "rename replay");
        }
        let repeat = self.run_cli(&["scan"])?;
        let (status, state) = self.audit()?;
        let entries = array(&state, "entries")?;
        self.details["final_step"] = state["step"].clone();
        self.details["final_entries"] = entries.len().into();
        self.details["final_eligible"] = count(entries, "eligible").into();
        self.operation = "renamed".into();
        ensure!(
            moved.is_empty()
                && captured["recorded"] == 0
                && repeat["recorded"] == 0
                && entries
                    .iter()
                    .all(|e| e["renamed"] == false && e["eligible"] == false && e["sent"] == false),
            "renamed unresolved file recorded or eligible"
        );
        let reason = if c.first == "candidate" {
            "identity_unknown"
        } else {
            "write_in_doubt"
        };
        ensure!(
            expected_hold(&status, reason)
                && state["step"] == c.outcome
                && self.last.data.is_none(),
            "lost original hold"
        );
        ensure!(
            ids(entries)? == self.expected_ids(),
            "unexpected history after rename"
        );
        if c.outcome == "blocked" {
            ensure!(
                self.confirm(&["sync", "resolve", string(&state["file"])?, "--cancel"])?["cancelled"]
                    == true,
                "cancellation failed"
            );
            ensure!(
                self.run_cli(&["scan"])?["recorded"] == 1
                    && self.run_cli(&["scan"])?["recorded"] == 0,
                "missing or duplicate after cancellation"
            );
            let (_, withdrawn) = self.audit()?;
            let edited: Vec<_> = array(&withdrawn, "entries")?
                .iter()
                .filter(|e| e["renamed"] == true)
                .collect();
            ensure!(
                withdrawn["step"] == "cancelled" && edited.len() == 1,
                "cancelled state"
            );
            let e = edited[0];
            ensure!(
                e["private"] == true
                    && e["sent"] == false
                    && e["eligible"] == false
                    && e["digest"] == hash,
                "cancelled copy became public"
            );
            self.details["cancelled_private"] = true.into();
        }
        Ok(())
    }
    fn expected_ids(&self) -> Vec<String> {
        let mut expected = vec![];
        if self.c.existing() {
            expected.push(self.seed.clone());
        }
        if self.c.outcome == "done" {
            expected.push(self.reserved.clone());
        }
        expected
    }

    fn scope_case(&mut self) -> Result<()> {
        let (_, initial) = self.audit()?;
        let generation = initial["generation"].as_u64().context("scope generation")?;
        for (n, action) in [(1, "--exclude"), (2, "--include")] {
            let result = self.confirm(&["vault", "scope", action, MEMO])?;
            ensure!(
                result["excluded"] == if n == 1 { json!([MEMO]) } else { json!([]) },
                "scope update"
            );
            let (_, state) = self.audit()?;
            ensure!(
                state["generation"] == generation + n && state["planned_generation"] == generation,
                "planned generation changed"
            );
            ensure!(
                state["private"] == true
                    && array(&state, "entries")?
                        .iter()
                        .all(|e| e["private"] == true && e["eligible"] == false),
                "exclusion inheritance"
            );
        }
        ensure!(
            self.retry(false)? == self.retry(false)?,
            "scope replay changed"
        );
        self.scan(false)?;
        let (status, state) = self.audit()?;
        let entries = array(&state, "entries")?;
        let mut rows = ids(items(&self.run_cli(&["log"])?)?)?;
        let mut expected = self.expected_ids();
        self.details["step"] = state["step"].clone();
        self.details["eligible"] = count(entries, "eligible").into();
        self.details["generation_shift"] = (state["generation"].as_u64().context("generation")?
            - state["planned_generation"].as_u64().context("planned")?)
        .into();
        ensure!(
            state["step"] == self.c.outcome && ids(entries)? == expected,
            "history across scope change"
        );
        rows.sort();
        expected.sort();
        ensure!(rows == expected, "scope log");
        ensure!(
            entries
                .iter()
                .all(|e| e["private"] == true && e["eligible"] == false && e["sent"] == false),
            "private version became eligible"
        );
        ensure!(
            array(&status, "holds")?.len() == usize::from(self.c.outcome == "blocked"),
            "scope hold"
        );
        Ok(())
    }

    fn run(&mut self) -> Result<()> {
        let c = self.c;
        self.start()?;
        if c.change == "move" {
            return self.move_case();
        }
        if c.change == "exclude" {
            return self.scope_case();
        }
        self.mutate()?;
        if c.lock() {
            self.while_busy()?;
        }
        if c.first == "scan" {
            self.scan(true)?;
            self.inspect(if c.resumable() { "prepared" } else { c.outcome }, true)?;
        }
        let first = self.retry(c.resumable())?;
        self.scan(c.first == "add")?;
        ensure!(first == self.retry(false)?, "different receipt on replay");
        self.add(
            REQUEST,
            b"other-input",
            &["request_id_reused"],
            Action::Read,
        )?;
        if c.existing() && c.outcome == "blocked" {
            self.add("fresh-q2", TAIL, &["io_error"], Action::Read)?;
        }
        self.scan(false)?;
        self.inspect(c.outcome, true)?;
        ensure!(
            self.last.data.as_deref()
                == if c.resumable() {
                    Some(c.planned())
                } else {
                    c.restart()
                },
            "final working copy"
        );
        self.operation = "eligibility".into();
        ensure!(!self.placeholder, "empty CREATE_NEW placeholder eligible");
        Ok(())
    }
}

pub fn suite(work: &Path, cases: &[Case]) -> Result<()> {
    let parent = tempfile::Builder::new()
        .prefix("cases-")
        .tempdir_in(work)?
        .keep();
    let mut results = File::create_new(parent.join("results.jsonl"))?;
    let (mut passed, mut calls) = (0, 0);
    for &c in cases {
        let mut trial = Trial::new(work, &parent, c)?;
        let failure = trial
            .run()
            .err()
            .map(|e| format!("{}: {e:#}", trial.operation));
        if failure.is_none() {
            passed += 1;
        }
        calls += trial.calls;
        let row = json!({
            "case": c.name(), "expected": c.outcome, "stopped": trial.stopped,
            "processes": trial.calls, "placeholder_eligible": trial.placeholder,
            "busy": trial.busy, "details": trial.details, "failure": failure
        });
        writeln!(results, "{row}")?;
        results.flush()?;
        if let Some(error) = failure {
            println!("FAIL {} {error}", c.name());
        } else {
            println!("PASS {}", c.name());
        }
    }
    println!("{passed}/{} passed, {calls} child processes", cases.len());
    ensure!(passed == cases.len(), "ledger recovery cases failed");
    Ok(())
}
