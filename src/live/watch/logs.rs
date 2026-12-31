//! この端末の自動記録のログ。原文、パス、ID、接続先、外部コマンドの出力は受け取らない。
mod store;

use super::{Error, Output, Result, model, success, sync};
use crate::cli::live::scan;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fmt::Write as _,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use store::Store;

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(short = 'f', long)]
    follow: bool,
    #[arg(short = 'n', long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(0..=store::KEEP as i64))]
    lines: u32,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    at: i64,
    #[serde(flatten)]
    event: Event,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Trigger {
    Startup,
    Notification,
    Periodic,
    Sync,
    Shutdown,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Network {
    Unconfigured,
    Paused,
    Enabled,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(super) enum Event {
    Started {
        notifications: bool,
        interval_ms: u64,
        sync_interval_secs: u64,
    },
    Scan {
        trigger: Trigger,
        network: Network,
        #[serde(flatten)]
        stats: scan::Stats,
    },
    ScanFailed {
        code: String,
    },
    SyncStarted,
    SyncFinished {
        #[serde(flatten)]
        stats: sync::Stats,
    },
    SyncFailed {
        code: String,
        retry_secs: Option<u64>,
    },
    Stopped {
        final_scan_complete: bool,
    },
    Failed {
        code: String,
    },
    LogGap {
        missed: u64,
    },
}

impl Event {
    fn message(&self) -> String {
        match self {
            Self::Started {
                notifications,
                interval_ms,
                sync_interval_secs,
            } => {
                let mode = if *notifications {
                    "変更通知あり"
                } else {
                    "変更通知なし、定期スキャンのみ"
                };
                format!(
                    "自動記録を開始　{mode}　全体スキャン {interval_ms}ms　同期間隔 {sync_interval_secs}秒"
                )
            }
            Self::Scan {
                trigger,
                network,
                stats,
            } => {
                let why = match trigger {
                    Trigger::Startup => "起動時",
                    Trigger::Notification => "変更通知",
                    Trigger::Periodic => "定期",
                    Trigger::Sync => "同期前",
                    Trigger::Shutdown => "停止時",
                };
                let mut msg = format!(
                    "スキャン（{why}）　新しい記録 {}件　新しい保留 {}件",
                    stats.captured, stats.held
                );
                if stats.incomplete {
                    msg.push_str("　一部未確認（partial_result）");
                }
                for (count, reason) in [
                    (
                        stats.identity_unknown,
                        "同名ファイルの置き換え（identity_unknown）",
                    ),
                    (stats.deletion_pending, "削除の確認待ち（deletion_pending）"),
                    (
                        stats.identity_conflict,
                        "名前と実体の不一致（identity_conflict）",
                    ),
                    (
                        stats.content_withheld,
                        "表示・送信の保留（content_withheld）",
                    ),
                ] {
                    if count > 0 {
                        let _ = write!(msg, "　{reason} {count}件");
                    }
                }
                for reason in &stats.replacement_blocked {
                    let _ = write!(msg, "　置換の継続を保留（{}）", reason.message());
                }
                if stats.held
                    + stats.identity_unknown
                    + stats.deletion_pending
                    + stats.identity_conflict
                    > 0
                {
                    msg.push_str("　status で確認してください");
                }
                match network {
                    Network::Unconfigured => msg.push_str("　同期先なし"),
                    Network::Paused => msg.push_str("　同期停止中（sync_paused）"),
                    Network::Enabled => (),
                }
                msg
            }
            Self::ScanFailed { code } => format!("スキャン失敗（{code}）"),
            Self::SyncStarted => "自動同期開始".into(),
            Self::SyncFinished { stats } => {
                let state = if stats.incomplete {
                    "　照合は一部未確認（partial_result）"
                } else {
                    ""
                };
                format!("自動同期　同期先との通信成功{state}　{}", stats.summary())
            }
            Self::SyncFailed { code, retry_secs } => {
                let mut msg = format!("自動同期失敗（{code}）");
                if let Some(secs) = retry_secs {
                    let _ = write!(msg, "　{secs}秒後に再試行予定");
                }
                msg
            }
            Self::Stopped {
                final_scan_complete: true,
            } => "自動記録を停止　最終スキャン完了".into(),
            Self::Stopped {
                final_scan_complete: false,
            } => "自動記録を停止　最終スキャンで確認できなかった変更があります。kakikake scan で確認してください".into(),
            Self::Failed { code } => format!("自動記録エラー（{code}）"),
            Self::LogGap { missed } => format!("保存できなかった動作ログ {missed}件"),
        }
    }
}

pub(super) struct Recorder {
    dir: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    store: Option<Store>,
    missed: u64,
}

impl Recorder {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            state: Mutex::default(),
        }
    }

    // 診断の保存失敗で原本の記録や同期を中止しない。復旧したら欠落を明示する。
    pub(super) fn record(&self, event: Event) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let State { store, missed } = &mut *state;
        if store.is_none() {
            *store = Store::open(&self.dir, true).ok().flatten();
        }
        if let Some(db) = store {
            if *missed != 0
                && db
                    .append(&Entry {
                        at: model::now(),
                        event: Event::LogGap { missed: *missed },
                    })
                    .is_ok()
            {
                *missed = 0;
            }
            if db
                .append(&Entry {
                    at: model::now(),
                    event,
                })
                .is_ok()
            {
                return;
            }
            *store = None;
        }
        *missed += 1;
    }
}

