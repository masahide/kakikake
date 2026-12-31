//! この端末の自動記録のログ。原文、パス、ID、接続先、外部コマンドの出力は受け取らない。
mod store;

use super::{Error, Output, Result, model, success, sync};
use crate::cli::i18n::{common, watch as msg};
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
                    msg::notifications()
                } else {
                    msg::polling()
                };
                msg::started(mode, interval_ms, sync_interval_secs)
            }
            Self::Scan {
                trigger,
                network,
                stats,
            } => {
                let why = match trigger {
                    Trigger::Startup => msg::startup(),
                    Trigger::Notification => msg::notification(),
                    Trigger::Periodic => msg::periodic(),
                    Trigger::Sync => msg::before_sync(),
                    Trigger::Shutdown => msg::shutdown(),
                };
                let mut message = msg::scan(why, stats.captured, stats.held);
                if stats.incomplete {
                    message.push_str(msg::partial());
                }
                for (count, reason) in [
                    (stats.identity_unknown, common::replacement()),
                    (stats.deletion_pending, msg::deletion()),
                    (stats.identity_conflict, common::identity_conflict()),
                    (stats.content_withheld, msg::held()),
                ] {
                    if count > 0 {
                        let _ = write!(message, "{}", msg::hold_count(reason, count));
                    }
                }
                for reason in &stats.replacement_blocked {
                    let _ = write!(message, "{}", msg::blocked(reason.message()));
                }
                if stats.held
                    + stats.identity_unknown
                    + stats.deletion_pending
                    + stats.identity_conflict
                    > 0
                {
                    message.push_str(msg::check_status());
                }
                match network {
                    Network::Unconfigured => message.push_str(msg::unconfigured()),
                    Network::Paused => message.push_str(msg::paused()),
                    Network::Enabled => (),
                }
                message
            }
            Self::ScanFailed { code } => msg::scan_failed(code),
            Self::SyncStarted => msg::sync_started().into(),
            Self::SyncFinished { stats } => {
                let state = if stats.incomplete {
                    msg::sync_partial()
                } else {
                    ""
                };
                msg::sync_finished(state, stats.summary())
            }
            Self::SyncFailed { code, retry_secs } => {
                let mut message = msg::sync_failed(code);
                if let Some(secs) = retry_secs {
                    let _ = write!(message, "{}", msg::retry(secs));
                }
                message
            }
            Self::Stopped {
                final_scan_complete: true,
            } => msg::stopped().into(),
            Self::Stopped {
                final_scan_complete: false,
            } => msg::stopped_incomplete().into(),
            Self::Failed { code } => msg::failed(code),
            Self::LogGap { missed } => msg::gap(missed),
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

// Earlier releases recorded the effective watch options at startup.
pub(super) fn intervals(dir: &Path) -> Result<Option<(u64, u64)>> {
    let Some(store) = Store::open(dir, false)? else {
        return Ok(None);
    };
    let mut end = store.last()?;
    let floor = end.saturating_sub(store::KEEP);
    while end > floor {
        let start = end.saturating_sub(256).max(floor);
        for (_, entry) in store.read(start, end)?.into_iter().rev() {
            match entry.event {
                Event::Started {
                    interval_ms,
                    sync_interval_secs,
                    ..
                } => {
                    return Ok(Some((interval_ms, sync_interval_secs)));
                }
                Event::Stopped { .. } => return Ok(None),
                _ => (),
            }
        }
        end = start;
    }
    Ok(None)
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
                out.stdout = msg::empty().into();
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
    assert!(
        crate::cli::Language::Ja
            .scope(|| entry.event.message())
            .contains("未送信")
    );
    assert!(
        crate::cli::Language::En
            .scope(|| entry.event.message())
            .contains("Unsent")
    );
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
