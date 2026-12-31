use super::super::storage::Remote;
use super::*;
use crate::cli::i18n::{common, status as msg};
use std::collections::{BTreeMap, BTreeSet};

// Never return raw reason strings from the ledger or external commands.
pub(super) fn reason(code: &str) -> &'static str {
    match code {
        "identity_unknown" => "identity_unknown",
        "identity_conflict" => "identity_conflict",
        "deletion_pending" => "deletion_pending",
        "write_in_doubt" => "write_in_doubt",
        "conflict" => "conflict",
        "path_occupied" => "path_occupied",
        "remote_move" => "remote_move",
        "local_edit" => "local_edit",
        "pending_download" => "pending_download",
        _ => "unverifiable",
    }
}

pub(super) fn explain(code: &str) -> &'static str {
    match code {
        "identity_unknown" => msg::identity_unknown(),
        "identity_changed" => msg::identity_changed(),
        "identity_conflict" => msg::identity_conflict(),
        "deletion_pending" => msg::deletion_pending(),
        "write_in_doubt" => msg::write_in_doubt(),
        "conflict" => msg::conflict(),
        "path_occupied" | "ambiguous_path" => msg::path_occupied(),
        "remote_move" => msg::remote_move(),
        "local_edit" => msg::local_edit(),
        "pending_download" | "not_downloaded" => msg::not_downloaded(),
        "scope_excluded" => msg::scope_excluded(),
        "excluded_parent" => msg::excluded_parent(),
        "version_changed" => msg::version_changed(),
        "resaving" => msg::resaving(),
        "access_denied" => msg::access_denied(),
        "scan_failed" => msg::scan_failed(),
        "auth_expired" => msg::auth_expired(),
        "cloud_full" => msg::cloud_full(),
        "sync_unavailable" => msg::sync_unavailable(),
        "sync_paused" => msg::sync_paused(),
        "verification_failed" => msg::verification_failed(),
        _ => msg::unverifiable(),
    }
}

fn stop(s: &State) -> Option<(&'static str, Option<String>)> {
    if s.settings.paused {
        return Some(("sync_paused", None));
    }
    let (at, code) = s.sync.failed.as_ref()?;
    let code = match code.as_str() {
        "auth_expired" => "auth_expired",
        "quota_exceeded" | "cloud_full" => "cloud_full",
        "sync_paused" => "sync_paused",
        "verification_failed" => "verification_failed",
        _ => "sync_unavailable",
    };
    Some((code, Some(stamp(*at))))
}

fn stop_steps(code: &str) -> Vec<&'static str> {
    match code {
        "auth_expired" => vec![msg::sign_in(), msg::retry()],
        "cloud_full" => vec![msg::check_quota(), msg::retry_upload()],
        "sync_paused" => vec![msg::resume()],
        "verification_failed" => {
            vec![msg::check_key()]
        }
        _ => vec![msg::reconnect()],
    }
}

fn purges(s: &State, report: &mut Report) -> Result<()> {
    let git = matches!(&s.settings.remote, Some(Remote::Git(_)));
    // A successful remote check can confirm a stop during local recovery.
    // Count an ID in both sets only once, using the confirmed state.
    let stopping = s.sync.stopping.difference(&s.sync.retired);
    let mut entries = Vec::new();
    let mut pending = 0usize;
    for id in stopping {
        if !valid_id(id) {
            return Err(Error::Corrupt);
        }
        entries.push(
            json!({"file_id":id,"state":"stopping","erased":false,"reason":"stop_unconfirmed"}),
        );
        pending += 1;
    }
    let reason = if git {
        "git_history_retained"
    } else {
        "erasure_unverified"
    };
    let mut quarantines = Vec::new();
    let waiting = s.quarantines();
    for id in &s.sync.retired {
        if !valid_id(id) {
            return Err(Error::Corrupt);
        }
        entries.push(json!({"file_id":id,"state":"retired","erased":false,"reason":reason}));
        if waiting.contains(id.as_str()) {
            quarantines.push(json!({
                "quarantine_id":id, "device":device(s, &s.device), "reason":"local_changes_after_stop"
            }));
            writeln!(report.text, "{}", msg::quarantined(id)).unwrap();
        }
    }
    report.data["quarantines"] = json!(quarantines);
    report.data["erasure"] = super::erasure(s);
    let retired = s.sync.retired.len();
    if !entries.is_empty() {
        writeln!(report.text, "{}", msg::distribution(pending, retired)).unwrap();
        for id in s.sync.stopping.difference(&s.sync.retired) {
            writeln!(report.text, "{}", msg::stopping(id)).unwrap();
        }
        for id in &s.sync.retired {
            writeln!(report.text, "{}", msg::retired(id)).unwrap();
        }
        report.text.push_str(if git {
            msg::git_retained()
        } else {
            msg::erasure_unconfirmed()
        });
    }
    report.data["purge_counts"] = json!({"stopping":pending,"retired":retired});
    report.data["purges"] = json!(entries);
    Ok(())
}

fn queue(s: &State, report: &mut Report) {
    let mut pending = Vec::new();
    let mut held = Vec::new();
    let mut unconfirmed = Vec::new();
    let mut scans = Vec::new();
    for e in &s.versions {
        if suppressed(s, &e.h.file) {
            continue;
        }
        let id = &e.h.id;
        match cloud(s, e) {
            "pending" => pending.push(id),
            "held" => held.push(id),
            "unconfirmed" => unconfirmed.push(id),
            _ => {}
        }
        if let Some(d) = &e.detection {
            let (mut scan, label) = notice(d);
            scan["ref"] = json!(id);
            scans.push(scan);
            writeln!(report.text, "{}", msg::held(id, label)).unwrap();
        }
    }
    for (label, ids) in [
        (common::pending(), &pending),
        (msg::unconfirmed_upload(), &unconfirmed),
    ] {
        for id in ids {
            writeln!(report.text, "{label}  {id}").unwrap();
        }
    }
    report.data["pending"] = json!(pending);
    report.data["held_transfers"] = json!(held);
    report.data["unconfirmed"] = json!(unconfirmed);
    report.data["scans"] = json!(scans);
}

