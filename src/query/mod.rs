//! 1つのVaultをメモリ上で読む。返す原文と出典は読み取り時点の借用に限る。
mod cursor;
mod log;
mod search;
mod show;
mod status;
#[cfg(test)]
mod tests;

use crate::history::{History, HistoryError, Version, VersionId};
use crate::policy::{ReadError, ScanState};
use cursor::{Continuation, Cursors};
use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet};

pub use cursor::Cursor;
pub use log::*;
pub use search::*;
pub use show::*;
pub use status::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileId(pub [u8; 16]);

pub struct Source {
    pub path: String,
    pub device: String,
    pub saved_at: Option<Timestamp>,
    pub recorded_at: Timestamp,
    pub received_at: Option<Timestamp>,
}

impl Source {
    /// 保存操作を特定できなければ、元のPCで記録した時刻を使う。
    pub fn time(&self) -> Timestamp {
        self.saved_at.unwrap_or(self.recorded_at)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Appended,
    Modified,
    Deleted,
    Restored,
}

pub enum Location {
    Local(String),
    NotDownloaded,
    Pruned,
    BrokenLink,
}

pub struct Attachment {
    pub name: String,
    pub location: Location,
}

pub enum Body {
    Text(String),
    Image(Location),
    Pdf(Location),
    Deleted,
    NotDownloaded,
    Pruned,
    Unreadable,
}

pub struct Record {
    pub file: FileId,
    pub source: Source,
    pub change: Change,
    pub body: Body,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Pdf,
    Deleted,
}

pub struct Item<'a> {
    pub id: VersionId,
    pub source: &'a Source,
    pub change: Change,
    pub kind: Kind,
    pub current_refs: Vec<VersionId>,
    pub conflicted: bool,
}

