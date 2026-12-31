//! 閲覧判定を通った結果だけを通常表示とJSONで共有する。
use super::Output;
use crate::demo::{label, local};
use jiff::{Timestamp, tz::TimeZone};
use kakikake::history::VersionId;
use kakikake::query::{
    Change, Coverage, Item, Kind, Location, LogPage, MatchField, QueryError, Reason, Report,
    SearchPage, ShowItem,
};
use serde::Serialize;
use similar::TextDiff;
use std::collections::BTreeSet;

pub(super) mod status;
mod text;

const HELP: &str = "Kakikake  作業ファイルの記録と振り返り

登録したVaultの履歴をこのPCの時刻で表示します。log や search のIDを show に渡すと原文を読めます。
--demo は架空の記録だけを使います。デモの基準日は2026年12月29日（日本時間）です。

日常の操作をデモで試す
  kakikake --demo log yesterday
  kakikake --demo log yesterday --limit 20 --json
  kakikake --demo log yesterday --cursor <続きの値>
  kakikake --demo log --file <ID>
  kakikake --demo search <語> [<語> ...] [--path <フォルダ>] [--history] [--deleted]
  kakikake --demo show <ID> [<ID> ...]
  kakikake --demo show <ID> --lines 2-5
  kakikake --demo show <ID> --compare <IDまたはcurrent>
  kakikake --demo status
  kakikake --demo status <ID>
  kakikake --demo status --path <ファイル>

log は today、yesterday、YYYY-MM-DD、--last-active-day のいずれかを指定できます。
日付を省くと直近の変更を表示します。--before <ID>、--device <PC名>、
--path <フォルダ> で絞り込めます。
search は同じ版のファイル名と本文から全語を探します。既定は現在の版です。
--history で過去の版、--deleted で削除直前の内容も対象にします。
log と search は --limit <件数> で表示件数を変えられます。続きは同じ条件に
--cursor <続きの値> を追加します。--json はコマンドの前後で使えます。
status は引数なしで記録済みの状況、IDでその版の送受信を示します。
--path では相対パス1件だけを、作業ファイルと照合します。

試験用のシナリオを選ぶ
  初見で試すには --demo=practice を指定します。
  kakikake --demo=history search <語> --history --limit 1
  kakikake --demo=missing log yesterday
  kakikake --demo=withheld log --json
  kakikake --demo=unrecorded status --path パン屋/調査メモ.md
  kakikake --demo=recorded status --path パン屋/調査メモ.md --json
このほかに pending（判定待ち）、partial（一部失敗）、unverified（同期未確認）、
locked（ロック中）、conflict（競合中）、quota（クラウド容量不足）を --demo=<名前> で指定できます。
";

#[derive(Clone, Copy)]
pub(super) enum DisplayMode<'a> {
    Demo,
    Live {
        zone: &'a TimeZone,
        paused: bool,
        merged: &'a BTreeSet<VersionId>,
    },
}

impl DisplayMode<'_> {
    fn label(self, id: VersionId) -> String {
        match self {
            Self::Demo => label(id),
            Self::Live { .. } => format!("{:032x}", u128::from_be_bytes(id.0)),
        }
    }

    fn labels(self, ids: &[VersionId]) -> Vec<String> {
        ids.iter().map(|&id| self.label(id)).collect()
    }

    fn stamp(self, time: Timestamp) -> String {
        match self {
            Self::Demo => stamp(time),
            Self::Live { zone, .. } => time
                .to_zoned(zone.clone())
                .strftime("%Y-%m-%dT%H:%M:%S%:z")
                .to_string(),
        }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<&'static str>,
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
        // 台帳にある原文と、検証していない作業ファイルの場所を区別する。
        Location::Local(path) if path.is_empty() => ("local", None),
        Location::Local(path) => ("local", Some(path.as_str())),
        Location::NotDownloaded => ("not_downloaded", None),
        Location::Pruned => ("history_pruned", None),
        Location::BrokenLink => ("broken_link", None),
    };
    Availability { state, local_path }
}

