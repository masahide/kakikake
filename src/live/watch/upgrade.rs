//! Private installer protocol. List only this user's live sessions served by
//! the package being replaced. Never pass a session ticket to the shell.
use super::*;
use std::fmt::Write;

pub(super) fn fingerprint(ticket: &str) -> String {
    model::digest(format!("upgrade:{ticket}").as_bytes())
}

pub(super) fn list(executable: &Path, json: bool) -> Result<Output> {
    let expected = executable.canonicalize()?;
    let mut lines = String::new();
    let mut items = Vec::new();
    for dir in ledger::registered_dirs()? {
        if !dir.join("watch.lock").try_exists()? || !running(&dir)? {
            continue;
        }
        let _control = ledger::lease(&dir, "control.lock", Duration::ZERO)?;
        let ticket = session(&dir)?;
        if ipc::server_exe(&ticket)?.canonicalize()? != expected {
            continue;
        }
        let state = ledger::registered_state(&dir)?;
        if super::super::fs::root_identity(Path::new(&state.root))? != state.root_id {
            return Err(Error::InvalidRoot);
        }
        let defaults = Watch::start();
        let (interval, sync) = logs::intervals(&dir)
            .ok()
            .flatten()
            .unwrap_or((defaults.interval_ms, defaults.sync_interval_secs));
        let proof = fingerprint(&ticket);
        // Only ASCII crosses the installer boundary, including on Windows
        // PowerShell 5.1. POSIX printf %b decodes these fixed-width octets.
        let mut encoded = String::new();
        for b in state.root.bytes() {
            write!(encoded, "\\0{b:03o}").unwrap();
        }
        writeln!(lines, "{proof}:{interval}:{sync}:{encoded}").unwrap();
        items.push(json!({"interval_ms":interval,"sync_interval_secs":sync}));
    }
    Ok(success("watch", json, json!({"items":items}), lines))
}