impl Item<'_> {
    /// 一致を確認できた並行編集では代表のバージョンだけが現在になる。
    pub fn is_current(&self) -> bool {
        self.current_refs.contains(&self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    ContentWithheld,
    ScanPending,
    HistoryPruned,
    Unreadable,
    NotDownloaded,
    RefNotFound,
    SyncUnverified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issue {
    pub code: Reason,
    /// 名指しされた場合のみ、要求の何番目かを0始まりで示す。非表示のIDは保持しない。
    pub request_index: Option<usize>,
}

#[derive(Clone, Default)]
pub struct Coverage {
    pub last_cloud_check: Option<Timestamp>,
    pub exclusions: BTreeSet<Reason>,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    IoError,
    InvalidArgument,
    InvalidCursor,
    RefNotFound,
    NotDownloaded,
    HistoryPruned,
    VaultLocked,
    ContentWithheld,
    PartialResult,
}

#[derive(Default)]
pub struct Report<T> {
    pub data: T,
    pub coverage: Coverage,
    pub error: Option<QueryError>,
}

impl<T> Report<T> {
    pub fn exit_code(&self) -> u8 {
        use QueryError::*;
        match self.error {
            None => 0,
            Some(IoError) => 1,
            Some(InvalidArgument | InvalidCursor) => 2,
            Some(RefNotFound | NotDownloaded | HistoryPruned) => 3,
            Some(VaultLocked | ContentWithheld) => 4,
            Some(PartialResult) => 8,
        }
    }
}

#[derive(Default)]
pub struct Reader {
    files: BTreeMap<FileId, History>,
    records: BTreeMap<VersionId, Record>,
    status: status::State,
    cursors: Cursors,
    locked: bool,
    last_cloud_check: Option<Timestamp>,
    sync_unverified: bool,
}

#[derive(Clone)]
struct Current {
    visible: Vec<VersionId>,
    conflicted: bool,
    skipped: BTreeSet<Reason>,
}

impl Reader {
    /// 保存時に同一内容の再保存を除いたバージョンを、ファイルごとに親から順に渡す。
    pub fn insert(&mut self, version: Version, record: Record) -> Result<(), HistoryError> {
        let id = version.id;
        if self.records.contains_key(&id) {
            return Err(HistoryError::DuplicateVersion);
        }
        let history = self.files.entry(record.file).or_default();
        history.insert(version)?;
        self.status
            .record_heads(record.file, history.is_conflicted());
        self.records.insert(id, record);
        Ok(())
    }

    pub fn set_policy(&mut self, id: VersionId, policy: ScanState) -> Result<(), ReadError> {
        let file = self.records.get(&id).ok_or(ReadError::UnknownVersion)?.file;
        self.files
            .get_mut(&file)
            .ok_or(ReadError::UnknownVersion)?
            .set_policy(id, policy)?;
        self.cursors.clear();
        Ok(())
    }

    /// 原文の整理後も親子関係とIDの使用履歴は残す。
    pub fn prune(&mut self, id: VersionId) -> Result<(), ReadError> {
        let record = self.records.get_mut(&id).ok_or(ReadError::UnknownVersion)?;
        record.body = Body::Pruned;
        record.attachments.clear();
        self.status.forget_content(id);
        self.cursors.clear();
        Ok(())
    }

    pub fn set_locked(&mut self, locked: bool) {
        if self.locked != locked {
            self.cursors.clear();
            self.locked = locked;
        }
    }

    pub fn set_sync_status(&mut self, last_cloud_check: Option<Timestamp>, unverified: bool) {
        self.last_cloud_check = last_cloud_check;
        self.sync_unverified = unverified;
    }

    fn coverage(&self) -> Coverage {
        let mut coverage = Coverage {
            last_cloud_check: self.last_cloud_check,
            ..Default::default()
        };
        if self.sync_unverified {
            coverage.issue(Reason::SyncUnverified, None);
        }
        coverage
    }

    /// 一覧・集計・関連ID・差分のいずれも同じ経路で開く。
    fn read(&self, id: VersionId) -> Result<&Record, Reason> {
        self.read_in_scope(id, None, None)?
            .ok_or(Reason::RefNotFound)
    }

    /// 許可済みの出典で対象外と確定できたときだけ、本文の状態を問わず None を返す。
    fn read_in_scope(
        &self,
        id: VersionId,
        path: Option<&str>,
        device: Option<&str>,
    ) -> Result<Option<&Record>, Reason> {
        let record = self.records.get(&id).ok_or(Reason::RefNotFound)?;
        self.files[&record.file]
            .check_read(id)
            .map_err(|error| match error {
                ReadError::UnknownVersion => Reason::RefNotFound,
                ReadError::Held => Reason::ContentWithheld,
                ReadError::Pending => Reason::ScanPending,
                ReadError::Failed => Reason::Unreadable,
            })?;
        if device.is_some_and(|d| d != record.source.device)
            || path.is_some_and(|p| !under(&record.source.path, p))
        {
            return Ok(None);
        }
        match record.body {
            Body::NotDownloaded => Err(Reason::NotDownloaded),
            Body::Pruned => Err(Reason::HistoryPruned),
            Body::Unreadable => Err(Reason::Unreadable),
            Body::Text(_) | Body::Image(_) | Body::Pdf(_) | Body::Deleted => Ok(Some(record)),
        }
    }

    fn current(&self, file: FileId) -> Current {
        let history = &self.files[&file];
        let mut visible = Vec::new();
        let mut skipped = BTreeSet::new();
        let mut first = None;
        let mut identical = true;
        for &id in history.heads() {
            match self.read(id) {
                Ok(record) => {
                    visible.push(id);
                    if let Some(base) = first {
                        identical = identical && record.same_text_result(base);
                    } else {
                        first = Some(record);
                    }
                }
                Err(reason) => {
                    skipped.insert(reason);
                }
            }
        }
        // heads はIDのバイト順。未確認の候補が一つでもあれば、見える分もまとめない。
        let conflicted = history.is_conflicted() && (!skipped.is_empty() || !identical);
        if !conflicted {
            visible.truncate(1);
        }
        Current {
            visible,
            conflicted,
            skipped,
        }
    }
}

impl Record {
    fn same_text_result(&self, other: &Self) -> bool {
        let (Body::Text(left), Body::Text(right)) = (&self.body, &other.body) else {
            return false;
        };
        self.change != Change::Deleted
            && other.change != Change::Deleted
            && self.attachments.is_empty()
            && other.attachments.is_empty()
            && self.source.path == other.source.path
            && left.as_bytes() == right.as_bytes()
    }

    fn item(&self, id: VersionId, current: Current) -> Item<'_> {
        let kind = match self.body {
            Body::Text(_) => Kind::Text,
            Body::Image(_) => Kind::Image,
            Body::Pdf(_) => Kind::Pdf,
            Body::Deleted => Kind::Deleted,
            Body::NotDownloaded | Body::Pruned | Body::Unreadable => {
                unreachable!("unreadable record")
            }
        };
        Item {
            id,
            source: &self.source,
            change: self.change,
            kind,
            current_refs: current.visible,
            conflicted: current.conflicted,
        }
    }
}

fn under(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches(['/', '\\']).replace('\\', "/");
    path.replace('\\', "/")
        .strip_prefix(&folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

impl Coverage {
    fn partial_error(&self) -> Option<QueryError> {
        self.issues
            .iter()
            .any(|i| i.code != Reason::SyncUnverified)
            .then_some(QueryError::PartialResult)
    }

    fn issue(&mut self, code: Reason, request_index: Option<usize>) {
        let issue = Issue {
            code,
            request_index,
        };
        if request_index.is_some() || !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }

    fn skip(&mut self, reason: Reason) {
        match reason {
            Reason::ScanPending | Reason::ContentWithheld | Reason::HistoryPruned => {
                self.exclusions.insert(reason);
            }
            _ => self.issue(reason, None),
        }
    }
}

impl Reason {
    fn error(self) -> QueryError {
        match self {
            Self::ContentWithheld | Self::ScanPending => QueryError::ContentWithheld,
            Self::HistoryPruned => QueryError::HistoryPruned,
            Self::NotDownloaded => QueryError::NotDownloaded,
            Self::RefNotFound => QueryError::RefNotFound,
            Self::Unreadable => QueryError::IoError,
            Self::SyncUnverified => unreachable!("advisory only"),
        }
    }
}

impl<T: Default> Report<T> {
    fn failure(error: QueryError) -> Self {
        Self {
            error: Some(error),
            ..Self::default()
        }
    }
}
