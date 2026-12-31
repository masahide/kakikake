//! 現在のバージョンの選択を先に済ませ、後から保護・未取得を判定する。
//! 読める古いバージョンが、読めない現在のバージョンの代役になることを防ぐ。
use super::super::{Error, Result, fs, ledger::Vault, model::*, scan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, clap::Args)]
pub struct Include {
    #[arg(long)]
    pub history: bool,
    #[arg(long)]
    pub deleted: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    #[serde(rename = "ref")]
    pub id: String,
    pub path: String,
    pub output: String,
    pub recorded_at: String,
    pub device: String,
    pub size: usize,
    pub sha256: String,
}

impl Item {
    pub fn check(&self, bytes: &[u8]) -> Result<()> {
        if !valid_id(&self.id)
            || !valid_device(&self.device)
            || self.output != fs::relative(&self.output)?
            || self.path != fs::relative(&self.path)?
            || !(self.output == self.path || self.output == archive_name(&self.id, &self.path))
            || !scan::supported(&self.path)
            || self.size > fs::MAX_BYTES
            || self.size != bytes.len()
            || self.sha256 != digest(bytes)
        {
            return Err(Error::Corrupt);
        }
        if scan::detect(&self.path, bytes).is_some() {
            return Err(Error::Withheld);
        }
        Ok(())
    }
}

fn archive_name(id: &str, path: &str) -> String {
    format!(".history/{id}/{path}")
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub include: Include,
    pub items: Vec<Item>,
    pub omissions: BTreeMap<String, usize>,
}

impl Plan {
    pub fn issue(&mut self, code: &str) {
        *self.omissions.entry(code.to_owned()).or_default() += 1;
    }

    pub fn bytes(&self) -> usize {
        self.items.iter().map(|i| i.size).sum()
    }

    pub fn local(v: &Vault, include: Include) -> Result<Self> {
        let s = &v.state;
        let mut plan = Self {
            include,
            ..Default::default()
        };
        let mut files = BTreeMap::<&str, Vec<&Header>>::new();
        for e in &s.versions {
            files.entry(&e.h.file).or_default().push(&e.h);
        }
        for h in s.sync.awaiting.values() {
            files.entry(&h.file).or_default().push(h);
        }
        if s.incomplete {
            plan.issue("incomplete_scan");
        }
        for (file, versions) in files {
            if s.suppressed(file) {
                plan.issue("distribution_stopped");
                continue;
            }
            if s.pending(file)
                || s.candidates.contains_key(file)
                || s.holds.contains_key(file)
                || s.missing.contains(file)
            {
                plan.issue("unresolved");
            }
            plan.select(&versions, &s.devices, |h| {
                if s.sync.pruned.contains(&h.id) {
                    return Some("history_pruned");
                }
                let Some(e) = s.entry(&h.id) else {
                    return Some("not_downloaded");
                };
                if e.detection.is_some() {
                    return Some("content_withheld");
                }
                if e.private || !s.in_scope(&h.path) {
                    return Some("excluded");
                }
                match v.bytes(h) {
                    Ok(bytes) if scan::detect(&h.path, &bytes).is_none() => None,
                    Ok(_) => Some("content_withheld"),
                    Err(_) => Some("unreadable"),
                }
            })?;
        }
        plan.separate_collisions();
        Ok(plan)
    }

    pub fn select(
        &mut self,
        versions: &[&Header],
        devices: &BTreeMap<String, String>,
        mut unavailable: impl FnMut(&Header) -> Option<&'static str>,
    ) -> Result<()> {
        let older = versions
            .iter()
            .flat_map(|h| h.parents.keys())
            .collect::<BTreeSet<_>>();
        let heads = versions
            .iter()
            .copied()
            .filter(|h| !older.contains(&h.id))
            .collect::<Vec<_>>();
        let first = heads.iter().min_by_key(|h| &h.id).ok_or(Error::Corrupt)?;
        let deleted = heads.iter().all(|h| h.change == Change::Deleted);
        if deleted && !self.include.deleted {
            return Ok(());
        }
        let conflict = heads.iter().any(|h| !h.same_result(first));
        if conflict {
            self.issue("conflict");
        }
        let previous = heads
            .iter()
            .filter(|h| h.change == Change::Deleted)
            .flat_map(|h| h.parents.keys())
            .collect::<BTreeSet<_>>();
        for &h in versions {
            let current = !deleted && !conflict && first.id == h.id;
            if h.change == Change::Deleted
                || !(current
                    || self.include.history
                    || (conflict && !older.contains(&h.id))
                    || (self.include.deleted && previous.contains(&h.id)))
            {
                continue;
            }
            if let Some(reason) = unavailable(h) {
                self.issue(reason);
                continue;
            }
            self.items.push(Item {
                id: h.id.clone(),
                path: h.path.clone(),
                output: if current {
                    h.path.clone()
                } else {
                    archive_name(&h.id, &h.path)
                },
                recorded_at: stamp(h.at),
                device: devices
                    .get(&h.author)
                    .filter(|name| valid_device(name))
                    .ok_or(Error::Corrupt)?
                    .clone(),
                size: h.size,
                sha256: h.digest.clone(),
            });
        }
        Ok(())
    }

    // 同名やファイル・フォルダの衝突を片方だけの成功にしない。
    pub fn separate_collisions(&mut self) {
        let mut paths = BTreeMap::new();
        for item in &self.items {
            let mut path = item.output.to_lowercase();
            *paths.entry(path.clone()).or_insert(0usize) += 1;
            while let Some((parent, _)) = path.rsplit_once('/') {
                path = parent.to_owned();
                paths.insert(path.clone(), 2);
            }
        }
        let mut conflicts = 0;
        for item in &mut self.items {
            if paths[&item.output.to_lowercase()] > 1 {
                item.output = archive_name(&item.id, &item.path);
                conflicts += 1;
            }
        }
        if conflicts > 0 {
            self.omissions.insert("path_conflict".into(), conflicts);
        }
    }
}