fn conflicts(v: &Vault, report: &mut Report) -> Result<Vec<Value>> {
    // Compute all frontier sets once, not one full history scan per file.
    let s = &v.state;
    let mut by_file = BTreeMap::<&str, BTreeSet<&String>>::new();
    for e in &s.versions {
        let set = by_file.entry(&e.h.file).or_default();
        for parent in e.h.parents.keys() {
            set.remove(parent);
        }
        if s.visible(e) && !suppressed(s, &e.h.file) {
            set.insert(&e.h.id);
        }
    }
    let mut conflicts = Vec::new();
    for (file, ids) in by_file {
        if ids.len() < 2 {
            continue;
        }
        let refs: Vec<_> = ids.into_iter().cloned().collect();
        match v.representative(&refs) {
            Ok(_) => continue,
            Err(Error::Conflict) => {}
            Err(e) => return Err(e),
        }
        writeln!(report.text, "{}", msg::file_conflict(file)).unwrap();
        let mut versions = Vec::new();
        for id in &refs {
            let h = &s.entry(id).ok_or(Error::Corrupt)?.h;
            let name = device(s, &h.author);
            let at = stamp(h.at);
            writeln!(report.text, "  {id}  {name}  {at}").unwrap();
            versions.push(json!({"ref":id,"device":name,"at":at}));
        }
        let step = review::next(s, file, "conflict");
        if !s.holds.get(file).is_some_and(|code| code == "conflict") {
            writeln!(report.text, "  {step}").unwrap();
        }
        conflicts.push(
            json!({"conflict_id":file,"current_refs":refs,"versions":versions,"next_step":step}),
        );
    }
    Ok(conflicts)
}

pub(super) fn summary(v: &Vault) -> Result<Report> {
    let mut report = snapshot(&v.state)?;
    let root = safe(&v.state.root);
    report.data["vault_root"] = json!(root);
    report.data["vault_id"] = json!(v.state.vault);
    report.text.insert_str(0, &msg::folder(root));
    let storage = super::super::retention::storage(v)?;
    writeln!(
        report.text,
        "{}",
        msg::storage(
            &storage["local"]["used_bytes"],
            &storage["local"]["history_bytes"],
            &storage["local"]["reclaimable_bytes"]
        )
    )
    .unwrap();
    if let Some(bytes) = storage["local"]["available_bytes"].as_u64() {
        writeln!(report.text, "{}", msg::available(bytes)).unwrap();
    } else {
        report.text.push_str(msg::space_unknown());
    }
    report.text.push_str(msg::prune_estimate());
    match &v.state.settings.remote {
        Some(Remote::Git(_)) => report.text.push_str(msg::git_storage()),
        Some(Remote::Gcs { .. }) => report.text.push_str(msg::gcs_storage()),
        None => (),
    }
    report.data["storage"] = storage;
    report.data["conflicts"] = json!(conflicts(v, &mut report)?);
    Ok(report)
}

pub(super) fn snapshot(s: &State) -> Result<Report> {
    let (scope, label) = if s.settings.remote.is_none() {
        ("local_only", common::local_only())
    } else if s.settings.excluded.is_empty() {
        ("all", msg::all_tracked())
    } else {
        ("selected", msg::selected())
    };
    let last = s.sync.last_success.map(stamp);
    let unknown = json!({"used_bytes":null,"history_bytes":null,"available_bytes":null,"reclaimable_bytes":null});
    let mut report = Report::new(json!({
        "management_format":s.format,
        "scope":scope, "scope_at":null, "last_sync_success":last, "sync_stop":null,
        "holds":[], "quarantines":[], "recording_failures":[], "scan_failed":false,
        "storage":{"local":unknown,"cloud":unknown}
    }));
    report.text.push_str(msg::recorded_only());
    if !s.replacement_holds.is_empty() {
        report.text.push_str(msg::holds_configured());
    }
    writeln!(report.text, "{}", msg::scope(label)).unwrap();
    writeln!(report.text, "{}", msg::last_success(when(&last))).unwrap();
    let unsent = super::super::sync::Unsent::from_state(s);
    if let Some(summary) = unsent.summary() {
        writeln!(report.text, "{summary}").unwrap();
    }
    report.data["unsent"] = json!(unsent);
    let mut steps = vec![];
    if let Some((code, at)) = stop(s) {
        report.data["sync_stop"] = json!({"reason":code,"at":at});
        writeln!(
            report.text,
            "{}",
            msg::stop_reason(explain(code), code, when(&at))
        )
        .unwrap();
        steps.extend(stop_steps(code));
    }
    purges(s, &mut report)?;
    if !s.sync.stopping.is_subset(&s.sync.retired) && !s.settings.paused {
        steps.push(msg::check_stop());
    }
    queue(s, &mut report);
    let downloads = review::downloads(s, &mut report)?;
    review::holds(s, &downloads, &mut report)?;
    if s.incomplete {
        report.data["recording_failures"] = json!([{"reason":"read_failed","at":null}]);
        report.text.push_str(msg::last_scan_incomplete());
        steps.push(msg::check_files());
    }
    if !report.data["scans"].as_array().unwrap().is_empty() {
        steps.push(msg::check_holds());
    }
    for step in &steps {
        writeln!(report.text, "{}", msg::next_step(step)).unwrap();
    }
    report.data["next_steps"] = json!(steps);
    Ok(report)
}
