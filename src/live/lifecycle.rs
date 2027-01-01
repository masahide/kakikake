//! The verified download performs upgrades. The installed command removes only itself.
mod binary;
mod retained;
#[cfg(windows)]
mod windows;

use super::{
    Error, Output, Result,
    error::{safe, success},
    ledger,
    watch::upgrade,
};
use crate::cli::i18n::text;
use binary::Binary;
use serde_json::json;
use std::{
    fmt::Write,
    fs,
    io::{self, IsTerminal, Write as _},
    path::{Path, PathBuf},
};

fn display(path: &Path) -> String {
    safe(&path.to_string_lossy())
}

pub(in crate::cli) fn version(json: bool) -> Output {
    let version = binary::version();
    success(
        "version",
        json,
        json!({"version": version}),
        format!("kakikake {version}\n"),
    )
}

fn installed(path: &Path, status: &str, json: bool, count: usize) -> Output {
    let version = binary::version();
    let label = match status {
        "unchanged" => text("最新版です", "Already installed"),
        "updated" => text("更新しました", "Updated"),
        _ => text("インストールしました", "Installed"),
    };
    success(
        "install",
        json,
        json!({
            "status": status, "path": path, "version": version, "restarted": count
        }),
        format!("{label}  kakikake {version}\n  {}\n", display(path)),
    )
}

fn failed(command: &str, path: &Path, json: bool, err: Error) -> Output {
    let message = if err == Error::Conflict {
        text(
            "本体を識別できないか、同じ版の内容が異なるか、古い版です。",
            "Unrecognized file, conflicting build, or older version.",
        )
    } else {
        text("処理を中止しました。", "Operation stopped.")
    };
    let mut data = json!({"path":path});
    if command == "uninstall" {
        data["cleanup_failed"] = json!([{"kind":"binary","path":path}]);
    }
    err.output_with(
        command,
        json,
        data,
        format!("{message}\n  {}\n", display(path)),
        |_| {},
    )
}

pub(super) fn install(hash: &str, json: bool) -> Result<Output> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Invalid);
    }
    let source = std::env::current_exe()?;
    let next = Binary::inspect(&source)?;
    if next.hash != hash || next.version.to_string() != binary::version().trim_start_matches('v') {
        return Err(Error::Corrupt);
    }
    let dest = binary::destination(true)?;
    let update = || -> Result<Output> {
        let old = match fs::symlink_metadata(&dest) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
            Ok(_) => Some(Binary::inspect(&dest)?),
        };
        if let Some(old) = &old {
            if old.hash == next.hash {
                return Ok(installed(&dest, "unchanged", json, 0));
            }
            if old.version >= next.version {
                return Err(Error::Conflict);
            }
        }
        // Complete all writes and verification before pausing any watchers.
        let stage = binary::stage(&source, &dest, hash)?;
        let Some(old) = old else {
            stage.persist_noclobber(&dest).map_err(|_| Error::Io)?;
            return Ok(installed(&dest, "installed", json, 0));
        };
        let jobs = upgrade::targets(&dest)?;
        Ok(change(&dest, &old, &jobs, Some((stage, hash)), json))
    };
    Ok(update().unwrap_or_else(|e| failed("install", &dest, json, e)))
}

fn accepted(input: &str) -> bool {
    let s = input.trim();
    s.eq_ignore_ascii_case("y") || s.eq_ignore_ascii_case("yes")
}

fn confirm(dest: &Path, count: usize) -> Result<bool> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}  {}", text("削除する本体", "Remove"), display(dest))?;
    writeln!(
        out,
        "{}  {count}",
        text("停止する自動記録の件数", "Background watches to stop")
    )?;
    writeln!(
        out,
        "{}",
        text(
            "メモ、履歴、設定、鍵は残ります。",
            "Notes, history, settings and keys will be kept."
        )
    )?;
    write!(
        out,
        "{} ",
        text(
            "アンインストールを続行しますか？ [y/N]",
            "Continue uninstalling? [y/N]"
        )
    )?;
    out.flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(accepted(&input))
}

