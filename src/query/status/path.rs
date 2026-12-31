use super::*;

/// 安定した実体を表す試験用の識別子。論理ファイルID・バージョンIDとは別に入力する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstanceId(pub [u8; 16]);

pub(super) struct Binding {
    instance: InstanceId,
    media_bytes: Option<Vec<u8>>,
}

/// 照合開始時の全候補と、同じパスを照合し終えた時点の観測。
/// 候補が0件・1件なら Option、複数なら代表を選ぶ前のIDを配列などで渡す。
pub struct Observation<'a, Heads = Option<VersionId>> {
    pub expected: Heads,
    pub checked_at: Option<Timestamp>,
    pub disk: DiskState<'a>,
}

pub enum DiskState<'a> {
    /// 読み取り前後で実体と内容の安定を確認した場合だけ渡す。
    Stable {
        instance: InstanceId,
        bytes: &'a [u8],
    },
    /// 存在しないことを確認した。アクセス不能を含めない。
    Absent,
    Unverifiable(CheckFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckFailure {
    Resaving,
    IdentityChanged,
    IdentityUnknown,
    WriteInDoubt,
    AmbiguousPath,
    VersionChanged,
    Unavailable,
    AccessDenied,
    ScanFailed,
    NotDownloaded,
    Pruned,
    NoComparison,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnrecordedReason {
    Created,
    Modified,
    Deleted,
}

pub struct PathCheck<'a> {
    /// 入力パスをそのまま返さず、表示を許可した出典がある場合だけ示す。
    pub path: Option<&'a str>,
    pub checked_at: Option<Timestamp>,
    pub state: PathStatus<'a>,
}

pub enum PathStatus<'a> {
    #[non_exhaustive]
    Matched {
        version: VersionStatus<'a>,
        deleted: bool,
    },
    Unrecorded {
        reason: UnrecordedReason,
        last_recorded: Option<VersionId>,
    },
    Conflict(Conflict),
    Unverifiable {
        reason: CheckFailure,
        last_recorded: Option<VersionId>,
    },
}

impl<'a> PathStatus<'a> {
    pub fn current(&self) -> Option<&VersionStatus<'a>> {
        match self {
            Self::Matched { version, .. } => Some(version),
            Self::Unrecorded { .. } | Self::Conflict(_) | Self::Unverifiable { .. } => None,
        }
    }

    pub fn last_recorded_ref(&self) -> Option<VersionId> {
        match self {
            Self::Matched { version, .. } => Some(version.id),
            Self::Unrecorded { last_recorded, .. } | Self::Unverifiable { last_recorded, .. } => {
                *last_recorded
            }
            Self::Conflict(_) => None,
        }
    }
}

pub(super) fn relative(path: &str) -> Result<String, StatusError> {
    let path = path.replace('\\', "/");
    if path
        .split('/')
        .any(|part| matches!(part, "" | "." | "..") || part.ends_with([' ', '.']))
        || path.contains(':')
        || path.chars().any(char::is_control)
    {
        return Err(StatusError::InvalidArgument);
    }
    Ok(path)
}

impl Reader {
    /// 記録時に追跡できていた実体を登録する。照合時の観測を基準値として流用しない。
    pub fn bind_instance(
        &mut self,
        id: VersionId,
        instance: InstanceId,
    ) -> Result<(), StatusError> {
        self.bind(
            id,
            Binding {
                instance,
                media_bytes: None,
            },
        )
    }

    /// 画像・PDFはLocationだけでは比較できない。試験用の記録済み全バイトを別途受け取る。
    pub fn bind_media(
        &mut self,
        id: VersionId,
        instance: InstanceId,
        bytes: Vec<u8>,
    ) -> Result<(), StatusError> {
        self.bind(
            id,
            Binding {
                instance,
                media_bytes: Some(bytes),
            },
        )
    }

    fn bind(&mut self, id: VersionId, binding: Binding) -> Result<(), StatusError> {
        let record = self.records.get(&id).ok_or(StatusError::RefNotFound)?;
        if self.status.bindings.contains_key(&id)
            || binding.media_bytes.is_some()
                && !matches!(
                    record.body,
                    Body::Image(Location::Local(_)) | Body::Pdf(Location::Local(_))
                )
        {
            return Err(StatusError::InvalidArgument);
        }
        self.status.bindings.insert(id, binding);
        Ok(())
    }

