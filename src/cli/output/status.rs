//! status 専用の出力。本文や未検証のパスを含む入力は受け取らない。
use super::{Failure, Output, Scope, failure_info, json_reply, label, labels, stamp};
use kakikake::query::*;
use serde::Serialize;

mod overview;
mod text;

#[derive(Serialize)]
struct Reply<T> {
    schema_version: u8,
    command: &'static str,
    demo: bool,
    coverage: Scope,
    #[serde(flatten)]
    data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
}

fn failure(error: StatusError) -> Failure {
    match error {
        StatusError::InvalidArgument => failure_info(QueryError::InvalidArgument),
        StatusError::RefNotFound => failure_info(QueryError::RefNotFound),
        StatusError::VaultLocked => failure_info(QueryError::VaultLocked),
        StatusError::IoError => Failure {
            code: "io_error",
            message: "このPCで状態を確認できませんでした。",
        },
        StatusError::AccessDenied => Failure {
            code: "access_denied",
            message: "このPCで読み取る権限を確認してください。",
        },
        StatusError::PathNotFound => Failure {
            code: "path_not_found",
            message: "このPCに指定のファイルも対応する記録も見つかりません。",
        },
    }
}

fn render<T, U: Serialize>(
    report: StatusReport<T>,
    json: bool,
    convert: impl FnOnce(T) -> U,
    write: fn(&mut String, &U),
) -> Output {
    let code = report.exit_code();
    let reply = Reply {
        schema_version: 1,
        command: "status",
        demo: true,
        coverage: Scope::from(&report.coverage),
        data: report.data.map(convert),
        error: report.error.map(failure),
    };
    if json {
        json_reply(&reply, code)
    } else {
        text::render(reply, code, write)
    }
}

pub(in crate::cli) fn overview(report: StatusReport<Overview<'_>>, json: bool) -> Output {
    render(report, json, overview::summary, text::summary)
}

pub(in crate::cli) fn version(report: StatusReport<VersionStatus<'_>>, json: bool) -> Output {
    render(report, json, |v| details(&v), text::details)
}

pub(in crate::cli) fn path(report: StatusReport<PathCheck<'_>>, json: bool) -> Output {
    render(report, json, checked, text::details)
}

#[derive(Default, Serialize)]
struct Details<'a> {
    path: Option<&'a str>,
    #[serde(rename = "ref")]
    id: Option<String>,
    local: Option<Local<'a>>,
    cloud: Option<Timed>,
    peers: Option<Vec<Destination<'a>>>,
    attachments: Option<Vec<Linked<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scan: Option<Scan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    working_copy: Option<WorkingCopy>,
}

#[derive(Serialize)]
struct Linked<'a> {
    #[serde(rename = "ref")]
    id: String,
    name: &'a str,
    local: Local<'a>,
    cloud: Timed,
    peers: Vec<Destination<'a>>,
}

#[derive(Serialize)]
struct Local<'a> {
    device: Option<&'a str>,
    #[serde(flatten)]
    status: Timed,
}

#[derive(Serialize)]
struct Destination<'a> {
    device: &'a str,
    scope: &'static str,
    scope_at: Option<String>,
    #[serde(flatten)]
    status: Timed,
}

#[derive(Serialize)]
struct Timed {
    state: &'static str,
    at: Option<String>,
}

#[derive(Serialize)]
struct Scan {
    state: &'static str,
    kind: Option<&'static str>,
    line: Option<usize>,
}

#[derive(Serialize)]
struct WorkingCopy {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    checked_at: Option<String>,
    last_recorded_ref: Option<String>,
    #[serde(flatten)]
    conflict: Option<Branches>,
}

#[derive(Serialize)]
struct Branches {
    conflict_id: String,
    current_refs: Vec<String>,
}

fn branches(conflict: Conflict) -> Branches {
    Branches {
        conflict_id: format!("conflict-{}", conflict.id.0),
        current_refs: labels(&conflict.current_refs),
    }
}

fn scan(notice: ScanNotice) -> Scan {
    let (state, detection) = match notice {
        ScanNotice::Held(detection) => ("held", detection),
        ScanNotice::Pending => ("pending", None),
        ScanNotice::Failed => ("failed", None),
    };
    Scan {
        state,
        kind: detection.map(|d| match d.kind {
            DetectionKind::Credential => "credential",
            DetectionKind::PersonalInformation => "personal_information",
            DetectionKind::Other => "other",
        }),
        line: detection.and_then(|d| d.line).map(|line| line.get()),
    }
}

