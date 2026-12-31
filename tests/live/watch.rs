//! 常駐プロセスを試験端末ごとに起動し、失敗した場合も停止を要求する。
use super::support::{Fixture, Pc};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

struct Watch<'a>(&'a Pc);
impl<'a> Watch<'a> {
    fn start(pc: &'a Pc) -> Self {
        let guard = Self(pc);
        assert_eq!(
            pc.run(&[
                "watch",
                "start",
                "--interval-ms",
                "250",
                "--sync-interval-secs",
                "1"
            ])["running"],
            true
        );
        guard
    }
}
impl Drop for Watch<'_> {
    fn drop(&mut self) {
        let result = std::panic::catch_unwind(|| self.0.run(&["watch", "stop"]));
        if !thread::panicking() {
            assert_eq!(result.unwrap()["running"], false);
        }
    }
}

fn eventually(mut predicate: impl FnMut() -> bool) {
    let start = Instant::now();
    while !predicate() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "常駐処理が時間内に完了しませんでした"
        );
        thread::sleep(Duration::from_millis(125));
    }
}

#[test]
fn service_captures_external_edits_and_stops_without_losing_the_last_save() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = pc.root.join("外部.md");
    let watch = Watch::start(&pc);
    assert_eq!(pc.run(&["watch", "status"])["running"], true);
    pc.fails(&["watch", "start"], "", 1, "io_error");
    fs::write(&path, "外部アプリ").unwrap();
    eventually(|| pc.ids().len() == 1);
    let base = pc.ids().pop_first().unwrap();
    let args = [
        "add",
        "--stdin",
        "--to",
        &base,
        "--request-id",
        "foreground-retry",
    ];
    let first = pc.input(&args, "追記");
    let retry = pc.input(&args, "追記");
    assert_eq!(first["ref"], retry["ref"]);
    assert_eq!(retry["replayed"], true);
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部アプリ\n追記");
    fs::write(&path, "停止前の保存").unwrap();
    drop(watch);
    assert_eq!(pc.run(&["watch", "status"])["running"], false);
    assert_eq!(pc.ids().len(), 3);
    assert_eq!(
        pc.run(&["search", "停止前"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    drop(Watch::start(&pc));
    assert_eq!(pc.ids().len(), 3);
}

#[test]
fn rapid_external_saves_preserve_the_final_bytes_and_only_complete_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let file = pc.root.join("連続保存.md");
    let sample = |n: usize| format!("write{n:04}\n{}", "A".repeat(4086));
    fs::write(&file, sample(0)).unwrap();
    pc.run(&["scan"]);
    let watch = Watch(&pc);
    assert_eq!(pc.run(&["watch", "start"])["running"], true);
    let mut contention = 0;
    let mut max_delay = Duration::ZERO;
    for i in 1..=1000 {
        let body = sample(i);
        let start = Instant::now();
        let mut busy = false;
        loop {
            match fs::write(&file, &body) {
                Ok(()) => break,
                Err(e)
                    if matches!(e.raw_os_error(), Some(32 | 33))
                        && start.elapsed() < Duration::from_secs(2) =>
                {
                    busy = true;
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("外部の保存に失敗しました {e}"),
            }
        }
        contention += usize::from(busy);
        max_delay = max_delay.max(start.elapsed());
        thread::sleep(Duration::from_millis(5));
    }
    eventually(|| {
        pc.run(&["search", "write1000"])["items"]
            .as_array()
            .unwrap()
            .len()
            == 1
    });
    drop(watch);
    assert_eq!(fs::read_to_string(&file).unwrap(), sample(1000));
    let ids = pc.ids();
    let mut seen = std::collections::BTreeSet::new();
    for reference in &ids {
        let result = pc.run(&["show", reference]);
        let text = result["items"][0]["text"].as_str().unwrap();
        let number = text[5..9].parse::<usize>().unwrap();
        assert!(number <= 1000 && seen.insert(number) && text == sample(number));
    }
    assert!(seen.contains(&0) && seen.contains(&1000));
    eprintln!(
        "1000回中、再試行 {contention}回、最長 {max_delay:?}、記録 {}版",
        ids.len()
    );
}

#[test]
fn stopping_during_launch_never_reports_an_idle_service() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let dir = fs::read_dir(pc.home.join("vaults-v1"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|dir| dir.join("ledger.db").is_file())
        .unwrap();
    // 起動元が子を作る直前、および子の初回スキャン中を、時間に依存せず再現。
    for name in ["control.lock", "owner.lock"] {
        let lease = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(name))
            .unwrap();
        lease.try_lock().unwrap();
        pc.fails(&["watch", "stop"], "", 1, "io_error");
        drop(lease);
    }
    assert_eq!(pc.run(&["watch", "stop"])["running"], false);
    drop(Watch::start(&pc));
}

#[test]
fn a_moved_root_can_still_be_stopped_by_its_registered_path() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let watch = Watch::start(&pc);
    let moved = tmp.path().join("移動済み");
    fs::rename(&pc.root, &moved).unwrap();
    assert_eq!(pc.run(&["watch", "status"])["running"], true);
    pc.fails(&["scan"], "", 4, "access_denied");
    pc.fails(&["watch", "start"], "", 4, "access_denied");
    let result = pc.run(&["watch", "stop"]);
    assert_eq!(result["running"], false);
    assert_eq!(result["final_scan_complete"], false);
    assert_eq!(pc.run(&["watch", "status"])["running"], false);
    assert!(!pc.root.exists());
    drop(watch);
    fs::rename(moved, &pc.root).unwrap();
    drop(Watch::start(&pc));
}

#[test]
fn stop_reports_a_busy_file_and_a_later_scan_can_record_it() {
    use std::io::Write;

    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = pc.root.join("編集中.md");
    let watch = Watch::start(&pc);
    let mut writer = fs::File::create_new(&path).unwrap();
    // Unix で他プロセスの読み取りを止めるには、保存中のアプリも
    // 協調ロックを保持する必要がある。書き込み用の open だけでは止まらない。
    #[cfg(unix)]
    writer.try_lock().unwrap();
    writer.write_all("保存済み・未解放".as_bytes()).unwrap();
    writer.sync_all().unwrap();
    let result = pc.run(&["watch", "stop"]);
    assert_eq!(result["running"], false);
    assert_eq!(result["final_scan_complete"], false);
    drop(writer);
    drop(watch);
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.ids().len(), 1);
}

#[test]
fn two_background_services_exchange_external_saves_and_appends_without_manual_sync() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("試験端末B");
    let _local = Watch::start(&a);
    let _peer = Watch::start(&b);
    let name = "常駐中.md";
    fs::write(a.root.join(name), "初稿").unwrap();
    eventually(|| fs::read_to_string(b.root.join(name)).as_deref().ok() == Some("初稿"));
    let id = b.ids().pop_first().unwrap();
    let appended = b.append(&id, "往復");
    eventually(|| fs::read_to_string(a.root.join(name)).as_deref().ok() == Some("初稿\n往復"));
    eventually(|| {
        let status = b.run(&["status", &appended]);
        status["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|peer| peer["state"] == "received")
    });
    a.assert_text(name, &appended, "初稿\n往復");
    assert_eq!(a.ids(), b.ids());
    assert_eq!(a.ids().len(), 2);
}
