//! 常駐プロセスを試験端末ごとに起動し、失敗した場合も停止を要求する。
#[path = "watch/logs.rs"]
mod logs;
#[path = "watch/replacement.rs"]
mod replacement;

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

#[test]
fn upgrade_filters_by_executable_and_refuses_a_replaced_session() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let exe = env!("CARGO_BIN_EXE_kakikake");
    let list = ["watch", "upgrade-list", exe];
    assert_eq!(pc.detached(&list, 0)["items"], serde_json::json!([]));
    let first = Watch::start(&pc);
    let other = tmp.path().join("other");
    fs::write(&other, "other").unwrap();
    assert_eq!(
        pc.detached(&["watch", "upgrade-list", other.to_str().unwrap()], 0)["items"],
        serde_json::json!([])
    );
    assert_eq!(
        pc.detached(&list, 0)["items"],
        serde_json::json!([{"interval_ms":250,"sync_interval_secs":1}])
    );
    let plan = pc.command().args(list).output().unwrap();
    assert!(plan.status.success());
    let lines = String::from_utf8(plan.stdout).unwrap();
    assert!(lines.is_ascii());
    let proof = lines.split(':').next().unwrap();
    assert_eq!(proof.len(), 64);
    drop(first);
    let _second = Watch::start(&pc);
    pc.fails(&["watch", "upgrade-stop", proof], "", 6, "stale_ref");
    assert_eq!(pc.run(&["watch", "status"])["running"], true);
    let updated = pc.command().args(list).output().unwrap();
    let line = String::from_utf8(updated.stdout).unwrap();
    assert_eq!(
        pc.run(&["watch", "upgrade-stop", line.split(':').next().unwrap()])["final_scan_complete"],
        true
    );
    assert_eq!(pc.detached(&list, 0)["items"], serde_json::json!([]));
}

