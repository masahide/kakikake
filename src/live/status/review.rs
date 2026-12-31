//! 同じファイルに複数の保留があっても、最後に見つけた理由で上書きしない。
use super::*;
use crate::cli::i18n::status as msg;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn next(s: &State, file: &str, code: &str) -> String {
    // 衝突がある間は resolve が受理されない。置き換え候補も残る場合は衝突を先に案内する。
    if s.holds
        .get(file)
        .is_some_and(|why| why == "identity_conflict")
        || code == "identity_conflict"
    {
        return msg::rename_files().into();
    }
    let resolve = format!("kakikake sync resolve {file}");
    match code {
        "identity_unknown" => msg::review_replacement(resolve),
        "path_occupied" if s.bindings.contains_key(file) => msg::rename_local().into(),
        "path_occupied" => msg::save_as(resolve),
        "remote_move" => msg::review_move(resolve),
        "deletion_pending" if s.missing.contains(file) => msg::review_deletion(resolve),
        "local_edit" | "conflict" if s.bindings.get(file).is_some_and(|b| b.absent) => {
            msg::restore_version(resolve)
        }
        "deletion_pending" | "local_edit" => msg::keep_local(resolve),
        "write_in_doubt" => msg::review_write(resolve),
        "conflict" => msg::resolve_conflict(resolve),
        "pending_download" | "not_downloaded" if s.settings.paused => msg::review_resume().into(),
        "pending_download" | "not_downloaded" => msg::review_connection().into(),
        "scope_excluded" | "excluded_parent" => msg::review_scope().into(),
        _ => msg::review_access().into(),
    }
}

pub(super) fn holds(s: &State, downloads: &BTreeSet<&str>, report: &mut Report) -> Result<()> {
    let mut entries = BTreeMap::<(&str, &str), Option<i64>>::new();
    for file in downloads {
        entries.insert((file, "pending_download"), None);
    }
    for (file, code) in &s.holds {
        if code != "pending_download" {
            entries.insert((file, overview::reason(code)), None);
        }
    }
    for file in &s.missing {
        entries.insert((file, "deletion_pending"), None);
    }
    for (file, candidates) in &s.candidates {
        entries.insert((file, "identity_unknown"), candidates.first().map(|c| c.at));
    }
    for w in s.pending_writes() {
        entries.insert(
            (&w.h.file, "write_in_doubt"),
            (!w.incoming).then_some(w.h.at),
        );
    }
    let mut reviews = vec![];
    for ((file, code), since) in entries {
        if suppressed(s, file) {
            continue;
        }
        if !valid_id(file) {
            return Err(Error::Corrupt);
        }
        let step = next(s, file, code);
        writeln!(
            report.text,
            "{}",
            msg::hold(file, overview::explain(code), code, &step)
        )
        .unwrap();
        reviews
            .push(json!({"hold_id":file,"reason":code,"since":since.map(stamp),"next_step":step}));
    }
    report.data["holds"] = json!(reviews);
    Ok(())
}

pub(super) fn downloads<'a>(s: &'a State, report: &mut Report) -> Result<BTreeSet<&'a str>> {
    let blocked = s.blocked_downloads();
    let mut pending = Vec::new();
    let mut files = BTreeSet::new();
    let mut excluded = 0usize;
    let mut excluded_parent = 0usize;
    for (id, h) in &s.sync.awaiting {
        if suppressed(s, &h.file) {
            continue;
        }
        if id != &h.id || !valid_id(id) || !valid_id(&h.file) {
            return Err(Error::Corrupt);
        }
        if !s.in_scope(&h.path) {
            excluded += 1;
        } else if blocked.contains(id) {
            excluded_parent += 1;
        } else {
            pending.push(id);
            files.insert(h.file.as_str());
        }
    }
    if !pending.is_empty() || excluded + excluded_parent > 0 {
        writeln!(
            report.text,
            "{}",
            msg::downloads(pending.len(), excluded, excluded_parent)
        )
        .unwrap();
        for id in &pending {
            writeln!(report.text, "{}", msg::awaiting(id)).unwrap();
        }
        if excluded + excluded_parent > 0 {
            writeln!(report.text, "  {}", msg::review_scope()).unwrap();
        }
    }
    report.data["downloads"] = json!({
        "pending":pending.len(),"excluded":excluded,"excluded_parent":excluded_parent
    });
    report.data["pending_downloads"] = json!(pending);
    Ok(files)
}
