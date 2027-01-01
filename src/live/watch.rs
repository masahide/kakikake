//! ファイル通知をまとめ、通知が届かないときも全体を照合する。送受信は別スレッド。
mod launch;
mod logs;
pub(super) mod upgrade;
use super::{
    super::{self as cli, Output},
    error::{Error, Result, success},
    ipc,
    ledger::{self, Vault},
    model::{self, id},
    sync,
};
use crate::cli::i18n::watch as msg;
use logs::{Event as Activity, Network, Recorder, Trigger};
use notify::{Event, EventKind, RecursiveMode, Watcher, event::ModifyKind};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub struct Watch {
    #[command(subcommand)]
    action: Option<Action>,
    #[arg(long,global=true,default_value_t=15000,value_parser=clap::value_parser!(u64).range(100..=600000))]
    interval_ms: u64,
    #[arg(long,global=true,default_value_t=30,value_parser=clap::value_parser!(u64).range(1..=86400))]
    sync_interval_secs: u64,
}
#[derive(clap::Subcommand)]
enum Action {
    Start,
    Stop,
    Status,
    Logs(logs::Options),
    Run,
    #[command(hide = true)]
    Background,
    #[command(hide = true)]
    UpgradeList {
        executable: PathBuf,
    },
    #[command(hide = true)]
    UpgradeStop {
        fingerprint: String,
    },
}

impl Watch {
    pub(super) fn start() -> Self {
        Self {
            action: Some(Action::Start),
            interval_ms: 15000,
            sync_interval_secs: 30,
        }
    }

    pub(super) fn control_only(&self) -> bool {
        matches!(
            self.action,
            Some(Action::Status | Action::Stop | Action::UpgradeStop { .. } | Action::Logs(_))
        )
    }
}

pub(super) fn upgrade_list(opts: &Watch, top_level: bool, json: bool) -> Option<Result<Output>> {
    if let Some(Action::UpgradeList { executable }) = &opts.action {
        Some(if top_level {
            upgrade::list(executable, json)
        } else {
            Err(Error::Invalid)
        })
    } else {
        None
    }
}
#[derive(Serialize, Deserialize)]
struct Request {
    ticket: String,
    args: Vec<String>,
    // 起動時の環境ではなく、呼び出し元が選んだ言語で応答する。
    #[serde(default)]
    language: cli::Language,
    stdin: Option<String>,
    stop: bool,
}

pub(super) fn running(dir: &Path) -> Result<bool> {
    held(dir, "watch.lock")
}

fn held(dir: &Path, name: &str) -> Result<bool> {
    match ledger::lease(dir, name, Duration::ZERO) {
        Ok(_) => Ok(false),
        Err(Error::Busy) => Ok(true),
        Err(e) => Err(e),
    }
}
#[derive(Serialize, Deserialize)]
struct Session {
    ticket: String,
    background: bool,
    interval_ms: u64,
    sync_interval_secs: u64,
}

fn session_info(dir: &Path) -> Result<Session> {
    let s: Session =
        serde_json::from_slice(&fs::read(dir.join("session"))?).map_err(|_| Error::Busy)?;
    if !model::valid_id(&s.ticket)
        || !(100..=600000).contains(&s.interval_ms)
        || !(1..=86400).contains(&s.sync_interval_secs)
    {
        return Err(Error::Busy);
    }
    Ok(s)
}

fn session(dir: &Path) -> Result<String> {
    Ok(session_info(dir)?.ticket)
}
fn send(dir: &Path, args: Vec<String>, input: Option<&str>, stop: bool) -> Result<Output> {
    let ticket = session(dir)?;
    let request = Request {
        ticket: ticket.clone(),
        args,
        language: cli::i18n::current(),
        stdin: input.map(String::from),
        stop,
    };
    let bytes = serde_json::to_vec(&request)?;
    // 切断後に別プロセスで同じ更新を再送してはいけない。
    let reply = ipc::call(&ticket, &bytes).map_err(|_| Error::Io)?;
    Ok(serde_json::from_slice(&reply)?)
}
pub fn forward(root: &Path, args: &[OsString], input: Option<&str>) -> Result<Option<Output>> {
    let dir = ledger::directory(root)?;
    if !held(&dir, "watch.lock")? {
        return Ok(None);
    }
    let args = args
        .iter()
        .map(|s| s.to_str().map(String::from).ok_or(Error::Invalid))
        .collect::<Result<Vec<_>>>()?;
    send(&dir, args, input, false).map(Some)
}

