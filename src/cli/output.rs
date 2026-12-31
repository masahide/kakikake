//! 閲覧判定を通った結果だけを通常表示とJSONで共有する。
use super::Output;
use jiff::{Timestamp, tz::TimeZone};
use kakikake::history::VersionId;
use kakikake::query::{
    Change, Coverage, Item, Kind, Location, LogPage, MatchField, QueryError, Reason, Report,
    SearchPage, ShowItem,
};
use serde::Serialize;
use similar::TextDiff;
use std::collections::BTreeSet;

mod text;

#[derive(Clone, Copy)]
pub(super) struct Display<'a> {
    pub(super) zone: &'a TimeZone,
    pub(super) paused: bool,
    pub(super) merged: &'a BTreeSet<VersionId>,
}

fn label(id: VersionId) -> String {
    format!("{:032x}", u128::from_be_bytes(id.0))
}

fn labels(ids: &[VersionId]) -> Vec<String> {
    ids.iter().copied().map(label).collect()
}

impl Display<'_> {
    fn stamp(self, time: Timestamp) -> String {
        time.to_zoned(self.zone.clone())
            .strftime("%Y-%m-%dT%H:%M:%S%:z")
            .to_string()
    }
}

#[derive(Serialize)]
struct Reply<'a> {
    schema_version: u8,
    command: &'static str,
    demo: bool,
    coverage: Scope,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<Period>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overview: Option<Vec<Hour<'a>>>,
    items: Vec<Row<'a>>,
    next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
    #[serde(skip)]
    exit: u8,
}

#[derive(Serialize)]
struct Failure {
    code: &'static str,
    message: &'static str,
}

#[derive(Serialize)]
struct Scope {
    scope: &'static str,
    last_cloud_check: Option<String>,
    exclusions: Vec<&'static str>,
    issues: Vec<Issue>,
}

#[derive(Serialize)]
struct Issue {
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_index: Option<usize>,
}

#[derive(Serialize)]
struct Period {
    from: String,
    until_exclusive: String,
}

#[derive(Serialize)]
struct Hour<'a> {
    hour: String,
    count: usize,
    samples: Vec<Sample<'a>>,
}

#[derive(Serialize)]
struct Sample<'a> {
    #[serde(rename = "ref")]
    id: String,
    path: &'a str,
}

#[derive(Serialize)]
struct Row<'a> {
    #[serde(rename = "ref")]
    id: String,
    path: &'a str,
    device: &'a str,
    saved_at: Option<String>,
    recorded_at: String,
    received_at: Option<String>,
    time_basis: &'static str,
    change: &'static str,
    kind: &'static str,
    current_refs: Vec<String>,
    conflicted: bool,
    #[serde(flatten)]
    detail: Detail<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Detail<'a> {
    Log {
        excerpt: Option<&'a str>,
        removed: bool,
    },
    Search {
        matches: Vec<Match<'a>>,
        is_current: bool,
        is_deleted: bool,
        #[serde(flatten)]
        history: Option<Group>,
    },
    Show {
        #[serde(skip)]
        is_excerpt: bool,
        start_line: usize,
        next_line: Option<usize>,
        text: Option<&'a str>,
        previous_refs: Vec<String>,
        next_refs: Vec<String>,
        attachments: Vec<Attachment<'a>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        location: Option<Availability<'a>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        compare_ref: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        diff: Option<String>,
    },
}

#[derive(Serialize)]
struct Match<'a> {
    field: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    excerpt: &'a str,
}

#[derive(Serialize)]
struct Group {
    first_ref: String,
    version_count: usize,
}

#[derive(Serialize)]
struct Attachment<'a> {
    name: &'a str,
    #[serde(flatten)]
    location: Availability<'a>,
}

#[derive(Serialize)]
struct Availability<'a> {
    state: &'static str,
    local_path: Option<&'a str>,
}

fn availability(location: &Location) -> Availability<'_> {
    let (state, local_path) = match location {
        // 履歴データベースにある原文と、検証していない作業ファイルの場所を区別する。
        Location::Local(path) if path.is_empty() => ("local", None),
        Location::Local(path) => ("local", Some(path.as_str())),
        Location::NotDownloaded => ("not_downloaded", None),
        Location::Pruned => ("history_pruned", None),
        Location::BrokenLink => ("broken_link", None),
    };
    Availability { state, local_path }
}