fn output(entries: &[(u32, Entry)], json: bool) -> Output {
    let mut items = Vec::new();
    let mut text = String::new();
    for (seq, entry) in entries {
        let at = model::stamp(entry.at);
        if json {
            let mut item = json!(entry.event);
            if let Event::SyncFinished { stats } = &entry.event
                && let Some(step) = stats.next_step()
            {
                item["next_step"] = json!(step);
            }
            item["seq"] = json!(seq);
            item["at"] = json!(at);
            items.push(item);
        } else {
            let _ = writeln!(text, "{at}  {}", entry.event.message());
        }
    }
    success("watch", json, json!({"action":"logs","items":items}), text)
}

// 通常の CLI は終了時にまとめて出力する。追従時だけ、一件ずつその場で書き出す。
pub(super) fn show(dir: &Path, opts: Options, json: bool) -> Result<Output> {
    let mut store = Store::open(dir, false)?;
    let last = match &store {
        Some(db) => db.last()?,
        None => 0,
    };
    let mut after = last.saturating_sub(opts.lines);
    let through = if opts.follow { u32::MAX } else { last };
    let mut history = Vec::new();
    loop {
        if let Some(db) = &store {
            let batch = db.read(after, through)?;
            if !batch.is_empty() {
                for (seq, _) in &batch {
                    if *seq != after + 1 {
                        return Err(Error::Partial);
                    }
                    after = *seq;
                }
                if opts.follow {
                    for entry in batch {
                        let line = output(std::slice::from_ref(&entry), json);
                        let mut stdout = io::stdout().lock();
                        if let Err(e) = stdout
                            .write_all(line.stdout.as_bytes())
                            .and_then(|_| stdout.flush())
                        {
                            if e.kind() == io::ErrorKind::BrokenPipe {
                                return Ok(output(&[], false));
                            }
                            return Err(e.into());
                        }
                    }
                } else {
                    history.extend(batch);
                }
                continue;
            }
        }
        if !opts.follow {
            let mut out = output(&history, json);
            if history.is_empty() && !json && opts.lines > 0 {
                out.stdout = "この端末には自動記録のログがまだありません。\n".into();
            }
            return Ok(out);
        }
        std::thread::sleep(Duration::from_millis(250));
        if store.is_none() {
            store = Store::open(dir, false)?;
        }
    }
}

#[test]
fn sync_log_requires_unsent_counts() {
    let mut data = json!({
        "at":0, "event":"sync_finished", "sent":0, "received":0,
        "applied":0, "conflicts":0, "incomplete":false
    });
    assert!(serde_json::from_value::<Entry>(data.clone()).is_err());
    data["unsent"] = json!({"identity_unknown":1, "identity_conflict":0, "content_withheld":0});
    let entry: Entry = serde_json::from_value(data).unwrap();
    assert!(entry.event.message().contains("未送信"));
    assert_eq!(json!(entry.event)["unsent"]["identity_unknown"], 1);
}

#[test]
fn scan_logs_require_replacement_reasons_even_when_empty() {
    let entry = Entry {
        at: 0,
        event: Event::Scan {
            trigger: Trigger::Startup,
            network: Network::Unconfigured,
            stats: scan::Stats::default(),
        },
    };
    let mut value = serde_json::to_value(entry).unwrap();
    assert_eq!(value["replacement_blocked"], json!([]));
    serde_json::from_value::<Entry>(value.clone()).unwrap();
    value.as_object_mut().unwrap().remove("replacement_blocked");
    assert!(serde_json::from_value::<Entry>(value).is_err());
}