fn local<'a>(value: &LocalStatus<'a>) -> Local<'a> {
    let state = match value.state {
        LocalState::Saved => "saved",
        LocalState::NotDownloaded => "not_downloaded",
        LocalState::Pruned => "history_pruned",
        LocalState::BrokenLink => "broken_link",
    };
    Local {
        device: value.device,
        status: Timed {
            state,
            at: value.at.map(stamp),
        },
    }
}

fn cloud(value: Cloud) -> Timed {
    let (state, at) = match value {
        Cloud::Sent(t) => ("sent", t),
        Cloud::Held(t) => ("held", t),
        Cloud::Excluded(t) => ("excluded", t),
        Cloud::Pending(t) => ("pending", t),
        Cloud::Unconfirmed => ("unconfirmed", None),
    };
    Timed {
        state,
        at: at.map(stamp),
    }
}

fn peers(values: &[Peer]) -> Vec<Destination<'_>> {
    values
        .iter()
        .map(|p| {
            let scope = match p.scope {
                PeerScope::Unknown => "unknown",
                PeerScope::Included => "included",
                PeerScope::Excluded => "excluded",
            };
            let (state, at) = match p.receipt {
                Receipt::Received(t) => ("received", t),
                Receipt::Unconfirmed => ("unconfirmed", None),
            };
            Destination {
                device: &p.device,
                scope,
                scope_at: p.scope_at.map(stamp),
                status: Timed {
                    state,
                    at: at.map(stamp),
                },
            }
        })
        .collect()
}

fn details<'a>(v: &VersionStatus<'a>) -> Details<'a> {
    Details {
        path: v.path,
        id: Some(label(v.id)),
        local: Some(local(&v.local)),
        cloud: Some(cloud(v.cloud)),
        peers: Some(peers(v.peers)),
        scan: v.scan.map(scan),
        attachments: Some(
            v.attachments
                .iter()
                .map(|a| Linked {
                    id: label(a.id),
                    name: a.name,
                    local: local(&a.local),
                    cloud: cloud(a.cloud),
                    peers: peers(a.peers),
                })
                .collect(),
        ),
        working_copy: None,
    }
}

fn checked(check: PathCheck<'_>) -> Details<'_> {
    // current() が None なら、履歴の送信実績を含む5項目はまとめて null になる。
    let mut out = check.state.current().map(details).unwrap_or_default();
    out.path = check.path;
    let last_recorded_ref = check.state.last_recorded_ref().map(label);
    let (state, reason, conflict) = match check.state {
        PathStatus::Matched { deleted, .. } => ("matched", deleted.then_some("deleted"), None),
        PathStatus::Unrecorded { reason, .. } => (
            "unrecorded",
            Some(match reason {
                UnrecordedReason::Created => "created",
                UnrecordedReason::Modified => "modified",
                UnrecordedReason::Deleted => "deleted",
            }),
            None,
        ),
        PathStatus::Conflict(c) => ("conflict", None, Some(branches(c))),
        PathStatus::Unverifiable { reason, .. } => {
            ("unverifiable", Some(check_failure(reason)), None)
        }
    };
    out.working_copy = Some(WorkingCopy {
        state,
        reason,
        checked_at: check.checked_at.map(stamp),
        last_recorded_ref,
        conflict,
    });
    out
}

fn check_failure(reason: CheckFailure) -> &'static str {
    match reason {
        CheckFailure::Resaving => "resaving",
        CheckFailure::IdentityChanged => "identity_changed",
        CheckFailure::IdentityUnknown => "identity_unknown",
        CheckFailure::WriteInDoubt => "write_in_doubt",
        CheckFailure::AmbiguousPath => "ambiguous_path",
        CheckFailure::VersionChanged => "version_changed",
        CheckFailure::Unavailable => "unavailable",
        CheckFailure::AccessDenied => "access_denied",
        CheckFailure::ScanFailed => "scan_failed",
        CheckFailure::NotDownloaded => "not_downloaded",
        CheckFailure::Pruned => "history_pruned",
        CheckFailure::NoComparison => "no_comparison",
    }
}