fn reason(code: Reason) -> &'static str {
    match code {
        Reason::ContentWithheld => "content_withheld",
        Reason::ScanPending => "scan_pending",
        Reason::HistoryPruned => "history_pruned",
        Reason::Unreadable => "unreadable",
        Reason::NotDownloaded => "not_downloaded",
        Reason::RefNotFound => "ref_not_found",
        Reason::SyncUnverified => "sync_unverified",
    }
}

fn failure_info(error: QueryError) -> Failure {
    let (code, message) = match error {
        QueryError::InvalidArgument => (
            "invalid_argument",
            "引数を確認してください。使い方は kakikake --help で確認できます。",
        ),
        QueryError::InvalidCursor => (
            "invalid_cursor",
            "この条件では続きを開けません。同じ条件で最初から一覧を取得してください。",
        ),
        QueryError::RefNotFound => (
            "ref_not_found",
            "指定したバージョンがこのPCに見つかりません。",
        ),
        QueryError::NotDownloaded => (
            "not_downloaded",
            "指定したバージョンはこのPCにまだダウンロードされていません。",
        ),
        QueryError::HistoryPruned => (
            "history_pruned",
            "指定したバージョンの内容は履歴の整理で削除されました。",
        ),
        QueryError::ContentWithheld => (
            "content_withheld",
            "指定したバージョンの内容を表示できません。",
        ),
        QueryError::VaultLocked => ("vault_locked", "Vaultはロック中です。"),
        QueryError::PartialResult => ("partial_result", "指定した範囲の一部だけを確認できました。"),
        QueryError::IoError => ("io_error", "読み取りに失敗しました。"),
    };
    Failure { code, message }
}

impl Scope {
    fn new(coverage: &Coverage, mode: Display<'_>) -> Self {
        let Coverage {
            last_cloud_check,
            exclusions,
            issues,
        } = coverage;
        Self {
            scope: "local_vault",
            last_cloud_check: last_cloud_check.map(|t| mode.stamp(t)),
            exclusions: exclusions.iter().copied().map(reason).collect(),
            issues: issues
                .iter()
                .map(|issue| Issue {
                    code: reason(issue.code),
                    request_index: issue.request_index,
                })
                .chain(mode.paused.then_some(Issue {
                    code: "sync_paused",
                    request_index: None,
                }))
                .collect(),
        }
    }
}

fn json_reply(reply: &impl Serialize, code: u8) -> Output {
    let mut stdout = serde_json::to_string(reply).expect("応答のJSON変換に失敗しました");
    stdout.push('\n');
    Output {
        stdout,
        stderr: String::new(),
        code,
    }
}

impl Reply<'_> {
    fn new<T>(command: &'static str, mode: Display<'_>, report: &Report<T>) -> Self {
        Self {
            schema_version: 1,
            command,
            demo: false,
            exit: report.exit_code(),
            coverage: Scope::new(&report.coverage, mode),
            range: None,
            overview: None,
            items: Vec::new(),
            next_cursor: None,
            error: report.error.map(failure_info),
        }
    }

    fn render(self, json: bool) -> Output {
        if json {
            json_reply(&self, self.exit)
        } else {
            text::render(&self)
        }
    }
}

fn row<'a>(mode: Display<'_>, item: &Item<'a>, detail: Detail<'a>) -> Row<'a> {
    let source = item.source;
    Row {
        id: label(item.id),
        path: &source.path,
        device: &source.device,
        saved_at: source.saved_at.map(|t| mode.stamp(t)),
        recorded_at: mode.stamp(source.recorded_at),
        received_at: source.received_at.map(|t| mode.stamp(t)),
        time_basis: if source.saved_at.is_some() {
            "saved_at"
        } else {
            "recorded_at"
        },
        change: match item.change {
            Change::Created => "created",
            Change::Modified if mode.merged.contains(&item.id) => "merged",
            Change::Modified => "modified",
            Change::Appended => "appended",
            Change::Deleted => "deleted",
            Change::Restored => "restored",
        },
        kind: match item.kind {
            Kind::Text => "text",
            Kind::Image => "image",
            Kind::Pdf => "pdf",
            Kind::Deleted => "deleted",
        },
        current_refs: labels(&item.current_refs),
        conflicted: item.conflicted,
        detail,
    }
}