fn stamp(time: Timestamp) -> String {
    local(time).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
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
            "このPCの記録では指定した版を確認できません。",
        ),
        QueryError::NotDownloaded => ("not_downloaded", "指定した版はこのPCに未取得です。"),
        QueryError::HistoryPruned => ("history_pruned", "指定した版は整理済みです。"),
        QueryError::ContentWithheld => ("content_withheld", "指定した版の内容を表示できません。"),
        QueryError::VaultLocked => ("vault_locked", "Vaultはロック中です。"),
        QueryError::PartialResult => ("partial_result", "指定した範囲の一部だけを確認できました。"),
        QueryError::IoError => ("io_error", "読み取りに失敗しました。"),
    };
    Failure { code, message }
}

impl From<&Coverage> for Scope {
    fn from(coverage: &Coverage) -> Self {
        Self::new(coverage, DisplayMode::Demo)
    }
}

impl Scope {
    fn new(coverage: &Coverage, mode: DisplayMode<'_>) -> Self {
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
                .chain(
                    matches!(mode, DisplayMode::Live { paused: true, .. }).then_some(Issue {
                        code: "sync_paused",
                        request_index: None,
                    }),
                )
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
    fn new<T>(command: &'static str, mode: DisplayMode<'_>, report: &Report<T>) -> Self {
        Self {
            schema_version: 1,
            command,
            demo: matches!(mode, DisplayMode::Demo),
            exit: report.exit_code(),
            coverage: Scope::new(&report.coverage, mode),
            range: None,
            overview: None,
            items: Vec::new(),
            next_cursor: None,
            error: report.error.map(failure_info),
            usage: None,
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

fn labels(ids: &[VersionId]) -> Vec<String> {
    DisplayMode::Demo.labels(ids)
}

fn row<'a>(mode: DisplayMode<'_>, item: &Item<'a>, detail: Detail<'a>) -> Row<'a> {
    let source = item.source;
    Row {
        id: mode.label(item.id),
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
            Change::Modified if matches!(mode, DisplayMode::Live { merged, .. } if merged.contains(&item.id)) => {
                "merged"
            }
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
        current_refs: mode.labels(&item.current_refs),
        conflicted: item.conflicted,
        detail,
    }
}

pub(super) fn help(demo: bool, json: bool) -> Output {
    let mut reply = Reply::new("help", DisplayMode::Demo, &Report::<()>::default());
    reply.demo = demo;
    reply.usage = Some(HELP);
    reply.render(json)
}

pub(super) fn failure(command: &'static str, demo: bool, json: bool, error: QueryError) -> Output {
    let report = Report::<()> {
        error: Some(error),
        ..Default::default()
    };
    let mut reply = Reply::new(command, DisplayMode::Demo, &report);
    reply.demo = demo;
    reply.render(json)
}

pub(super) fn log(report: Report<LogPage<'_>>, next: Option<String>, json: bool) -> Output {
    DisplayMode::Demo.log(report, next, json)
}

pub(super) fn search(
    report: Report<SearchPage<'_>>,
    history: bool,
    next: Option<String>,
    json: bool,
) -> Output {
    DisplayMode::Demo.search(report, history, next, json)
}

pub(super) fn show(report: Report<Vec<ShowItem<'_>>>, comparing: bool, json: bool) -> Output {
    DisplayMode::Demo.show(report, comparing, json)
}

impl DisplayMode<'_> {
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
                            id: self.label(s.id),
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
                            first_ref: self.label(hit.first_ref),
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
                    .header(&self.label(base.item.id), &self.label(t.item.id))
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
                previous_refs: self.labels(&base.previous_refs),
                next_refs: self.labels(&base.next_refs),
                attachments: base
                    .attachments
                    .iter()
                    .map(|a| Attachment {
                        name: a.name,
                        location: availability(a.location),
                    })
                    .collect(),
                location: base.location.map(availability),
                compare_ref: target.map(|t| self.label(t.item.id)),
                diff,
            },
        )
    }
}
