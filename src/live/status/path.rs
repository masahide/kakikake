use super::super::model::{Binding, Change, Step, now, same_path};
use super::*;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::time::Duration;
use zeroize::Zeroizing;

// Include pending writes and renamed branches. An old path from history
// alone cannot identify the file that currently occupies that path.
fn files_at<'a>(s: &'a State, path: &str) -> Result<BTreeSet<&'a str>> {
    let mut files = BTreeSet::new();
    for (file, b) in &s.bindings {
        if same_path(path, &b.path) {
            files.insert(file.as_str());
        }
    }
    for (file, candidates) in &s.candidates {
        if candidates.iter().any(|c| same_path(path, &c.path)) {
            files.insert(file.as_str());
        }
    }
    let writes = s
        .writes
        .values()
        .filter(|w| matches!(w.step, Step::Prepared | Step::Writing | Step::Blocked))
        .map(|w| &w.h);
    for h in writes.chain(s.sync.awaiting.values()) {
        if same_path(path, &h.path) {
            files.insert(&h.file);
        }
    }
    let parents = s
        .versions
        .iter()
        .flat_map(|e| e.h.parents.keys())
        .collect::<BTreeSet<_>>();
    for h in s.versions.iter().map(|e| &e.h) {
        if !parents.contains(&h.id) && same_path(path, &h.path) {
            files.insert(&h.file);
        }
    }
    let known = !files.is_empty();
    files.retain(|file| !suppressed(s, file));
    if known && files.is_empty() {
        return Err(Error::Path);
    }
    Ok(files)
}

pub(super) fn check(v: &Vault, path: &str) -> Result<Report> {
    if !scan::supported(path) {
        return Err(Error::Invalid);
    }
    let s = &v.state;
    let files = files_at(s, path)?;
    if files.len() > 1 {
        return Ok(unverifiable("ambiguous_path", None));
    }
    let file = files.first().copied();
    let current = if let Some(file) = file {
        if !valid_id(file) {
            return Err(Error::Corrupt);
        }
        let held = |reason| {
            let mut report = unverifiable(reason, Some(file));
            let step = review::next(s, file, reason);
            report.data["working_copy"]["next_step"] = json!(step);
            writeln!(report.text, "  {step}").unwrap();
            Ok(report)
        };
        if s.pending(file) {
            return held("write_in_doubt");
        }
        if s.candidates.contains_key(file) {
            return held("identity_unknown");
        }
        if s.waiting(file) {
            let blocked = s.blocked_downloads();
            let awaiting = s.sync.awaiting.values().filter(|h| h.file == file);
            if awaiting.clone().any(|h| !blocked.contains(&h.id)) {
                return held("not_downloaded");
            }
            let reason = if s.in_scope(path) {
                "excluded_parent"
            } else {
                "scope_excluded"
            };
            return Ok(unverifiable(reason, None));
        }
        let heads = v.head_set(file)?;
        let id = match v.representative(&heads) {
            Ok(id) => id,
            Err(Error::Conflict) => return Ok(conflict(s, file, &heads)),
            Err(Error::Withheld) if heads.len() == 1 => heads[0].clone(),
            Err(Error::Withheld) => return Ok(unverifiable("scan_failed", None)),
            Err(Error::NotFound) => return Ok(unverifiable("no_comparison", None)),
            Err(e) => return Err(e),
        };
        if let Some(hold) = s.holds.get(file) {
            return held(overview::reason(hold));
        }
        let e = s.entry(&id).ok_or(Error::Corrupt)?;
        if e.h.path != path {
            return Ok(unverifiable("version_changed", None));
        }
        Some(e)
    } else {
        None
    };
    // The Vault's lease pins the ledger. fs::read pins the path and excludes
    // writers while reading, then verifies the same instance and full length.
    v.check_root()?;
    let observed = observe(v, path, current.is_some());
    v.check_root()?;
    let snapshot = match observed {
        Ok(s) => s,
        Err(reason) => return Ok(unverifiable(reason, None)),
    };
    let Some(e) = current else {
        return match snapshot {
            None => Err(Error::Path),
            Some(_) => Ok(unrecorded("created", None)),
        };
    };
    let binding = s.bindings.get(&e.h.file);
    let original = Zeroizing::new(v.bytes(&e.h)?);
    compare(s, e, binding, &original, snapshot)
}

type Observed = (String, Zeroizing<Vec<u8>>);

fn observe(
    v: &Vault,
    path: &str,
    known: bool,
) -> std::result::Result<Option<Observed>, &'static str> {
    for attempt in 0..3 {
        let error = match fs::read(&v.root, path) {
            Ok(snapshot) => return Ok(Some((snapshot.identity, Zeroizing::new(snapshot.bytes)))),
            Err(e) => e,
        };
        let absent = error.kind() == ErrorKind::NotFound;
        let busy = matches!(error.raw_os_error(), Some(32 | 33))
            || matches!(
                error.kind(),
                ErrorKind::WouldBlock | ErrorKind::UnexpectedEof | ErrorKind::InvalidData
            );
        if attempt < 2 && (busy || absent) {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if absent {
            // A missing parent does not prove the deletion of a known file.
            if known
                && let Some((parent, _)) = path.rsplit_once('/')
                && fs::root(&v.root.join(parent)).is_err()
            {
                return Err("unavailable");
            }
            return Ok(None);
        }
        return Err(if busy {
            "resaving"
        } else if error.kind() == ErrorKind::PermissionDenied {
            "access_denied"
        } else {
            "unavailable"
        });
    }
    Err("resaving")
}