#[test]
fn upgrade_leaves_foreground_watch_running() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let mut child = pc
        .command()
        .arg("--vault")
        .arg(&pc.root)
        .args(["watch", "run"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let guard = Watch(&pc);
    eventually(|| pc.run(&["watch", "status"])["running"] == true);
    let list = ["watch", "upgrade-list", env!("CARGO_BIN_EXE_kakikake")];
    assert_eq!(pc.detached(&list, 6)["error"]["code"], "conflict");
    assert_eq!(pc.run(&["watch", "status"])["running"], true);
    drop(guard);
    assert!(child.wait().unwrap().success());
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

fn recording_ready(pc: &Pc) -> bool {
    let status = pc.run(&["status"]);
    let issues = status["coverage"]["issues"].as_array().unwrap();
    assert!(issues.iter().all(|issue| issue["code"] == "unreadable"));
    issues.is_empty()
}

#[test]
fn watch_uses_the_callers_language_for_each_request_and_for_stored_logs() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let render = |lang: &str, args: &[&str]| {
        let out = pc
            .command()
            .env("KAKIKAKE_LANG", lang)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap()
    };
    let watch = Watch::start(&pc);
    assert!(render("en", &["status"]).contains("Working folder"));
    assert!(render("ja", &["status"]).contains("対象フォルダ"));
    assert!(render("ja", &["scan", "--lang=en"]).contains("New records"));
    assert!(render("en", &["--lang", "ja", "scan"]).contains("新しい記録"));
    drop(watch);
    assert!(render("en", &["watch", "logs"]).contains("Automatic recording stopped"));
    assert!(render("ja", &["watch", "logs"]).contains("自動記録を停止"));
    assert_eq!(
        pc.run(&["watch", "logs", "--lang=en"]),
        pc.run(&["watch", "logs", "--lang=ja"])
    );
}

#[test]
fn changing_ignore_rules_while_watching_skips_known_paths_then_resumes() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("draft.md", "初稿");
    let watch = Watch::start(&pc);
    let rules = pc.root.join(".kakikakeignore");
    fs::write(&rules, "draft.md\nskip/\n").unwrap();
    fs::create_dir(pc.root.join("skip")).unwrap();
    fs::write(pc.root.join("skip/new.md"), "新しい原稿").unwrap();
    fs::write(pc.root.join("draft.md"), "この編集は記録しない").unwrap();
    fs::write(pc.root.join("other.md"), "記録する").unwrap();
    eventually(|| {
        !pc.run(&["search", "記録する"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    });
    // 既知のパスだけの変更通知でも、対象外の原本を取り込まない。
    fs::write(pc.root.join("draft.md"), "この編集も記録しない").unwrap();
    thread::sleep(Duration::from_millis(500));
    assert_eq!(pc.ids().len(), 2);
    assert_eq!(pc.run(&["show", &first])["items"][0]["text"], "初稿");
    fs::write(&rules, "skip/\n").unwrap();
    eventually(|| pc.ids().len() == 3);
    drop(watch);
    assert_eq!(pc.ids().len(), 3);
    assert_eq!(
        pc.run(&["search", "この編集も"])["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn watch_recovers_a_temporary_read_failure_without_a_new_save_or_manual_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = pc.root.join("保存中.md");
    fs::write(&path, "再照合を待つ").unwrap();
    let lock = super::support::hold_file(&path, false);
    let watch = Watch::start(&pc);
    assert!(!recording_ready(&pc));
    pc.fails(&["search", "再照合"], "", 8, "partial_result");
    drop(lock);
    eventually(|| recording_ready(&pc));
    let search = pc.run(&["search", "再照合"]);
    assert_eq!(search["items"].as_array().unwrap().len(), 1);
    drop(watch);
    assert_eq!(pc.ids().len(), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "再照合を待つ");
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
    let mut max_delay = Duration::ZERO;
    for i in 1..=1000 {
        let body = sample(i);
        let start = Instant::now();
        // 編集側の再試行で常駐側の共有違反を隠さない。
        fs::write(&file, &body).unwrap_or_else(|e| panic!("外部の保存が{i}回目に失敗しました {e}"));
        max_delay = max_delay.max(start.elapsed());
        thread::sleep(Duration::from_millis(5));
    }
    eventually(|| {
        // 最後の保存の直前に OS が読み取りを拒んだ場合、前回の照合は
        // 一部未確認。次の自動照合で解消し、完全な検索が通ることを待つ。
        if !recording_ready(&pc) {
            return false;
        }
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
        let item = &result["items"][0];
        assert_eq!(item["path"], "連続保存.md");
        let text = item["text"].as_str().unwrap();
        assert_eq!(
            text.len(),
            4096,
            "保存途中の記録。操作 {}、最長の保存時間 {max_delay:?}、記録数 {}",
            item["change"],
            ids.len()
        );
        let number = text[5..9].parse::<usize>().unwrap();
        assert!(number <= 1000 && seen.insert(number) && text == sample(number));
    }
    assert!(seen.contains(&0) && seen.contains(&1000));
    eprintln!(
        "1000回すべて初回で保存、最長 {max_delay:?}、記録したバージョン数 {}",
        ids.len()
    );
}

#[cfg(unix)]
#[test]
fn short_truncations_during_saves_are_rechecked_but_an_intentional_empty_save_is_recorded() {
    use std::io::Write;

    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = pc.root.join("分割保存.md");
    fs::write(&path, "初稿").unwrap();
    let watch = Watch::start(&pc);
    for n in 0..150 {
        let mut file = fs::File::create(&path).unwrap();
        thread::sleep(Duration::from_millis(4));
        write!(file, "保存{n}").unwrap();
        drop(file);
        thread::sleep(Duration::from_millis(4));
    }
    eventually(|| {
        recording_ready(&pc)
            && !pc.run(&["search", "保存149"])["items"]
                .as_array()
                .unwrap()
                .is_empty()
    });
    let before = pc.ids();
    for id in &before {
        assert_ne!(pc.run(&["show", id])["items"][0]["text"], "");
    }
    fs::write(&path, "").unwrap();
    drop(watch);
    let after = pc.ids();
    assert_eq!(after.len(), before.len() + 1);
    let empty = after.difference(&before).next().unwrap();
    assert_eq!(pc.run(&["show", empty])["items"][0]["text"], "");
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
        let list = ["watch", "upgrade-list", env!("CARGO_BIN_EXE_kakikake")];
        assert_eq!(pc.detached(&list, 1)["error"]["code"], "io_error");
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
    let log = pc.run(&["watch", "logs", "-n", "2"]);
    assert_eq!(log["items"][0]["event"], "scan_failed");
    assert_eq!(log["items"][0]["code"], "access_denied");
    assert_eq!(log["items"][1]["final_scan_complete"], false);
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
    assert_eq!(
        pc.run(&["watch", "logs", "-n", "2"])["items"][0]["incomplete"],
        true
    );
    drop(writer);
    drop(watch);
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.ids().len(), 1);
}

#[test]
fn watch_packs_queued_versions_and_reports_the_logical_count() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("試験端末B");
    let first = a.create("一.md", "初稿");
    let next = a.append(&first, "追記");
    let other = a.create("二.md", "別の原本");
    let _watch = Watch::start(&a);
    eventually(|| {
        a.run(&["watch", "logs"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["event"] == "sync_finished" && i["sent"] == 3)
    });
    assert_eq!(f.paths().len(), 2);
    assert_eq!(b.run(&["sync"])["received"], 3);
    b.assert_text("一.md", &next, "初稿\n追記");
    b.assert_text("二.md", &other, "別の原本");
    assert_eq!(b.run(&["show", &first])["items"][0]["text"], "初稿");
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
    for pc in [&a, &b] {
        eventually(|| {
            let log = pc.run(&["watch", "logs"]);
            let items = log["items"].as_array().unwrap();
            items
                .iter()
                .any(|i| i["event"] == "sync_finished" && i["sent"] == 1)
                && items.iter().any(|i| {
                    i["event"] == "sync_finished" && i["received"] == 1 && i["applied"] == 1
                })
        });
    }
}
