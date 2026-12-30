use super::*;

#[derive(Serialize)]
pub(super) struct Summary {
    pub last_sync_success: Option<String>,
    pub sync_stop: Option<Stopped>,
    pub scope: &'static str,
    pub scope_at: Option<String>,
    pub pending: Vec<String>,
    pub held_transfers: Vec<String>,
    pub unconfirmed: Vec<String>,
    pub holds: Vec<Review>,
    pub scans: Vec<Notice>,
    pub scan_failed: bool,
    pub conflicts: Vec<Branches>,
    pub quarantines: Vec<Quarantined>,
    pub recording_failures: Vec<Problem>,
    pub storage: Space,
    pub next_steps: Vec<&'static str>,
}

#[derive(Serialize)]
pub(super) struct Stopped {
    pub reason: &'static str,
    pub at: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Review {
    pub hold_id: String,
    pub reason: &'static str,
    pub since: Option<String>,
    pub next_step: &'static str,
}

#[derive(Serialize)]
pub(super) struct Notice {
    #[serde(rename = "ref")]
    pub id: String,
    #[serde(flatten)]
    pub scan: Scan,
}

#[derive(Serialize)]
pub(super) struct Quarantined {
    pub quarantine_id: String,
    pub at: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Problem {
    pub reason: &'static str,
    pub at: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Space {
    pub local: Bytes,
    pub cloud: Bytes,
}

#[derive(Serialize)]
pub(super) struct Bytes {
    pub used_bytes: Option<u64>,
    pub history_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub reclaimable_bytes: Option<u64>,
}

impl From<Capacity> for Bytes {
    fn from(value: Capacity) -> Self {
        Self {
            used_bytes: value.used_bytes,
            history_bytes: value.history_bytes,
            available_bytes: value.available_bytes,
            reclaimable_bytes: value.reclaimable_bytes,
        }
    }
}

fn step(value: NextStep) -> &'static str {
    match value {
        NextStep::ReviewIdentity => "同名のファイルと置き換え前の記録を確認してください。",
        NextStep::ReviewWrite => "中断した書き込みの前後を確認してください。",
        NextStep::CheckScan => "端末で判定状況と送信保留の理由を確認してください。",
        NextStep::Reauthenticate => "クラウドで再認証してください。",
        NextStep::RetrySync => "現在の同期範囲を確認し、送信を再試行してください。",
        NextStep::RecheckCloud => "クラウドとの照合を再試行してください。",
        NextStep::ResolveConflict => "競合する版の違いを確認してください。",
        NextStep::ReviewQuarantine => "隔離した編集の救出が必要か確認してください。",
        NextStep::RetryRecording => "原本を残し、記録の失敗原因を解消してから再試行してください。",
        NextStep::FreeLocalSpace => "このPCの空き容量を確保してください。",
        NextStep::FreeCloudSpace => "クラウドの空き容量を確保してください。",
    }
}

pub(super) fn summary(value: Overview<'_>) -> Summary {
    let health = value.health;
    let scope = match health.scope {
        SyncScope::All => "all",
        SyncScope::Selected => "selected",
        SyncScope::Excluded => "excluded",
        SyncScope::Unknown => "unknown",
    };
    Summary {
        last_sync_success: value.last_sync_success.map(stamp),
        sync_stop: value.sync_stop.map(|stop| Stopped {
            reason: match stop.reason {
                SyncStopReason::AuthExpired => "auth_expired",
                SyncStopReason::CloudFull => "cloud_full",
            },
            at: stop.at.map(stamp),
        }),
        scope,
        scope_at: health.scope_at.map(stamp),
        pending: labels(&value.pending),
        held_transfers: labels(&value.held_transfers),
        unconfirmed: labels(&value.unconfirmed),
        holds: value
            .holds
            .into_iter()
            .map(|h| Review {
                hold_id: format!("hold-{}", h.id.0),
                reason: match h.reason {
                    HoldReason::IdentityUnknown => "identity_unknown",
                    HoldReason::WriteInDoubt => "write_in_doubt",
                },
                since: h.since.map(stamp),
                next_step: step(h.next_step()),
            })
            .collect(),
        scans: value
            .scans
            .into_iter()
            .map(|(id, s)| Notice {
                id: label(id),
                scan: scan(s),
            })
            .collect(),
        scan_failed: value.scan_failed,
        conflicts: value.conflicts.into_iter().map(branches).collect(),
        quarantines: health
            .quarantines
            .iter()
            .map(|q| Quarantined {
                quarantine_id: format!("quarantine-{}", q.id),
                at: q.at.map(stamp),
            })
            .collect(),
        recording_failures: health
            .recording_failures
            .iter()
            .map(|f| Problem {
                reason: match f.reason {
                    RecordingError::NoSpace => "no_space",
                    RecordingError::ReadFailed => "read_failed",
                    RecordingError::WriteFailed => "write_failed",
                    RecordingError::AccessDenied => "access_denied",
                },
                at: f.at.map(stamp),
            })
            .collect(),
        storage: Space {
            local: health.storage.local.into(),
            cloud: health.storage.cloud.into(),
        },
        next_steps: value.next_steps.into_iter().map(step).collect(),
    }
}