    /// 指定された相対パスだけを照合する。観測した本文や照合結果をReaderには残さない。
    pub fn status_path(
        &self,
        path: &str,
        observation: Observation<'_, impl IntoIterator<Item = VersionId>>,
    ) -> StatusReport<PathCheck<'_>> {
        if self.locked {
            return StatusReport::failure(StatusError::VaultLocked);
        }
        let path = match relative(path) {
            Ok(path) => path,
            Err(error) => return StatusReport::failure(error),
        };
        let checked_at = observation.checked_at;
        let expected = observation.expected.into_iter().collect();
        let state = match self.compare_path(&path, expected, observation.disk) {
            Ok(state) => state,
            Err(error) => return StatusReport::failure(error),
        };
        let error = match &state {
            PathStatus::Unverifiable {
                reason: CheckFailure::AccessDenied,
                ..
            } => Some(StatusError::AccessDenied),
            PathStatus::Unverifiable { .. } => Some(StatusError::IoError),
            PathStatus::Matched { .. }
            | PathStatus::Conflict(_)
            | PathStatus::Unrecorded { .. } => None,
        };
        let safe_path = state
            .last_recorded_ref()
            .and_then(|id| self.read(id).ok())
            .map(|record| record.source.path.as_str());
        StatusReport {
            data: Some(PathCheck {
                path: safe_path,
                checked_at,
                state,
            }),
            coverage: self.coverage(),
            error,
        }
    }

    fn compare_path(
        &self,
        path: &str,
        expected: BTreeSet<VersionId>,
        disk: DiskState<'_>,
    ) -> Result<PathStatus<'_>, StatusError> {
        use PathStatus::*;
        let failure = |reason| Unverifiable {
            reason,
            last_recorded: None,
        };
        if let Some(hold) = self.status.holds.get(path) {
            return Ok(failure(match hold.reason {
                HoldReason::IdentityUnknown => CheckFailure::IdentityUnknown,
                HoldReason::WriteInDoubt => CheckFailure::WriteInDoubt,
            }));
        }
        // 同じパスの別ファイルを取り違えない。競合中の別名の枝もファイル全体で判断する。
        let mut files = self.files.iter().filter(|(_, history)| {
            history
                .heads()
                .iter()
                .any(|id| self.records[id].source.path.replace('\\', "/") == path)
        });
        let Some((&file, history)) = files.next() else {
            return match disk {
                DiskState::Unverifiable(reason) => Ok(failure(reason)),
                _ if !expected.is_empty() => Ok(failure(CheckFailure::VersionChanged)),
                DiskState::Absent => Err(StatusError::PathNotFound),
                DiskState::Stable { .. } => Ok(Unrecorded {
                    reason: UnrecordedReason::Created,
                    last_recorded: None,
                }),
            };
        };
        if files.next().is_some() {
            return Ok(failure(CheckFailure::AmbiguousPath));
        }
        let current = self.current(file);
        if let Some(conflict) = self.conflict(file, &current) {
            return Ok(Conflict(conflict));
        }
        let last_recorded = current.visible.first().copied();
        if let DiskState::Unverifiable(reason) = disk {
            return Ok(Unverifiable {
                reason,
                last_recorded,
            });
        }
        if history.heads() != &expected {
            return Ok(Unverifiable {
                reason: CheckFailure::VersionChanged,
                last_recorded,
            });
        }
        // 非表示の単一候補も端末向け状態確認の対象になるが、周辺参照は公開しない。
        let id = *history.heads().first().expect("パスに一致した候補");
        self.check_version(id, last_recorded, disk)
    }

    fn check_version(
        &self,
        id: VersionId,
        last_recorded: Option<VersionId>,
        disk: DiskState<'_>,
    ) -> Result<PathStatus<'_>, StatusError> {
        use PathStatus::*;
        let fail = |reason| Unverifiable {
            reason,
            last_recorded,
        };
        if self.scan_notice(id) == Some(ScanNotice::Failed) {
            return Ok(fail(CheckFailure::ScanFailed));
        }
        let record = &self.records[&id];
        let deleted = matches!(record.body, Body::Deleted);
        if deleted != (record.change == Change::Deleted) {
            return Ok(fail(CheckFailure::NoComparison));
        }
        match self.compare_disk(id, record, &disk) {
            Err(reason) => Ok(fail(reason)),
            Ok(Comparison::Changed(reason)) => Ok(Unrecorded {
                reason,
                last_recorded: if reason == UnrecordedReason::Created {
                    None
                } else {
                    last_recorded
                },
            }),
            Ok(Comparison::Equal) => Ok(Matched {
                version: self.version_status(id)?,
                deleted,
            }),
        }
    }

    fn compare_disk(
        &self,
        id: VersionId,
        record: &Record,
        disk: &DiskState<'_>,
    ) -> Result<Comparison, CheckFailure> {
        use Comparison::*;
        use UnrecordedReason::*;
        let binding = self.status.bindings.get(&id);
        let original = match &record.body {
            Body::Deleted => {
                return match disk {
                    DiskState::Absent => Ok(Equal),
                    DiskState::Stable { .. } => Ok(Changed(Created)),
                    DiskState::Unverifiable(reason) => Err(*reason),
                };
            }
            Body::NotDownloaded
            | Body::Image(Location::NotDownloaded)
            | Body::Pdf(Location::NotDownloaded) => return Err(CheckFailure::NotDownloaded),
            Body::Pruned | Body::Image(Location::Pruned) | Body::Pdf(Location::Pruned) => {
                return Err(CheckFailure::Pruned);
            }
            Body::Unreadable
            | Body::Image(Location::BrokenLink)
            | Body::Pdf(Location::BrokenLink) => return Err(CheckFailure::Unavailable),
            Body::Image(Location::Local(_)) | Body::Pdf(Location::Local(_)) => {
                binding.and_then(|b| b.media_bytes.as_deref())
            }
            Body::Text(text) => Some(text.as_bytes()),
        };
        match disk {
            DiskState::Unverifiable(reason) => Err(*reason),
            // 受信の記録だけでは、このPCで作業ファイルに反映したとは判断できない。
            DiskState::Absent if binding.is_none() && record.source.received_at.is_some() => {
                Err(CheckFailure::IdentityUnknown)
            }
            DiskState::Absent => Ok(Changed(Deleted)),
            DiskState::Stable { instance, bytes } => {
                let binding = binding.ok_or(CheckFailure::IdentityUnknown)?;
                if binding.instance != *instance {
                    return Err(CheckFailure::IdentityChanged);
                }
                let original = original.ok_or(CheckFailure::NoComparison)?;
                Ok(if original == *bytes {
                    Equal
                } else {
                    Changed(Modified)
                })
            }
        }
    }
}

enum Comparison {
    Equal,
    Changed(UnrecordedReason),
}