pub(super) fn compare(
    s: &State,
    e: &Entry,
    binding: Option<&Binding>,
    original: &[u8],
    disk: Option<Observed>,
) -> Result<Report> {
    let h = &e.h;
    if !h.matches(original) {
        return Err(Error::Corrupt);
    }
    let recorded = e
        .detection
        .clone()
        .or_else(|| scan::detect(&h.path, original));
    let visible = recorded.is_none().then_some(e);
    let deleted = h.change == Change::Deleted;
    let Some(binding) = binding else {
        return Ok(unverifiable("identity_unknown", None));
    };
    if binding.path != h.path || binding.absent != deleted || !binding.bases.contains(&h.id) {
        return Ok(unverifiable("version_changed", None));
    }
    match disk {
        None if !deleted => return Ok(unrecorded("deleted", visible)),
        Some(_) if deleted => return Ok(unrecorded("created", None)),
        Some((identity, bytes)) => {
            if s.missing.contains(&h.file) {
                return Ok(unverifiable("deletion_pending", Some(&h.file)));
            }
            if identity != binding.identity {
                return Ok(unverifiable("identity_changed", None));
            }
            if original != bytes.as_slice() {
                let previous = visible.filter(|_| scan::detect(&h.path, &bytes).is_none());
                return Ok(unrecorded("modified", previous));
            }
        }
        None => {}
    }
    let mut report = delivery(s, e, recorded.as_ref());
    let checked = stamp(now());
    let mut work = json!({"state":"matched","checked_at":checked,"last_recorded_ref":h.id});
    let what = if deleted {
        work["reason"] = json!("deleted");
        "削除の記録"
    } else {
        "現在の内容"
    };
    report.data["working_copy"] = work;
    report
        .text
        .insert_str(0, &format!("{what}  {} と一致（{checked} 照合）\n", h.id));
    Ok(report)
}

// Non-matches deliberately have no delivery fields from the previous version.
fn unmatched(state: &str) -> Report {
    Report::new(json!({
        "path":null, "ref":null, "local":null, "cloud":null, "peers":null, "attachments":null,
        "working_copy":{"state":state,"checked_at":stamp(now()),"last_recorded_ref":null}
    }))
}

fn unrecorded(reason: &'static str, previous: Option<&Entry>) -> Report {
    let mut report = unmatched("unrecorded");
    report.data["working_copy"]["reason"] = json!(reason);
    let label = match reason {
        "deleted" => "削除",
        "created" => "新規",
        _ => "変更",
    };
    let at = report.data["working_copy"]["checked_at"].as_str().unwrap();
    writeln!(report.text, "現在の内容  未記録（{label}、{at} 照合）").unwrap();
    if let Some(e) = previous {
        report.data["path"] = json!(safe(&e.h.path));
        report.data["working_copy"]["last_recorded_ref"] = json!(e.h.id);
        writeln!(report.text, "直前の記録  {}", e.h.id).unwrap();
    }
    report
        .text
        .push_str("この変更の送信は確認できません。記録後にもう一度確認してください。\n");
    report
}

fn unverifiable(reason: &'static str, hold: Option<&str>) -> Report {
    let mut report = unmatched("unverifiable");
    report.data["working_copy"]["reason"] = json!(reason);
    let at = report.data["working_copy"]["checked_at"].as_str().unwrap();
    writeln!(
        report.text,
        "照合不能  {}（{reason}）  {at}",
        overview::explain(reason)
    )
    .unwrap();
    if let Some(id) = hold {
        report.data["working_copy"]["hold_id"] = json!(id);
        writeln!(report.text, "保留ID  {id}").unwrap();
    }
    report.failure = Some(if reason == "access_denied" {
        (
            4,
            "access_denied",
            "読み取り権限とファイルの種類を確認してください。",
        )
    } else {
        (
            1,
            "io_error",
            "現在の内容を確認できません。status で保留を確認してください。",
        )
    });
    report
}

fn conflict(s: &State, file: &str, heads: &[String]) -> Report {
    let mut report = unmatched("conflict");
    let refs: Vec<_> = heads
        .iter()
        .filter(|id| s.entry(id).is_some_and(|e| s.visible(e)))
        .cloned()
        .collect();
    report.data["working_copy"]["conflict_id"] = json!(file);
    report.data["working_copy"]["current_refs"] = json!(refs);
    writeln!(
        report.text,
        "競合中  {file}  表示可能な版  {}",
        refs.join("  ")
    )
    .unwrap();
    let step = review::next(s, file, "conflict");
    report.data["working_copy"]["next_step"] = json!(step);
    writeln!(report.text, "  {step}").unwrap();
    report
}