pub(super) fn uninstall(force: bool, json: bool) -> Result<Output> {
    if !force && (json || !io::stdin().is_terminal() || !io::stdout().is_terminal()) {
        return Err(Error::ConfirmUninstall);
    }
    let dest = binary::destination(false)?;
    let remove = || -> Result<Output> {
        if std::env::current_exe()?.canonicalize()? != dest.canonicalize()? {
            return Err(Error::Conflict);
        }
        let old = Binary::inspect(&dest)?;
        let jobs = upgrade::targets(&dest)?;
        if !force && !confirm(&dest, jobs.len())? {
            return Ok(success(
                "uninstall",
                json,
                json!({"status":"cancelled"}),
                text("中止しました。\n", "Cancelled.\n").to_owned(),
            ));
        }
        Ok(change(&dest, &old, &jobs, None, json))
    };
    Ok(remove().unwrap_or_else(|e| failed("uninstall", &dest, json, e)))
}

fn change(
    dest: &Path,
    old: &Binary,
    jobs: &[upgrade::Target],
    replacement: Option<(tempfile::NamedTempFile, &str)>,
    json: bool,
) -> Output {
    let hash = replacement.as_ref().map(|(_, hash)| *hash);
    let command = if hash.is_some() {
        "install"
    } else {
        "uninstall"
    };
    let mut stopped = Vec::new();
    let mut pending = None;
    let result = (|| -> Result<()> {
        old.check(dest)?;
        if upgrade::targets(dest)? != jobs {
            return Err(Error::Stale);
        }
        for job in jobs {
            let state = job.stop();
            if state.is_ok() || state == Err(Error::Partial) {
                stopped.push(job);
            }
            state?;
        }
        if !upgrade::targets(dest)?.is_empty() {
            return Err(Error::Stale);
        }
        if let Some((file, expected)) = replacement {
            // A final scan can take minutes. Check the staged bytes again after it.
            if Binary::inspect(file.path())?.hash != expected {
                return Err(Error::Corrupt);
            }
            old.check(dest)?;
            file.persist(dest).map_err(|_| Error::Io)?;
        } else {
            pending = old.delete(dest)?;
        }
        Ok(())
    })();
    if result.is_ok() && hash.is_none() {
        let mut data = json!({"status":"uninstalled","path":dest,"stopped":stopped.len(),
            "cleanup_pending":[], "cleanup_failed":[]});
        let mut body = if let Some(path) = pending {
            data["cleanup_pending"] = json!([{"kind":"binary","path":path}]);
            format!(
                "{}  {}\n{}  {}\n",
                text("インストール先から取り除きました", "Removed from"),
                display(dest),
                text("終了後に削除します", "Pending deletion after exit"),
                display(&path)
            )
        } else {
            format!(
                "{}  {}\n",
                text("本体を削除しました", "Removed"),
                display(dest)
            )
        };
        retained::Inventory::collect().render(&mut body, &mut data);
        return success("uninstall", json, data, body);
    }
    // On failure never restart from a different executable at the same path.
    let mut missed = Vec::new();
    let mut lines = String::new();
    for job in &stopped {
        let trusted = match (result, hash) {
            (Ok(()), Some(expected)) => Binary::inspect(dest).is_ok_and(|b| b.hash == expected),
            _ => old.check(dest).is_ok(),
        };
        if !trusted || !job.restart(dest) {
            let folder = display(&job.root);
            let _ = writeln!(
                lines,
                "{folder}\n  kakikake watch start --interval-ms {} --sync-interval-secs {}",
                job.interval, job.sync
            );
            missed.push(
                json!({"root":job.root,"interval_ms":job.interval,"sync_interval_secs":job.sync}),
            );
        }
    }
    if !missed.is_empty() {
        let label = if result.is_ok() {
            text("更新済み", "Updated")
        } else {
            text("処理を中止しました", "Operation stopped")
        };
        let tip = text(
            "次のフォルダで再開してください。",
            "Restart in each listed folder.",
        );
        return Error::Partial.output_with(
            command,
            json,
            json!({"path":dest,"updated":result.is_ok(),"not_restarted":missed}),
            format!("{label}  {}\n{tip}\n{lines}", display(dest)),
            |_| {},
        );
    }
    match result {
        Ok(()) => installed(dest, "updated", json, stopped.len()),
        Err(err) => failed(command, dest, json, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consent_requires_a_positive_answer() {
        for s in ["", "\n", " ", "N", "no", "maybe", "yes!"] {
            assert!(!accepted(s));
        }
        for s in ["Y", "yes", " Yes\r\n"] {
            assert!(accepted(s));
        }
    }
}
