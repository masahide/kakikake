//! 保留の解決。本人が確認した候補・全親・ディスク内容のいずれかが変われば確定しない。
use super::{
    super::Output,
    Error, Result,
    error::{safe, success},
    fs,
    ledger::Vault,
    model::*,
    scan,
};
use crate::cli::i18n::sync as msg;
use serde_json::json;
use std::{
    collections::BTreeSet,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("choice").args(["same","separate","keep_local","delete","use_ref","stdin","as_path","cancel","discard","rescue","release","defer"]).multiple(false)))]
pub struct Options {
    pub file: String,
    #[arg(long)]
    pub discard: bool,
    #[arg(long)]
    pub rescue: Option<PathBuf>,
    #[arg(long)]
    pub release: Option<PathBuf>,
    #[arg(long)]
    pub defer: bool,
    #[arg(long = "as")]
    as_path: Option<String>,
    #[arg(long)]
    cancel: bool,
    #[arg(long)]
    same: bool,
    #[arg(long)]
    separate: bool,
    #[arg(long)]
    keep_local: bool,
    #[arg(long)]
    delete: bool,
    #[arg(long = "use")]
    use_ref: Option<String>,
    #[arg(long)]
    pub stdin: bool,
    #[arg(long, conflicts_with = "confirm")]
    pub preview: bool,
    #[arg(long)]
    pub confirm: Option<String>,
}

#[derive(Clone, Copy)]
enum Resolution<'a> {
    Cancel,
    As(&'a str),
    Same,
    Separate,
    KeepLocal,
    Delete,
    Merge,
    Use(&'a str),
}

impl Resolution<'_> {
    // JSON 応答と確認トークンの計算で使う操作名。
    fn name(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::As(_) => "as",
            Self::Same => "same",
            Self::Separate => "separate",
            Self::KeepLocal => "keep_local",
            Self::Delete => "delete",
            Self::Merge => "merge",
            Self::Use(_) => "use",
        }
    }
}

impl Options {
    fn resolution(&self) -> Option<Resolution<'_>> {
        Some(if self.cancel {
            Resolution::Cancel
        } else if let Some(path) = &self.as_path {
            Resolution::As(path)
        } else if self.same {
            Resolution::Same
        } else if self.separate {
            Resolution::Separate
        } else if self.keep_local {
            Resolution::KeepLocal
        } else if self.delete {
            Resolution::Delete
        } else if self.stdin {
            Resolution::Merge
        } else {
            Resolution::Use(self.use_ref.as_deref()?)
        })
    }
}

fn require_absent(root: &Path, path: &str) -> Result<()> {
    match fs::read(root, path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(Error::Stale),
        Err(e) => Err(e.into()),
    }
}

// 別名にした候補を含めて再確認する。読めない状態では保留を解除しない。
fn check_cancel(root: &Path, original: &str, candidates: &[Candidate]) -> Result<()> {
    let paths = std::iter::once(original)
        .chain(candidates.iter().map(|item| item.path.as_str()))
        .collect::<BTreeSet<_>>();
    for path in paths {
        require_absent(root, path)?;
    }
    Ok(())
}

fn pin_current(root: &Path, path: &str, current: &fs::Snapshot) -> Result<fs::Guard> {
    let mut guard = fs::open(root, path)?;
    let now = guard.snapshot()?;
    if now.identity != current.identity
        || now.parent_id != current.parent_id
        || now.bytes != current.bytes
    {
        return Err(Error::Stale);
    }
    Ok(guard)
}

// 手動解決と自動で継続する置換は同じ検証・親子関係・再検査を使う。
pub(super) fn matches_current(item: &Candidate, path: &str, current: &fs::Snapshot) -> bool {
    current.identity == item.identity && digest(&current.bytes) == item.digest && item.path == path
}

