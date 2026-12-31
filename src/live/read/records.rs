use super::super::scan::{self, Format};
use super::{Error, Ledger, Result, Snapshot, model, timestamp, version_id};
use kakikake::{
    history::{ParentEdge, Version, VersionId},
    policy::ScanState,
    query::{Body, Change, FileId, Location, Reader, Record, Source},
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use zeroize::Zeroizing;

pub(super) struct View {
    pub reader: Reader,
    pub merged: BTreeSet<VersionId>,
    pub visibility: String,
}

impl View {
    pub fn load(
        v: &Ledger<'_>,
        snapshot: &Snapshot,
        files: Option<&BTreeSet<&str>>,
    ) -> Result<Self> {
        let state = v.state;
        let mut view = Self {
            reader: Reader::default(),
            merged: BTreeSet::new(),
            visibility: String::new(),
        };
        view.reader.set_sync_status(
            snapshot.checked.map(timestamp).transpose()?,
            snapshot.unverified,
        );
        let mut policy = Sha256::new();
        let excluded = |h: &model::Header| {
            state.suppressed(&h.file) || files.is_some_and(|set| !set.contains(h.file.as_str()))
        };
        for entry in &state.versions[..snapshot.count] {
            if excluded(&entry.h) {
                continue;
            }
            let (scan, body) = content(v, entry);
            // Re-evaluate protection on every page. Never use the old position
            // after hidden, unreadable or retired entries have changed.
            policy.update(entry.h.id.as_bytes());
            policy.update([match scan {
                ScanState::Allowed => 0,
                ScanState::Held => 1,
                ScanState::Pending => 2,
                ScanState::Failed => 3,
            }]);
            view.insert(state, &entry.h, entry.received, scan, body)?;
        }
        if snapshot.waiting {
            let blocked = state.blocked_downloads();
            let pending = state.sync.awaiting.values().filter(|h| !excluded(h));
            for header in
                ordered(pending).map_err(|e| if snapshot.pages > 0 { Error::Cursor } else { e })?
            {
                policy.update(header.id.as_bytes());
                // .kakikakeignore can change between pages without changing the database epoch.
                policy.update([if blocked.contains(&header.id) { 5 } else { 4 }]);
                // A header whose bytes have not reached this PC is a real head,
                // even when it prevents a previously readable parent appearing.
                // Excluded headers still supersede their parents. They do not make
                // a local search fail. An explicit show reports not_downloaded.
                let pruned = state.sync.pruned.contains(&header.id);
                // 整理済みの本文は既に配布対象外。検索の除外理由だけを残す。
                let scan = if scan::detect_text(&header.path).is_some()
                    || (!pruned && files.is_none() && blocked.contains(&header.id))
                {
                    ScanState::Held
                } else {
                    ScanState::Allowed
                };
                let body = if pruned {
                    Body::Pruned
                } else {
                    Body::NotDownloaded
                };
                view.insert(state, header, None, scan, body)
                    .map_err(|e| if snapshot.pages > 0 { Error::Cursor } else { e })?;
            }
        }
        view.visibility = format!("{:x}", policy.finalize());
        Ok(view)
    }

    fn insert(
        &mut self,
        state: &model::State,
        h: &model::Header,
        received: Option<i64>,
        policy: ScanState,
        body: Body,
    ) -> Result<()> {
        let id = version_id(&h.id)?;
        let parents = h
            .parents
            .iter()
            .map(|(parent, direct)| {
                let edge = if *direct {
                    ParentEdge::Direct
                } else {
                    ParentEdge::Gap
                };
                Ok((version_id(parent)?, edge))
            })
            .collect::<Result<_>>()?;
        let change = match h.change {
            model::Change::Created => Change::Created,
            model::Change::Modified => Change::Modified,
            model::Change::Appended => Change::Appended,
            model::Change::Deleted => Change::Deleted,
            model::Change::Merged => {
                self.merged.insert(id);
                Change::Modified
            }
        };
        let device = state
            .devices
            .get(&h.author)
            .filter(|name| model::valid_device(name))
            .cloned()
            // 端末名は log --device の絞り込みにも使う。非表示の説明は表示時に補う。
            .unwrap_or_default();
        let source = Source {
            path: h.path.clone(),
            device,
            saved_at: None,
            recorded_at: timestamp(h.at)?,
            received_at: received.map(timestamp).transpose()?,
        };
        self.reader
            .insert(
                Version {
                    id,
                    parents,
                    policy,
                },
                Record {
                    file: FileId(version_id(&h.file)?.0),
                    source,
                    change,
                    body,
                    // The ledger has no verified attachment-version associations.
                    // Do not infer them from a Markdown URL or a matching name.
                    attachments: Vec::new(),
                },
            )
            .map_err(|_| Error::Corrupt)
    }
}

fn detection(value: &model::Detection) -> (ScanState, Body) {
    let policy = match value.category.as_str() {
        "test" | "credential" | "token" | "bearer" | "url" | "private_key" | "vault_key"
        | "binary_marker" => ScanState::Held,
        "pending" => ScanState::Pending,
        _ => ScanState::Failed,
    };
    (policy, Body::Unreadable)
}

fn content(v: &Ledger<'_>, entry: &model::Entry) -> (ScanState, Body) {
    if let Some(held) = &entry.detection {
        return detection(held);
    }
    let h = &entry.h;
    if scan::detect_text(&h.path).is_some() {
        return (ScanState::Held, Body::Unreadable);
    }
    if v.state.sync.pruned.contains(&h.id) {
        return (ScanState::Allowed, Body::Pruned);
    }
    if h.change == model::Change::Deleted {
        return (ScanState::Allowed, Body::Deleted);
    }
    let Ok(bytes) = (v.bytes)(h) else {
        return (ScanState::Failed, Body::Unreadable);
    };
    let mut bytes = Zeroizing::new(bytes);
    if let Some(d) = scan::detect(&h.path, &bytes) {
        return detection(&d);
    }
    let body = match scan::format(&h.path) {
        Some(Format::Text) => match String::from_utf8(std::mem::take(&mut *bytes)) {
            Ok(text) => Body::Text(text),
            Err(_) => return (ScanState::Failed, Body::Unreadable),
        },
        // These are encrypted in the local ledger. There is no independently
        // verified plaintext path to return for this specific version.
        Some(Format::Image) => Body::Image(Location::Local(String::new())),
        Some(Format::Pdf) => Body::Pdf(Location::Local(String::new())),
        None => return (ScanState::Failed, Body::Unreadable),
    };
    (ScanState::Allowed, body)
}

// The announcement map is keyed by random IDs, not arrival or parent order.
// Reader will also verify that parents outside this set belong to this file.
fn ordered<'a>(headers: impl Iterator<Item = &'a model::Header>) -> Result<Vec<&'a model::Header>> {
    let mut pending = BTreeMap::new();
    for h in headers {
        h.validate()?;
        if pending.insert(h.id.as_str(), (h, 0usize)).is_some() {
            return Err(Error::Corrupt);
        }
    }
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut ready = VecDeque::new();
    for (&id, &(h, _)) in &pending {
        for parent in h
            .parents
            .keys()
            .filter(|p| pending.contains_key(p.as_str()))
        {
            children.entry(parent).or_default().push(id);
        }
    }
    for ids in children.values() {
        for id in ids {
            pending.get_mut(id).unwrap().1 += 1;
        }
    }
    for (&id, &(_, remaining)) in &pending {
        if remaining == 0 {
            ready.push_back(id);
        }
    }
    let mut sorted = Vec::with_capacity(pending.len());
    while let Some(id) = ready.pop_front() {
        sorted.push(pending[id].0);
        for child in children.remove(id).unwrap_or_default() {
            let (_, remaining) = pending.get_mut(child).unwrap();
            *remaining -= 1;
            if *remaining == 0 {
                ready.push_back(child);
            }
        }
    }
    if sorted.len() != pending.len() {
        return Err(Error::Corrupt);
    }
    Ok(sorted)
}