impl Display<'_> {
    pub(super) fn log(
        self,
        report: Report<LogPage<'_>>,
        next: Option<String>,
        json: bool,
    ) -> Output {
        let mut reply = Reply::new("log", self, &report);
        reply.range = report.data.range.map(|range| Period {
            from: self.stamp(range.start.timestamp()),
            until_exclusive: self.stamp(range.end.timestamp()),
        });
        reply.overview = report.data.overview.map(|hours| {
            hours
                .into_iter()
                .map(|hour| Hour {
                    hour: self.stamp(hour.hour.timestamp()),
                    count: hour.count,
                    samples: hour
                        .samples
                        .into_iter()
                        .map(|s| Sample {
                            id: label(s.id),
                            path: s.path,
                        })
                        .collect(),
                })
                .collect()
        });
        reply.items = report
            .data
            .items
            .into_iter()
            .map(|entry| {
                row(
                    self,
                    &entry.item,
                    Detail::Log {
                        excerpt: entry.excerpt.as_ref().map(|e| e.text),
                        removed: entry.excerpt.is_some_and(|e| e.removed),
                    },
                )
            })
            .collect();
        reply.next_cursor = next;
        reply.render(json)
    }

    pub(super) fn search(
        self,
        report: Report<SearchPage<'_>>,
        history: bool,
        next: Option<String>,
        json: bool,
    ) -> Output {
        let mut reply = Reply::new("search", self, &report);
        reply.items = report
            .data
            .items
            .into_iter()
            .map(|hit| {
                let matches = hit
                    .matches
                    .into_iter()
                    .map(|m| Match {
                        field: match m.field {
                            MatchField::Name => "name",
                            MatchField::Body => "body",
                        },
                        line: m.line,
                        excerpt: m.excerpt,
                    })
                    .collect();
                row(
                    self,
                    &hit.item,
                    Detail::Search {
                        matches,
                        is_current: hit.item.is_current(),
                        is_deleted: hit.is_deleted,
                        history: history.then(|| Group {
                            first_ref: label(hit.first_ref),
                            version_count: hit.version_count,
                        }),
                    },
                )
            })
            .collect();
        reply.next_cursor = next;
        reply.render(json)
    }

    pub(super) fn show(
        self,
        report: Report<Vec<ShowItem<'_>>>,
        comparing: bool,
        json: bool,
    ) -> Output {
        let mut reply = Reply::new("show", self, &report);
        if comparing {
            if let Some((base, targets)) = report.data.split_first() {
                reply.items = targets
                    .iter()
                    .map(|target| self.show_row(base, Some(target)))
                    .collect();
            }
        } else {
            reply.items = report
                .data
                .iter()
                .map(|entry| self.show_row(entry, None))
                .collect();
        }
        reply.render(json)
    }

    fn show_row<'a>(self, base: &ShowItem<'a>, target: Option<&ShowItem<'a>>) -> Row<'a> {
        let diff = target.and_then(|t| {
            let diff = TextDiff::from_lines(base.text?, t.text?);
            Some(
                diff.unified_diff()
                    .header(&label(base.item.id), &label(t.item.id))
                    .to_string(),
            )
        });
        row(
            self,
            &base.item,
            Detail::Show {
                is_excerpt: base.is_excerpt,
                start_line: base.start_line,
                next_line: base.next_line,
                text: base.text,
                previous_refs: labels(&base.previous_refs),
                next_refs: labels(&base.next_refs),
                attachments: base
                    .attachments
                    .iter()
                    .map(|a| Attachment {
                        name: a.name,
                        location: availability(a.location),
                    })
                    .collect(),
                location: base.location.map(availability),
                compare_ref: target.map(|t| label(t.item.id)),
                diff,
            },
        )
    }
}