pub(super) fn prepare_candidate(
    v: &Vault,
    file: &str,
    b: &mut Binding,
    item: &Candidate,
    bytes: &[u8],
    protection: &mut Protection,
) -> Result<Option<Entry>> {
    if digest(bytes) != item.digest {
        return Err(Error::Corrupt);
    }
    let changed = if let Some(base) = b.bases.first() {
        let prev = v.state.entry(base).ok_or(Error::Corrupt)?;
        prev.h.change == Change::Deleted
            || prev.h.digest != item.digest
            || prev.h.path != item.path
            || v.bytes(&prev.h)? != bytes
    } else {
        true
    };
    let entry = if changed {
        let h = Header {
            id: item.id.clone(),
            file: file.to_owned(),
            path: item.path.clone(),
            at: item.at,
            author: v.state.device.clone(),
            size: bytes.len(),
            digest: item.digest.clone(),
            change: if b.bases.is_empty() {
                Change::Created
            } else {
                Change::Modified
            },
            parents: direct(&b.bases),
        };
        if protection.detection.is_none() {
            protection.detection = scan::detect(&item.path, bytes);
        }
        b.bases = vec![item.id.clone()];
        Some(Entry {
            h,
            detection: protection.detection.clone(),
            private: protection.private || item.private || !v.state.in_scope(&item.path),
            sent: None,
            received: None,
        })
    } else {
        None
    };
    b.identity.clone_from(&item.identity);
    b.path.clone_from(&item.path);
    b.absent = false;
    Ok(entry)
}

