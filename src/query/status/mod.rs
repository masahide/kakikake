//! 端末で確認できた事実だけを扱う。照合の入力と、表示に渡す状態は別の型にする。
use super::*;

mod overview;
mod path;
mod version;

pub use overview::*;
pub use path::*;
pub use version::*;

#[derive(Default)]
pub(super) struct State {
    bindings: BTreeMap<VersionId, Binding>,
    transfers: BTreeMap<VersionId, Transfer>,
    links: BTreeMap<(VersionId, usize), VersionId>,
    detections: BTreeMap<VersionId, Detection>,
    holds: BTreeMap<String, Hold>,
    conflicts: BTreeMap<FileId, ConflictId>,
    next_conflict: u64,
    health: VaultHealth,
    last_sync_success: Option<Timestamp>,
    sync_stop: Option<SyncStop>,
}

impl State {
    // 候補集合ごとのローカルな照合用ID。ファイルや非表示のバージョンIDを流用しない。
    pub(super) fn record_heads(&mut self, file: FileId, branched: bool) {
        if branched {
            self.next_conflict += 1;
            self.conflicts.insert(file, ConflictId(self.next_conflict));
        } else {
            self.conflicts.remove(&file);
        }
    }

    pub(super) fn forget_content(&mut self, id: VersionId) {
        self.bindings.remove(&id);
        self.links.retain(|&(owner, _), _| owner != id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusError {
    InvalidArgument,
    IoError,
    AccessDenied,
    RefNotFound,
    PathNotFound,
    VaultLocked,
}

/// 照合不能では失敗の理由・時刻を返す。ロックや不正な要求では結果ごと返さない。
pub struct StatusReport<T> {
    pub data: Option<T>,
    pub coverage: Coverage,
    pub error: Option<StatusError>,
}

impl<T> StatusReport<T> {
    pub fn exit_code(&self) -> u8 {
        match self.error {
            None => 0,
            Some(StatusError::IoError) => 1,
            Some(StatusError::InvalidArgument) => 2,
            Some(StatusError::RefNotFound | StatusError::PathNotFound) => 3,
            Some(StatusError::AccessDenied | StatusError::VaultLocked) => 4,
        }
    }

    fn failure(error: StatusError) -> Self {
        Self {
            data: None,
            coverage: Coverage::default(),
            error: Some(error),
        }
    }
}

impl Reader {
    /// 関連付け済みなら、そのバージョンを開けた場合だけ現在の取得先を返す。
    /// 参照先の整理・非表示後に添付欄に残る以前のパスを使わない。
    pub(super) fn visible_attachments<'a>(
        &'a self,
        owner: VersionId,
        record: &'a Record,
    ) -> impl Iterator<Item = (ShownAttachment<'a>, Option<VersionId>)> + 'a {
        record
            .attachments
            .iter()
            .enumerate()
            .filter_map(move |(index, link)| {
                let target = self.status.links.get(&(owner, index)).copied();
                let location = match target {
                    None => &link.location,
                    Some(id) => match &self.read(id).ok()?.body {
                        Body::Image(location) | Body::Pdf(location) => location,
                        _ => return None,
                    },
                };
                Some((
                    ShownAttachment {
                        name: &link.name,
                        location,
                    },
                    target,
                ))
            })
    }

    fn status_result<T>(&self, data: T) -> StatusReport<T> {
        StatusReport {
            data: Some(data),
            coverage: self.coverage(),
            error: None,
        }
    }

    fn conflict(&self, file: FileId, current: &Current) -> Option<Conflict> {
        current.conflicted.then(|| Conflict {
            id: self.status.conflicts[&file],
            current_refs: current.visible.clone(),
        })
    }
}
