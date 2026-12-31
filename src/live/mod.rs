//! 作業フォルダに紐付いた Vault の登録、記録、同期と閲覧。
mod add;
mod crypto;
mod destination;
mod error;
mod fs;
mod help;
mod ignore;
mod ipc;
mod ledger;
mod model;
mod op;
mod quarantine;
mod read;
mod recovery;
mod replacement;
mod resolve;
mod retention;
mod scan;
mod setup;
mod status;
mod storage;
mod sync;
mod watch;
mod writer;

pub(super) use self::{add::Add, error::Error, setup::Setup, sync::Sync, watch::Watch};
use self::{
    error::{Result, success},
    ledger::Vault,
};
use super::{Command, Output};
pub(super) use recovery::{Backup, Restore};
pub(super) use replacement::Replacement;
use serde_json::json;
use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Clone, Copy)]
pub(super) struct Served<'a> {
    root: &'a Path,
    input: Option<&'a str>,
    gap: &'a AtomicBool,
}

pub fn help(command: &str, json: bool) -> Output {
    let usage = help::usage(command);
    success(
        "help",
        json,
        json!({"topic":command, "usage":usage, "next_cursor":null}),
        usage.to_owned(),
    )
}

pub(super) fn run(
    selected: Option<PathBuf>,
    cmd: Command,
    args: &[OsString],
    served: Option<Served<'_>>,
    json: bool,
) -> Result<Output> {
    if matches!(cmd, Command::Restore(_) | Command::Backup(_)) {
        if served.is_some() {
            return Err(Error::Invalid);
        }
        return recovery::run(selected.as_deref(), cmd, json);
    }
    if let Command::Vault(setup) = cmd {
        if served.is_some() {
            return Err(Error::Invalid);
        }
        return setup::run(selected, setup, json);
    }
    let root = if let Some(session) = served {
        session.root.to_owned()
    } else if matches!(&cmd, Command::Watch(w) if w.control_only()) {
        ledger::select_control(selected.as_deref())?
    } else {
        ledger::select(selected.as_deref())?
    };
    if let Command::Watch(w) = cmd {
        if served.is_some() {
            return Err(Error::Invalid);
        }
        return watch::run(&root, w, json);
    }
    let stdin;
    let input = if let Some(session) = served {
        session.input
    } else if matches!(cmd, Command::Add(Add { stdin: true, .. }))
        || matches!(&cmd,Command::Sync(s) if s.needs_stdin())
    {
        let mut s = String::new();
        std::io::stdin()
            .lock()
            .take((fs::MAX_BYTES + 1) as u64)
            .read_to_string(&mut s)
            .map_err(|_| Error::Invalid)?;
        if s.len() > fs::MAX_BYTES {
            return Err(Error::Invalid);
        }
        stdin = s;
        Some(stdin.as_str())
    } else {
        None
    };
    if served.is_none()
        && let Some(out) = watch::forward(&root, args, input)?
    {
        return Ok(out);
    }
    let direct = AtomicBool::new(false);
    let gap = served.map_or(&direct, |session| session.gap);
    if let Command::Sync(s) = cmd {
        return sync::command(&root, s, input, json, gap);
    }
    if let Command::Replacement(options) = cmd {
        return replacement::run(&root, options, json, gap);
    }
    let mut v = match cmd {
        Command::Log { .. } | Command::Search { .. } | Command::Show { .. } => {
            Vault::open_history(&root)?
        }
        _ => Vault::open(&root)?,
    };
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    match cmd {
        Command::Scan => {
            v.recover()?;
            let stats = v.scan_checked(gap)?;
            let mut out = success(
                "scan",
                json,
                json!({"recorded":stats.captured,"held":stats.held,"incomplete":stats.incomplete}),
                format!("新しい記録 {}件　保留 {}件\n", stats.captured, stats.held),
            );
            if stats.incomplete {
                let mut problem = Error::Partial.output("scan", json);
                if json {
                    let mut partial: serde_json::Value = serde_json::from_str(&out.stdout)?;
                    let error: serde_json::Value = serde_json::from_str(&problem.stdout)?;
                    partial["error"] = error["error"].clone();
                    partial["coverage"]["issues"] = json!([{"code":"unreadable"}]);
                    problem.stdout = format!("{partial}\n");
                } else {
                    problem.stdout = std::mem::take(&mut out.stdout);
                }
                return Ok(problem);
            }
            Ok(out)
        }
        Command::Add(a) => {
            v.recover()?;
            if a.preview {
                v.reserve_ticket()?;
            }
            let base = a.to.clone();
            match v.add(a, input, json) {
                Err(e @ (Error::Stale | Error::Conflict)) if base.is_some() => {
                    let base = base.unwrap();
                    let h = v.visible_header(&base)?;
                    let known = v.head_set(&h.file)?;
                    let refs = match v.representative(&known) {
                        Ok(one) => vec![one],
                        Err(_) => known
                            .into_iter()
                            .filter(|id| v.visible_header(id).is_ok())
                            .collect(),
                    };
                    let mut out = e.output("add", json);
                    if json {
                        let mut data: serde_json::Value = serde_json::from_str(&out.stdout)?;
                        data["error"]["base_ref"] = json!(base);
                        data["error"]["current_refs"] = json!(refs);
                        out.stdout = format!("{data}\n");
                    } else if !refs.is_empty() {
                        out.stderr
                            .push_str(&format!("記録上の候補  {}\n", refs.join(" ")));
                    }
                    Ok(out)
                }
                other => other,
            }
        }
        Command::Status { reference, path } => {
            status::run(&v, reference.as_deref(), path.as_deref(), json)
        }
        Command::Log { .. } | Command::Search { .. } | Command::Show { .. } => {
            if !matches!(cmd, Command::Show { .. }) {
                v.reserve_ticket()?;
            }
            read::run(&v, &cmd, json)
        }
        _ => Err(Error::Invalid),
    }
}