pub fn run(root: &Path, args: Options, input: Option<&str>, json: bool) -> Result<Output> {
    let mut v = Vault::open(root)?;
    let quarantine = args.rescue.is_some() || args.release.is_some() || args.defer || args.discard;
    let kind = args.resolution();
    if quarantine || (kind.is_none() && v.state.quarantined(&args.file)) {
        return super::quarantine::run(&mut v, args, json);
    }
    v.recover()?;
    let f = args.file.clone();
    if !valid_id(&f) || v.state.sync.retired.contains(&f) {
        return Err(Error::NotFound);
    }
    let heads = v.head_set(&f)?;
    let interrupted = v.state.writes.values().find(|w| {
        w.h.file == f && w.before.is_none() && matches!(w.step, Step::Blocked | Step::Prepared)
    });
    if heads.is_empty() && interrupted.is_none() {
        return Err(Error::NotFound);
    }
    if v.state.waiting(&f) {
        return Err(Error::Stale);
    }
    let before = v.state.bindings.get(&f).cloned();
    if v.state
        .holds
        .get(&f)
        .is_some_and(|why| why == "identity_conflict")
    {
        return Err(Error::Conflict);
    }
    let candidates = v.state.candidates.get(&f).cloned().unwrap_or_default();
    let path = if let Some(Resolution::As(alias)) = kind {
        let path = fs::relative(alias)?;
        if !scan::supported(&path) || !v.state.in_scope(&path) {
            return Err(Error::Invalid);
        }
        path
    } else if matches!(kind, Some(Resolution::Same | Resolution::Separate))
        && !candidates.is_empty()
    {
        candidates.last().ok_or(Error::NotFound)?.path.clone()
    } else if let Some(b) = &before {
        b.path.clone()
    } else if let Some(w) = interrupted {
        w.h.path.clone()
    } else {
        v.visible_header(&heads[0])?.path.clone()
    };
    v.state.ignore.require_tracked(&path)?;
    let current = match fs::read(root, &path) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let cancel = matches!(kind, Some(Resolution::Cancel));
    if scan::detect_text(&path).is_some() && !cancel {
        return Err(Error::Withheld);
    }
    let snapshot = current
        .as_ref()
        .map(|s| (&s.identity, &s.parent_id, digest(&s.bytes)));
    let active = v
        .state
        .pending_writes()
        .filter(|w| w.h.file == f)
        .cloned()
        .collect::<Vec<_>>();
    let kind = kind.ok_or(Error::NeedInput)?;
    let name = kind.name();
    let action = digest(&serde_json::to_vec(&(
        &f,
        name,
        &heads,
        &before,
        &path,
        &snapshot,
        &candidates,
        &active,
        &args.use_ref,
        input,
        &v.state.settings,
    ))?);
    let mut protected = v.state.protections(&f);
    let mut private = !v.state.in_scope(&path);
    let data = match kind {
        Resolution::Cancel => {
            if active.is_empty() && candidates.is_empty()
                || !candidates.is_empty() && (!active.is_empty() || before.is_none())
                || active.iter().any(|w| w.step == Step::Writing)
            {
                return Err(Error::InDoubt);
            }
            check_cancel(root, &path, &candidates)?;
            None
        }
        Resolution::As(_) => {
            if before.is_some()
                || !active.is_empty()
                || !candidates.is_empty()
                || v.state
                    .holds
                    .get(&f)
                    .is_none_or(|why| why != "path_occupied")
            {
                return Err(Error::Conflict);
            }
            if current.is_some()
                || v.state.binding_by_path(&path).is_some()
                || v.state
                    .sync
                    .awaiting
                    .values()
                    .any(|h| same_path(&h.path, &path))
                || v.state.versions.iter().any(|e| {
                    same_path(&e.h.path, &path) && v.state.heads(&e.h.file).contains(&e.h.id)
                })
            {
                return Err(Error::Exists);
            }
            let source = v.visible_header(&v.representative(&heads)?)?;
            if source.change == Change::Deleted || scan::format(&source.path) != scan::format(&path)
            {
                return Err(Error::Invalid);
            }
            let b = v.bytes(source)?;
            if scan::detect(&path, &b).is_some() {
                return Err(Error::Withheld);
            }
            Some(b)
        }
        Resolution::Same | Resolution::Separate => {
            let Some(last) = candidates.last() else {
                return Err(Error::NotFound);
            };
            let Some(s) = &current else {
                return Err(Error::Stale);
            };
            if let Some(old) = &before
                && !same_path(&old.path, &path)
            {
                require_absent(root, &old.path)?;
            }
            if v.state
                .binding_by_path(&path)
                .is_some_and(|(id, _)| id != f)
                || !matches_current(last, &path, s)
                || !active.is_empty()
            {
                return Err(Error::Stale);
            }
            for item in &candidates {
                if item.private || !v.state.in_scope(&item.path) {
                    protected.entry(item.digest.clone()).or_default().private = true;
                }
            }
            private |= protected.get(&last.digest).is_some_and(|p| p.private);
            None
        }
        Resolution::Delete => {
            if current.is_some()
                || before.is_none()
                || !active.is_empty()
                || !candidates.is_empty()
                || !v.state.missing.contains(&f)
            {
                return Err(Error::Conflict);
            }
            None
        }
        Resolution::KeepLocal => {
            if !candidates.is_empty() || active.iter().any(|w| w.step == Step::Writing) {
                return Err(Error::InDoubt);
            }
            if active.is_empty() && heads.len() < 2 && !v.state.holds.contains_key(&f) {
                return Err(Error::NotFound);
            }
            let s = current.as_ref().ok_or(Error::Stale)?;
            if scan::detect(&path, &s.bytes).is_some() {
                return Err(Error::Withheld);
            }
            if before.is_none() && interrupted.is_none() {
                return Err(Error::Conflict);
            }
            private |= active.iter().any(|w| w.private)
                || before.iter().flat_map(|b| &b.bases).any(|id| {
                    v.state
                        .entry(id)
                        .is_some_and(|e| e.private || !v.state.in_scope(&e.h.path))
                });
            Some(s.bytes.clone())
        }
        Resolution::Merge | Resolution::Use(_) => {
            if v.state.pending(&f) || !candidates.is_empty() {
                return Err(Error::InDoubt);
            }
            if heads.len() < 2 && !v.state.holds.contains_key(&f) {
                return Err(Error::NotFound);
            }
            for h in &heads {
                v.visible_header(h)?;
            }
            if let Some(b) = &before {
                if b.absent {
                    // 削除の確定後に届いた競合は、本人が選んだバージョンだけを新規作成する。
                    if current.is_some() {
                        return Err(Error::Exists);
                    }
                } else {
                    v.check_binding(b)?;
                }
            } else if current.is_some()
                || v.state.holds.get(&f).is_some_and(|h| h == "path_occupied")
            {
                return Err(Error::Exists);
            }
            let bytes = if let Resolution::Use(id) = kind {
                if !heads.iter().any(|head| head == id) {
                    return Err(Error::Stale);
                }
                let chosen = v.visible_header(id)?;
                if chosen.change == Change::Deleted || chosen.path != path {
                    return Err(Error::Conflict);
                }
                v.bytes(chosen)?
            } else {
                let raw = input
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(Error::Invalid)?
                    .as_bytes();
                scan::check_text(&path, raw)?;
                raw.to_vec()
            };
            Some(bytes)
        }
    };
    if let Some(bytes) = &data
        && let Some(prior) = protected.get(&digest(bytes))
    {
        if prior.detection.is_some() {
            return Err(Error::Withheld);
        }
        private |= prior.private;
    }
    if args.preview {
        v.reserve_ticket()?;
        let token = v.preview("resolve", &action)?;
        let ids = heads
            .iter()
            .filter(|h| v.visible_header(h).is_ok())
            .collect::<Vec<_>>();
        let display = (!cancel
            && current.as_ref().is_none_or(|s| {
                scan::detect(&path, &s.bytes).is_none()
                    && !protected
                        .get(&digest(&s.bytes))
                        .is_some_and(|p| p.detection.is_some())
            }))
        .then(|| safe(&path));
        let notice = if cancel && !candidates.is_empty() {
            msg::cancel_candidate()
        } else if private && !cancel {
            msg::private()
        } else {
            ""
        };
        return Ok(success(
            "sync",
            json,
            json!({"confirmation_id":token,"resolution":name,"path":display,"file_id":f,"heads":ids,"candidates":candidates.len(),"writes":active.len(),"private":private}),
            msg::resolution(
                display.as_deref().unwrap_or(&f),
                name,
                ids.len(),
                candidates.len(),
                active.len(),
                notice,
                token,
            ),
        ));
    }
    // 確認から履歴データベースの確定まで、選択した実体を開いたままにする。
    let _pinned = if matches!(
        kind,
        Resolution::Same | Resolution::Separate | Resolution::KeepLocal
    ) {
        Some(pin_current(
            root,
            &path,
            current.as_ref().ok_or(Error::Stale)?,
        )?)
    } else {
        None
    };
    v.confirm(
        "resolve",
        &action,
        args.confirm.as_deref().ok_or(Error::Confirm)?,
    )?;
    let mut result_file = f.clone();
    let result_id = match kind {
        Resolution::Cancel => {
            check_cancel(root, &path, &candidates)?;
            for c in &candidates {
                v.state
                    .withdrawn
                    .insert(fs::file_number(&c.identity).to_owned());
            }
            v.state.candidates.remove(&f);
            for w in active {
                for id in [&w.identity, &w.observed_identity].into_iter().flatten() {
                    v.state.withdrawn.insert(fs::file_number(id).to_owned());
                }
                v.state.writes.get_mut(&w.request).ok_or(Error::Stale)?.step = Step::Cancelled;
            }
            if before.is_some() {
                v.state.missing.insert(f.clone());
            }
            v.save()?;
            return Ok(success(
                "sync",
                json,
                json!({"resolved":true,"cancelled":true,"file_id":f,"deletion_pending":before.is_some()}),
                if !candidates.is_empty() {
                    msg::candidate_cleared().into()
                } else {
                    msg::write_cancelled().into()
                },
            ));
        }
        Resolution::Same | Resolution::Separate => {
            let mut b = before.ok_or(Error::Stale)?;
            if !same_path(&b.path, &path) {
                require_absent(root, &b.path)?;
            }
            if matches!(kind, Resolution::Separate) {
                result_file = id()?;
                v.state.bindings.remove(&f);
                v.state.holds.insert(f.clone(), "path_occupied".into());
                b.bases.clear();
            }
            for item in candidates {
                let bytes = v.raw(&item.id)?;
                let protection = protected.entry(item.digest.clone()).or_default();
                if let Some(entry) =
                    prepare_candidate(&v, &result_file, &mut b, &item, &bytes, protection)?
                {
                    v.state.push(entry)?;
                }
            }
            let key = b.bases[0].clone();
            b.parent_id = current.ok_or(Error::Stale)?.parent_id;
            v.state.candidates.remove(&f);
            v.state.bindings.insert(result_file.clone(), b);
            v.state.missing.remove(&f);
            v.save()?;
            key
        }
        Resolution::Delete => {
            require_absent(root, &path)?;
            if heads.iter().all(|id| {
                v.state
                    .entry(id)
                    .is_some_and(|e| e.h.change == Change::Deleted)
            }) {
                v.state.missing.remove(&f);
                if let Some(b) = v.state.bindings.get_mut(&f) {
                    b.absent = true;
                    b.bases = heads.clone();
                }
                v.state.holds.remove(&f);
                v.save()?;
                heads[0].clone()
            } else {
                let key = id()?;
                let h = Header {
                    id: key.clone(),
                    file: f.clone(),
                    path: path.clone(),
                    at: now(),
                    author: v.state.device.clone(),
                    size: 0,
                    digest: digest(&[]),
                    change: Change::Deleted,
                    parents: direct(&heads),
                };
                v.state.push(Entry {
                    h,
                    detection: None,
                    private: !v.state.in_scope(&path),
                    sent: None,
                    received: None,
                })?;
                let b = v.state.bindings.get_mut(&f).ok_or(Error::Stale)?;
                b.absent = true;
                b.bases = vec![key.clone()];
                v.state.missing.remove(&f);
                v.state.holds.remove(&f);
                v.commit(&[(&key, &[])])?;
                key
            }
        }
        Resolution::As(_) | Resolution::KeepLocal | Resolution::Merge | Resolution::Use(_) => {
            let data = data.ok_or(Error::Invalid)?;
            let key = id()?;
            let h = Header {
                id: key.clone(),
                file: f.clone(),
                path: path.clone(),
                at: now(),
                author: v.state.device.clone(),
                size: data.len(),
                digest: digest(&data),
                change: Change::Merged,
                parents: direct(&heads),
            };
            if matches!(kind, Resolution::KeepLocal) {
                let s = current.ok_or(Error::Stale)?;
                for blocked in active {
                    v.state
                        .writes
                        .get_mut(&blocked.request)
                        .ok_or(Error::Stale)?
                        .step = Step::Cancelled;
                }
                v.state.push(Entry {
                    h,
                    detection: None,
                    private,
                    sent: None,
                    received: None,
                })?;
                v.state.bindings.insert(
                    f.clone(),
                    Binding {
                        path,
                        identity: s.identity,
                        parent_id: s.parent_id,
                        bases: vec![key.clone()],
                        absent: false,
                    },
                );
                v.state.missing.remove(&f);
                v.state.holds.remove(&f);
                v.commit(&[(&key, &data)])?;
            } else {
                let request = format!("resolve:{}", id()?);
                let w = Write {
                    private,
                    generation: v.state.settings.generation,
                    observed_identity: None,
                    h,
                    request: request.clone(),
                    fingerprint: action,
                    step: Step::Prepared,
                    identity: None,
                    before: before.filter(|b| !b.absent),
                    expected_heads: heads,
                    incoming: false,
                    observed: None,
                };
                v.prepare(w, Some(&data))?;
                v.perform(&request)?;
            }
            key
        }
    };
    Ok(success(
        "sync",
        json,
        json!({"resolved":true,"file_id":result_file,"ref":result_id}),
        msg::resolved(result_id),
    ))
}
