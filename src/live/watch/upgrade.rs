//! Identify live sessions by the IPC server's executable before requesting
//! normal shutdown. Only the session fingerprint crosses the CLI boundary.
use super::*;
use std::fmt::Write;

pub fn fingerprint(ticket: &str) -> String {
    model::digest(format!("upgrade:{ticket}").as_bytes())
}

#[derive(PartialEq, Eq)]
pub(in super::super) struct Target {
    pub root: PathBuf,
    pub interval: u64,
    pub sync: u64,
    proof: String,
}

impl Target {
    pub fn stop(&self) -> Result<()> {
        let mut opts = Watch::start();
        opts.action = Some(Action::UpgradeStop {
            fingerprint: self.proof.clone(),
        });
        run(&self.root, opts, true).map(|_| ())
    }

    pub fn restart(&self, exe: &Path) -> bool {
        std::process::Command::new(exe)
            .arg("--vault")
            .arg(&self.root)
            .args([
                "watch",
                "start",
                "--interval-ms",
                &self.interval.to_string(),
                "--sync-interval-secs",
                &self.sync.to_string(),
                "--json",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success())
    }
}

pub(in super::super) fn targets(executable: &Path) -> Result<Vec<Target>> {
    let expected = executable.canonicalize()?;
    let mut targets = Vec::new();
    for dir in ledger::registered_dirs()? {
        // A launch may be in progress before the first scan and IPC are ready.
        // Do not treat it as an idle vault or interrupt a process we cannot identify.
        if dir.join("control.lock").try_exists()? && held(&dir, "control.lock")? {
            return Err(Error::Busy);
        }
        if !dir.join("watch.lock").try_exists()? || !running(&dir)? {
            if dir.join("owner.lock").try_exists()? && held(&dir, "owner.lock")? {
                return Err(Error::Busy);
            }
            continue;
        }
        let _control = ledger::lease(&dir, "control.lock", Duration::ZERO)?;
        let live = session_info(&dir)?;
        if ipc::server_exe(&live.ticket)?.canonicalize()? != expected {
            continue;
        }
        if !live.background {
            return Err(Error::ForegroundWatch);
        }
        let state = ledger::registered_state(&dir)?;
        let root = PathBuf::from(&state.root);
        if ledger::directory(&root)? != dir
            || super::super::fs::root_identity(&root)? != state.root_id
        {
            return Err(Error::InvalidRoot);
        }
        targets.push(Target {
            root,
            interval: live.interval_ms,
            sync: live.sync_interval_secs,
            proof: fingerprint(&live.ticket),
        });
    }
    targets.sort_by(|a, b| a.root.cmp(&b.root));
    Ok(targets)
}

pub fn list(executable: &Path, json: bool) -> Result<Output> {
    let mut lines = String::new();
    let mut items = Vec::new();
    for Target {
        root,
        interval,
        sync,
        proof,
    } in targets(executable)?
    {
        let mut encoded = String::new();
        for b in root.to_str().ok_or(Error::Invalid)?.bytes() {
            write!(encoded, "\\0{b:03o}").unwrap();
        }
        writeln!(lines, "{proof}:{interval}:{sync}:{encoded}").unwrap();
        items.push(json!({"interval_ms":interval,"sync_interval_secs":sync}));
    }
    Ok(success("watch", json, json!({"items":items}), lines))
}
