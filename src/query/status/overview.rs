use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConflictId(pub u64);

#[derive(Debug, PartialEq, Eq)]
pub struct Conflict {
    pub id: ConflictId,
    pub current_refs: Vec<VersionId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldReason {
    IdentityUnknown,
    WriteInDoubt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub id: HoldId,
    pub reason: HoldReason,
    pub since: Option<Timestamp>,
}

impl Hold {
    pub fn next_step(&self) -> NextStep {
        match self.reason {
            HoldReason::IdentityUnknown => NextStep::ReviewIdentity,
            HoldReason::WriteInDoubt => NextStep::ReviewWrite,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectionKind {
    Credential,
    PersonalInformation,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detection {
    pub kind: DetectionKind,
    pub line: Option<std::num::NonZeroUsize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanNotice {
    Pending,
    Held(Option<Detection>),
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    pub local: Capacity,
    pub cloud: Capacity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capacity {
    pub used_bytes: Option<u64>,
    pub history_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub reclaimable_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncScope {
    #[default]
    Unknown,
    All,
    Selected,
    Excluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextStep {
    ReviewIdentity,
    ReviewWrite,
    CheckScan,
    RetrySync,
    RecheckCloud,
    ResolveConflict,
    ReviewQuarantine,
    RetryRecording,
    FreeLocalSpace,
    FreeCloudSpace,
    Reauthenticate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStopReason {
    AuthExpired,
    CloudFull,
}

/// 現在把握している停止理由。停止時刻が分からない場合も理由は保持する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncStop {
    pub reason: SyncStopReason,
    pub at: Option<Timestamp>,
}

#[derive(Default)]
pub struct VaultHealth {
    pub device: Option<String>,
    pub scope: SyncScope,
    pub scope_at: Option<Timestamp>,
    pub storage: Storage,
    pub quarantines: Vec<Quarantine>,
    pub recording_failures: Vec<RecordingFailure>,
}

pub struct Quarantine {
    pub id: u64,
    pub at: Option<Timestamp>,
}

pub struct RecordingFailure {
    pub at: Option<Timestamp>,
    pub reason: RecordingError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingError {
    ReadFailed,
    WriteFailed,
    NoSpace,
    AccessDenied,
}

pub struct Overview<'a> {
    pub health: &'a VaultHealth,
    pub last_sync_success: Option<Timestamp>,
    pub sync_stop: Option<SyncStop>,
    pub pending: Vec<VersionId>,
    pub held_transfers: Vec<VersionId>,
    pub unconfirmed: Vec<VersionId>,
    pub holds: Vec<Hold>,
    pub scans: Vec<(VersionId, ScanNotice)>,
    pub scan_failed: bool,
    pub conflicts: Vec<Conflict>,
    pub next_steps: Vec<NextStep>,
}

impl Reader {
    /// 同期処理全体の成功時刻。クラウド照合や個々の送受信とは別に記録する。
    pub fn set_last_sync_success(&mut self, at: Option<Timestamp>) {
        self.status.last_sync_success = at;
    }

    /// None は停止理由が把握されていないことを示す。成功時刻は更新しない。
    pub fn set_sync_stop(&mut self, stop: Option<SyncStop>) {
        self.status.sync_stop = stop;
    }

    pub fn set_health(&mut self, health: VaultHealth) {
        self.status.health = health;
    }

    pub fn set_hold(&mut self, path: &str, hold: Option<Hold>) -> Result<(), StatusError> {
        let path = relative(path)?;
        if let Some(hold) = hold {
            self.status.holds.insert(path, hold);
        } else {
            self.status.holds.remove(&path);
        }
        Ok(())
    }

    /// 検出値やファイル名を含めず、端末の通知に必要な種類と行だけを受け取る。
    pub fn set_detection(
        &mut self,
        id: VersionId,
        detection: Detection,
    ) -> Result<(), StatusError> {
        if !self.records.contains_key(&id) {
            return Err(StatusError::RefNotFound);
        }
        if !matches!(self.scan_notice(id), Some(ScanNotice::Held(_))) {
            return Err(StatusError::InvalidArgument);
        }
        self.status.detections.insert(id, detection);
        Ok(())
    }

    /// 一覧は保存済みの状態だけを使う。作業中のファイルの照合は行わない。
    pub fn status(&self) -> StatusReport<Overview<'_>> {
        if self.locked {
            return StatusReport::failure(StatusError::VaultLocked);
        }
        let mut overview = Overview {
            health: &self.status.health,
            last_sync_success: self.status.last_sync_success,
            sync_stop: self.status.sync_stop,
            pending: vec![],
            held_transfers: vec![],
            unconfirmed: vec![],
            holds: self.status.holds.values().copied().collect(),
            scans: vec![],
            scan_failed: false,
            conflicts: vec![],
            next_steps: vec![],
        };
        for &file in self.status.conflicts.keys() {
            if let Some(conflict) = self.conflict(file, &self.current(file)) {
                overview.conflicts.push(conflict);
            }
        }
        for &id in self.records.keys() {
            if let Some(notice) = self.scan_notice(id) {
                if notice == ScanNotice::Failed {
                    overview.scan_failed = true;
                } else {
                    overview.scans.push((id, notice));
                }
                continue;
            }
            if self.read(id).is_err() {
                continue;
            }
            if let Some(transfer) = self.status.transfers.get(&id) {
                match transfer.cloud {
                    Cloud::Pending(_) => overview.pending.push(id),
                    Cloud::Held(_) => overview.held_transfers.push(id),
                    Cloud::Unconfirmed => overview.unconfirmed.push(id),
                    Cloud::Sent(_) | Cloud::Excluded(_) => {}
                }
            }
        }
        overview.next_steps = overview.actions(self.sync_unverified);
        self.status_result(overview)
    }
}

impl Overview<'_> {
    fn actions(&self, unverified: bool) -> Vec<NextStep> {
        let mut steps = Vec::new();
        let mut add = |step| {
            if !steps.contains(&step) {
                steps.push(step);
            }
        };
        // 停止を解消する手順を先に示し、送信待ちや容量の通知と重複させない。
        if let Some(stop) = self.sync_stop {
            match stop.reason {
                SyncStopReason::AuthExpired => {
                    add(NextStep::Reauthenticate);
                    add(NextStep::RecheckCloud);
                }
                SyncStopReason::CloudFull => {
                    add(NextStep::FreeCloudSpace);
                    add(NextStep::RetrySync);
                }
            }
        }
        for hold in &self.holds {
            add(hold.next_step());
        }
        let storage = self.health.storage;
        for (needed, step) in [
            (
                self.scan_failed || !self.scans.is_empty() || !self.held_transfers.is_empty(),
                NextStep::CheckScan,
            ),
            (!self.pending.is_empty(), NextStep::RetrySync),
            (
                unverified || !self.unconfirmed.is_empty(),
                NextStep::RecheckCloud,
            ),
            (!self.conflicts.is_empty(), NextStep::ResolveConflict),
            (
                !self.health.quarantines.is_empty(),
                NextStep::ReviewQuarantine,
            ),
            (
                !self.health.recording_failures.is_empty(),
                NextStep::RetryRecording,
            ),
            (
                storage.local.available_bytes == Some(0),
                NextStep::FreeLocalSpace,
            ),
            (
                storage.cloud.available_bytes == Some(0),
                NextStep::FreeCloudSpace,
            ),
        ] {
            if needed {
                add(step);
            }
        }
        steps
    }
}
