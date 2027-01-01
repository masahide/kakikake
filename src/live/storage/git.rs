//! 暗号文だけを専用の bare リポジトリに保持する。作業ツリー、インデックスは使わない。

use super::{Fault, Head, Objects};
use repo::{Remote, Repo};
use std::collections::BTreeMap;
use std::path::Path;
use tree::{Snapshot, oid, single_oid, text, valid_name};

mod batch;
mod process;
mod repo;
mod tree;

#[cfg(test)]
mod tests;

pub(in crate::cli::live) const BRANCH: &str = "refs/heads/kakikake-v1";
const VERIFIED: &str = "refs/kakikake/verified";
const ZERO: &str = "0000000000000000000000000000000000000000";
const MAX_BODY: usize = 24 * 1024 * 1024;
const MAX_HEAD: usize = 32 * 1024 * 1024;
const MAX_PUSH: usize = 2_000_000_000;

pub fn validate(remote: &str) -> Result<(), Fault> {
    Remote::parse(remote).map(|_| ())
}

enum View {
    Unread,
    Empty,
    Fetched(Snapshot),
    Verified(Snapshot),
}

pub struct Git {
    repo: Repo,
    pinned: Option<String>,
    view: View,
    staged: BTreeMap<String, (String, usize)>,
}

impl Git {
    pub fn open(cache: &Path, remote: &str) -> Result<Self, Fault> {
        Self::connect(cache, Remote::parse(remote)?)
    }

    fn connect(cache: &Path, remote: Remote) -> Result<Self, Fault> {
        let repo = Repo::open(cache, remote)?;
        let pinned = repo
            .optional(&["rev-parse", "--verify", "--quiet", VERIFIED], 1)?
            .as_deref()
            .map(single_oid)
            .transpose()?;
        Ok(Self {
            repo,
            pinned,
            view: View::Unread,
            staged: BTreeMap::new(),
        })
    }

    fn tip(&self) -> Result<Option<String>, Fault> {
        let Some(raw) = self.repo.branch()? else {
            return Ok(None);
        };
        let (id, name) = text(&raw)?
            .trim_ascii_end()
            .split_once('\t')
            .ok_or(Fault::Corrupt)?;
        if name != self.repo.remote.branch() {
            return Err(Fault::Corrupt);
        }
        oid(id).map(Some)
    }

    fn pin(&mut self, revision: &str) -> Result<(), Fault> {
        if self.pinned.as_deref() != Some(revision) {
            self.repo.git(
                &[
                    "update-ref",
                    "--no-deref",
                    VERIFIED,
                    revision,
                    self.pinned.as_deref().unwrap_or(ZERO),
                ],
                &[],
                1024,
            )?;
            self.pinned = Some(revision.to_owned());
        }
        Ok(())
    }

    pub fn head(&mut self) -> Result<Option<Head>, Fault> {
        self.view = View::Unread;
        self.staged.clear();
        let Some(tip) = self.tip()? else {
            if self.pinned.is_some() {
                return Err(Fault::Missing);
            }
            self.view = View::Empty;
            return Ok(None);
        };
        if self.pinned.as_ref() != Some(&tip) {
            let fetch = self.repo.git(
                &[
                    "fetch",
                    "--depth=1",
                    "--no-tags",
                    "--no-recurse-submodules",
                    "--no-auto-maintenance",
                    "--",
                    &self.repo.remote.url,
                    self.repo.remote.branch(),
                ],
                &[],
                4096,
            );
            if let Err(error) = fetch {
                return Err(if self.tip()?.as_ref() != Some(&tip) {
                    Fault::Stale
                } else {
                    error
                });
            }
            let raw = self
                .repo
                .git(&["rev-parse", "--verify", "FETCH_HEAD^{commit}"], &[], 64)?;
            if single_oid(&raw)? != tip {
                return Err(Fault::Stale);
            }
        }
        let snapshot = self.repo.snapshot(tip.clone())?;
        let data = self
            .repo
            .git(&["cat-file", "blob", &snapshot.head], &[], MAX_HEAD)?;
        self.view = View::Fetched(snapshot);
        Ok(Some(Head {
            revision: tip,
            data,
        }))
    }

    /// 復号した一覧の親との照合用。浅い取得でも親の ID はコミットに記録される。
    pub fn parent(&self) -> Option<&str> {
        match &self.view {
            View::Fetched(s) | View::Verified(s) => s.parent.as_deref(),
            _ => None,
        }
    }

    /// 同期側が一覧を認証し、通番と既知の履歴を照合し終えてから呼ぶ。
    pub fn verify(&mut self, revision: &str, objects: &Objects) -> Result<(), Fault> {
        let snapshot = match std::mem::replace(&mut self.view, View::Unread) {
            View::Fetched(s) | View::Verified(s) => s,
            _ => return Err(Fault::Stale),
        };
        if snapshot.revision != revision {
            return Err(Fault::Stale);
        }
        if snapshot.objects != *objects {
            return Err(Fault::Corrupt);
        }
        self.pin(revision)?;
        self.view = View::Verified(snapshot);
        Ok(())
    }