fn answer(json: bool, active: bool) -> Output {
    success(
        "watch",
        json,
        json!({"running":active}),
        if active {
            msg::active()
        } else {
            msg::inactive()
        }
        .to_string(),
    )
}

fn stopped(json: bool, complete: bool) -> Output {
    let mut message = msg::inactive().to_string();
    if !complete {
        message.push_str(msg::incomplete());
    }
    success(
        "watch",
        json,
        json!({"running":false, "final_scan_complete":complete}),
        message,
    )
}

pub fn run(root: &Path, opts: Watch, json: bool) -> Result<Output> {
    let dir = ledger::directory(root)?;
    if let Some(Action::Logs(options)) = opts.action {
        return logs::show(&dir, options, json);
    }
    if matches!(opts.action, Some(Action::Status)) {
        return Ok(answer(json, held(&dir, "watch.lock")?));
    }
    if matches!(opts.action, Some(Action::Stop | Action::UpgradeStop { .. })) {
        // 起動要求から子の owner.lock 取得までの隙間も含めて開始と停止を直列化。
        let _control = ledger::lease(&dir, "control.lock", Duration::ZERO)?;
        if let Some(Action::UpgradeStop { fingerprint }) = &opts.action {
            if !running(&dir)? {
                return Err(Error::Stale);
            }
            let live = session_info(&dir)?;
            if !live.background || upgrade::fingerprint(&live.ticket) != *fingerprint {
                return Err(Error::Stale);
            }
        }
        if !held(&dir, "watch.lock")? {
            // フォアグラウンドで初回スキャン中なら owner.lock の取得が Busy になり、停止成功とは答えない。
            let _idle = ledger::lease(&dir, "owner.lock", Duration::ZERO)?;
            return Ok(answer(json, false));
        }
        let reply = send(&dir, vec![], None, true)?;
        if reply.code != 0 {
            return Err(Error::Busy);
        }
        let _idle = ledger::lease(&dir, "owner.lock", Duration::from_secs(300))?;
        let data: serde_json::Value = serde_json::from_str(&reply.stdout)?;
        let complete = data["final_scan_complete"] == true;
        if !complete && matches!(opts.action, Some(Action::UpgradeStop { .. })) {
            return Err(Error::Partial);
        }
        return Ok(stopped(json, complete));
    }
    if matches!(opts.action, Some(Action::Start)) {
        let _control = ledger::lease(&dir, "control.lock", Duration::ZERO)?;
        if held(&dir, "owner.lock")? {
            return Err(Error::Busy);
        }
        let old = session(&dir).ok();
        let child = launch::Process::spawn(&dir, root, &opts)?;
        let start = Instant::now();
        loop {
            if child.exited()? {
                return Err(Error::Io);
            }
            if held(&dir, "watch.lock")? && session(&dir).is_ok_and(|s| Some(s) != old) {
                return Ok(answer(json, true));
            }
            if start.elapsed() > Duration::from_secs(60) {
                return Err(Error::Busy);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    // 起動の排他と、クライアントから接続できる状態を区別する。
    let _lock = ledger::lease(&dir, "owner.lock", Duration::ZERO)?;
    let log = Arc::new(Recorder::new(&dir));
    let complete = serve(root.to_owned(), &dir, &opts, &log).inspect_err(|e| {
        log.record(Activity::Failed {
            code: e.info().1.into(),
        });
    })?;
    log.record(Activity::Stopped {
        final_scan_complete: complete,
    });
    Ok(stopped(json, complete))
}

fn process(
    root: &Path,
    ticket: &str,
    stop: &AtomicBool,
    gap: &AtomicBool,
    finished: &mpsc::Receiver<bool>,
    message: &[u8],
) -> Result<Output> {
    let req: Request = serde_json::from_slice(message)?;
    if req.ticket != ticket {
        return Err(Error::Locked);
    }
    if req.stop {
        stop.store(true, Ordering::Release);
        // IPC の応答期限内に、終了前の照合結果も呼び出し側に返す。
        let complete = finished
            .recv_timeout(Duration::from_secs(290))
            .map_err(|_| Error::Busy)?;
        return Ok(stopped(true, complete));
    }
    if stop.load(Ordering::Acquire) {
        return Err(Error::Busy);
    }
    let args = req.args.into_iter().map(OsString::from).collect();
    Ok(cli::dispatch(
        args,
        Some(super::Served {
            root,
            input: req.stdin.as_deref(),
            gap,
        }),
        req.language,
    ))
}
// None は全件照合。ファイル名は必ず作業フォルダからの相対パスに直す。
fn modifications(
    root: &Path,
    changes: impl Iterator<Item = notify::Result<Event>>,
) -> Option<Vec<String>> {
    let mut names = std::collections::BTreeSet::new();
    for event in changes {
        let event = event.ok()?;
        if event.need_rescan()
            || event.paths.is_empty()
            || !matches!(
                event.kind,
                EventKind::Modify(ModifyKind::Any | ModifyKind::Data(_) | ModifyKind::Metadata(_))
            )
        {
            return None;
        }
        for file in &event.paths {
            let relative = file.strip_prefix(root).ok()?.to_str()?;
            let path = super::fs::relative(relative).ok()?;
            if !super::scan::supported(&path) {
                return None;
            }
            names.insert(path);
        }
    }
    (!names.is_empty()).then(|| names.into_iter().collect())
}

// 連続保存中に読み取りハンドルを繰り返し取得すると、エディタの書き込みと競合する。
// 最後の通知から短い静止時間を取る。通知が途切れなくても1秒か定期照合の早い方で区切る。
fn settled_paths(
    root: &Path,
    first: notify::Result<Event>,
    rx: &mpsc::Receiver<notify::Result<Event>>,
    stop: &AtomicBool,
    next_scan: Instant,
    gap: &AtomicBool,
) -> Option<Vec<String>> {
    let deadline = next_scan.min(Instant::now() + Duration::from_secs(1));
    let mut batch = vec![first];
    let mut full = false;
    while !stop.load(Ordering::Acquire) {
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(super::fs::SAVE_QUIET_TIME);
        if wait.is_zero() {
            break;
        }
        let Ok(event) = rx.recv_timeout(wait) else {
            break;
        };
        if batch.len() < 256 {
            batch.push(event);
        } else {
            full = true;
            gap.store(true, Ordering::Release);
        }
    }
    if full || Instant::now() >= next_scan {
        None
    } else {
        modifications(root, batch.into_iter())
    }
}

fn scan_files(
    root: &Path,
    paths: Option<Vec<String>>,
    gap: &AtomicBool,
) -> Result<(Network, super::scan::Stats)> {
    let mut v = Vault::open(root)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    v.recover()?;
    let stats = match paths {
        _ if gap.swap(false, Ordering::AcqRel) => v.scan_checked(&AtomicBool::new(true))?,
        None => v.scan_checked(gap)?,
        Some(names) => v.modified(names, gap)?,
    };
    let network = if v.state.settings.remote.is_none() {
        Network::Unconfigured
    } else if v.state.settings.paused {
        Network::Paused
    } else {
        Network::Enabled
    };
    Ok((network, stats))
}

fn refresh(
    root: &Path,
    paths: Option<Vec<String>>,
    trigger: Trigger,
    log: &Recorder,
    notifications: Option<&AtomicBool>,
) -> Result<(bool, bool)> {
    // 監視が利用できないときは起動時と同じ扱い。IPC と自動同期の gap も解除しない。
    let unavailable = AtomicBool::new(true);
    let gap = notifications.unwrap_or(&unavailable);
    let (network, stats) = scan_files(root, paths, gap).inspect_err(|e| {
        gap.store(true, Ordering::Release);
        log.record(Activity::ScanFailed {
            code: e.info().1.into(),
        });
    })?;
    let incomplete = stats.incomplete;
    log.record(Activity::Scan {
        trigger,
        network,
        stats,
    });
    Ok((matches!(network, Network::Enabled), incomplete))
}

type Worker = std::thread::JoinHandle<Result<sync::Stats>>;

fn finish_sync(worker: Worker, log: &Recorder, failures: u32, period: Option<Duration>) -> u32 {
    match worker.join().unwrap_or(Err(Error::Io)) {
        Ok(stats) => {
            log.record(Activity::SyncFinished { stats });
            0
        }
        Err(e) => {
            let failures = (failures + 1).min(4);
            log.record(Activity::SyncFailed {
                code: e.info().1.into(),
                retry_secs: period.map(|p| (p * (1 << failures)).as_secs()),
            });
            failures
        }
    }
}

fn serve(root: PathBuf, dir: &Path, opts: &Watch, log: &Arc<Recorder>) -> Result<bool> {
    let stop = Arc::new(AtomicBool::new(false));
    let ticket = id()?;
    let (tx, rx) = mpsc::sync_channel(256);
    // 起動前や通知欠落中の差分は自動承認しない。同期前の照合とも共有する。
    let gap = Arc::new(AtomicBool::new(true));
    let dropped = gap.clone();
    let watcher = notify::RecommendedWatcher::new(
        move |event: notify::Result<Event>| {
            // inotify は照合自身の読み取りも通知する。再走査要求・失敗・
            // 書き込み完了を残し、開くだけで再び全体照合する循環を防ぐ。
            #[cfg(target_os = "linux")]
            if event.as_ref().is_ok_and(|e| {
                matches!(
                    e.kind,
                    EventKind::Access(notify::event::AccessKind::Open(_))
                ) && !e.need_rescan()
            }) {
                return;
            }
            if !event.as_ref().is_ok_and(|e| !e.need_rescan()) {
                dropped.store(true, Ordering::Release);
            }
            if tx.try_send(event).is_err() {
                dropped.store(true, Ordering::Release);
            }
        },
        notify::Config::default().with_follow_symlinks(false),
    )
    .and_then(|mut w| {
        w.watch(&root, RecursiveMode::Recursive)?;
        Ok(w)
    })
    .ok();
    // 通知が使えない環境では短い間隔で照合を続ける。
    let interval_ms = if watcher.is_some() {
        opts.interval_ms
    } else {
        opts.interval_ms.min(1000)
    };
    log.record(Activity::Started {
        notifications: watcher.is_some(),
        interval_ms,
        sync_interval_secs: opts.sync_interval_secs,
    });
    let notifications = watcher.as_ref().map(|_| gap.as_ref());
    let (mut network, incomplete) = refresh(&root, None, Trigger::Startup, log, notifications)?;
    {
        let mut v = Vault::open(&root)?;
        v.state.epoch = id()?;
        v.save()?;
    }
    let request_stop = stop.clone();
    let request_gap = gap.clone();
    let target = root.clone();
    let session_id = ticket.clone();
    let (finish, finished) = mpsc::sync_channel(1);
    let server: ipc::Server = ipc::listen(&ticket, move |message| {
        let out = process(
            &target,
            &session_id,
            &request_stop,
            &request_gap,
            &finished,
            &message,
        )
        .unwrap_or_else(|e| e.output("watch", true));
        serde_json::to_vec(&out).unwrap_or_default()
    })?;
    fs::write(
        dir.join("session"),
        serde_json::to_vec(&Session {
            ticket,
            background: matches!(opts.action, Some(Action::Background)),
            interval_ms: opts.interval_ms,
            sync_interval_secs: opts.sync_interval_secs,
        })?,
    )?;
    let _ready = ledger::lease(dir, "watch.lock", Duration::from_secs(2))?;
    let scan_period = Duration::from_millis(interval_ms);
    let retry = scan_period.min(Duration::from_millis(750));
    let sync_period = Duration::from_secs(opts.sync_interval_secs);
    let mut next_scan = Instant::now() + if incomplete { retry } else { scan_period };
    let mut next_sync = Instant::now() + sync_period;
    let mut worker: Option<Worker> = None;
    let mut failures = 0;
    while !stop.load(Ordering::Acquire) {
        let wait = next_scan
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(150));
        let notification = if watcher.is_some() {
            rx.recv_timeout(wait).ok()
        } else {
            std::thread::sleep(wait);
            None
        };
        if notification.is_some() || Instant::now() >= next_scan {
            let trigger = if notification.is_some() {
                Trigger::Notification
            } else {
                Trigger::Periodic
            };
            let paths = notification
                .and_then(|first| settled_paths(&root, first, &rx, &stop, next_scan, &gap));
            if stop.load(Ordering::Acquire) {
                break;
            }
            let full = paths.is_none() || gap.load(Ordering::Acquire);
            let partial;
            (network, partial) =
                refresh(&root, paths, trigger, log, notifications).unwrap_or((false, true));
            if partial {
                next_scan = Instant::now() + retry;
            } else if full {
                next_scan = Instant::now() + scan_period;
            }
        }
        if let Some(done) = worker.take_if(|h| h.is_finished()) {
            failures = finish_sync(done, log, failures, Some(sync_period));
            next_sync = Instant::now() + sync_period * (1 << failures);
        }
        if network
            && worker.is_none()
            && Instant::now() >= next_sync
            && !stop.load(Ordering::Acquire)
        {
            let path = root.clone();
            let log = Arc::clone(log);
            let gap = gap.clone();
            log.record(Activity::SyncStarted);
            worker = Some(std::thread::spawn(move || {
                sync::background(&path, &gap, |stats| {
                    log.record(Activity::Scan {
                        trigger: Trigger::Sync,
                        network: Network::Enabled,
                        stats,
                    });
                })
            }));
        }
    }
    if let Some(worker) = worker {
        finish_sync(worker, log, failures, None);
    }
    // 未着の保存通知も照合する。一時的なファイルロックだけ短く待ち直す。
    // ルートが移動済みでも停止応答を返す前にサーバーを drop してはいけない。
    let complete = match refresh(&root, None, Trigger::Shutdown, log, notifications) {
        Ok((_, false)) => true,
        Ok((_, true)) => {
            std::thread::sleep(Duration::from_millis(150));
            matches!(
                refresh(&root, None, Trigger::Shutdown, log, notifications),
                Ok((_, false))
            )
        }
        Err(_) => false,
    };
    let _ = finish.send(complete);
    drop(watcher);
    drop(server);
    Ok(complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst(names: &[&str], deadline: Instant) -> Option<Vec<String>> {
        let root = Path::new("vault");
        let (tx, rx) = mpsc::channel();
        for name in names {
            let e = Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join(name));
            tx.send(Ok(e)).unwrap();
        }
        drop(tx);
        settled_paths(
            root,
            rx.recv().unwrap(),
            &rx,
            &AtomicBool::new(false),
            deadline,
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn consecutive_save_notifications_are_combined_without_losing_another_path() {
        let paths = burst(
            &["b.md", "a.md", "b.md"],
            Instant::now() + Duration::from_secs(5),
        );
        assert_eq!(paths.unwrap(), ["a.md", "b.md"]);
    }

    #[test]
    fn overflow_or_a_due_scan_always_checks_the_whole_root() {
        let future = Instant::now() + Duration::from_secs(5);
        assert!(burst(&["changed.md"; 257], future).is_none());
        assert!(burst(&["changed.md", "temporary.tmp"], future).is_none());
        assert!(burst(&["changed.md"], Instant::now()).is_none());
    }
}