    fn check_read(&self, name: &str, oid: &str) -> Result<(), Fault> {
        let View::Verified(s) = &self.view else {
            return Err(Fault::Corrupt);
        };
        if s.objects.get(name).map(String::as_str) != Some(oid) {
            return Err(Fault::Corrupt);
        }
        Ok(())
    }

    pub fn read(&mut self, name: &str, oid: &str) -> Result<Vec<u8>, Fault> {
        self.check_read(name, oid)?;
        self.repo.git(&["cat-file", "blob", oid], &[], MAX_BODY)
    }

    fn check_put(&self, name: &str, bytes: &[u8]) -> Result<Option<&String>, Fault> {
        if !valid_name(name) || bytes.is_empty() {
            return Err(Fault::Invalid);
        }
        if bytes.len() > MAX_BODY {
            return Err(Fault::Quota);
        }
        let previous = match &self.view {
            View::Verified(s) => s.objects.get(name),
            View::Empty => None,
            _ => return Err(Fault::Stale),
        };
        Ok(previous.or_else(|| self.staged.get(name).map(|(id, _)| id)))
    }

    pub fn put(&mut self, name: &str, bytes: &[u8]) -> Result<String, Fault> {
        if let Some(id) = self.check_put(name, bytes)? {
            return if self.repo.git(&["cat-file", "blob", id], &[], MAX_BODY)? == bytes {
                Ok(id.clone())
            } else {
                Err(Fault::Corrupt)
            };
        }
        let value = self.repo.store_blob(bytes)?;
        self.staged
            .insert(name.to_owned(), (value.clone(), bytes.len()));
        Ok(value)
    }

    fn check_plan(
        &self,
        expected: Option<&str>,
        head: &[u8],
        objects: &Objects,
    ) -> Result<(), Fault> {
        let previous = match &self.view {
            View::Empty if expected.is_none() && self.pinned.is_none() => None,
            View::Verified(s) if expected == Some(s.revision.as_str()) => Some(&s.objects),
            _ => return Err(Fault::Stale),
        };
        if head.is_empty() {
            return Err(Fault::Invalid);
        }
        if head.len() > MAX_HEAD {
            return Err(Fault::Quota);
        }
        let mut total = head.len();
        for (name, value) in objects {
            if previous.and_then(|known| known.get(name)) == Some(value) {
                continue;
            }
            // キャッシュの古いオブジェクトを ID 指定だけで再公開させない。
            let (id, len) = self.staged.get(name).ok_or(Fault::Corrupt)?;
            if id != value {
                return Err(Fault::Corrupt);
            }
            total = total.checked_add(*len).ok_or(Fault::Quota)?;
            if total >= MAX_PUSH {
                return Err(Fault::Quota);
            }
        }
        Ok(())
    }

    pub fn publish(
        &mut self,
        expected: Option<&str>,
        head: &[u8],
        objects: &Objects,
    ) -> Result<String, Fault> {
        self.check_plan(expected, head, objects)?;
        let candidate = self.repo.commit(expected, head, objects)?;
        self.view = View::Unread;
        self.staged.clear();
        self.push_candidate(&candidate)?;
        self.pin(&candidate.revision)?;
        let id = candidate.revision.clone();
        self.view = View::Verified(candidate);
        Ok(id)
    }

    fn push_candidate(&self, candidate: &Snapshot) -> Result<(), Fault> {
        // commit で照合した親と送信の条件を必ず一致させる。
        let expected = candidate.parent.as_deref();
        let branch = self.repo.remote.branch();
        let lease = format!(
            "--force-with-lease={branch}:{}",
            expected.unwrap_or_default()
        );
        let target = format!("{}:{branch}", candidate.revision);
        let result = self.repo.git(
            &[
                "push",
                "--porcelain",
                "--no-verify",
                "--no-follow-tags",
                &lease,
                "--",
                &self.repo.remote.url,
                &target,
            ],
            &[],
            8192,
        );
        match result {
            // 競合相手が同一コミットを先に作った場合も Git は「既に同じ」で終了0。
            // 今回の作成・更新は成立していないので、先頭から再照合する。
            Ok(report)
                if report
                    .split(|b| *b == b'\n')
                    .any(|row| row.starts_with(b"=\t")) =>
            {
                Err(Fault::Stale)
            }
            Ok(_) => Ok(()),
            // 応答喪失の可能性もある。明示的な比較ができたときだけ競合と判断する。
            Err(error) => {
                let actual = self.tip()?;
                if actual.as_ref() == Some(&candidate.revision) {
                    Ok(())
                } else if actual.as_deref() != expected {
                    Err(Fault::Stale)
                } else {
                    Err(error)
                }
            }
        }
    }
}
