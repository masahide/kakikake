use super::{Fixture, Pc, Watch, eventually};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

fn directory(pc: &Pc) -> PathBuf {
    fs::read_dir(pc.home.join("vaults-v1"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|dir| dir.join("ledger.db").is_file())
        .unwrap()
}

#[test]
fn history_is_local_bounded_and_explains_replaced_files_without_names_or_contents() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let dir = directory(&pc);
    assert_eq!(pc.run(&["watch", "logs"])["items"], serde_json::json!([]));
    assert!(!dir.join("watch.key").exists());
    pc.fails(&["watch", "logs", "-n", "10001"], "", 2, "invalid_argument");
    let filename = "private-watch-test.md";
    let path = pc.root.join(filename);
    fs::write(&path, "before-watch-test").unwrap();
    pc.run(&["scan"]);
    // 置換で解放された元の inode が別の検査対象に再利用されないよう、
    // 独立した2ファイルを両方作ってから Vim などの置換保存を再現する。
    let new = tmp.path().join("replacement");
    fs::write(&new, "after-watch-test").unwrap();
    fs::write(pc.root.join("secret.md"), "TEST_WITHHOLD_escaped").unwrap();
    fs::rename(new, &path).unwrap();
    drop(Watch::start(&pc));

    let history = pc.detached(&["watch", "logs"], 0);
    let items = history["items"].as_array().unwrap();
    assert_eq!(history["action"], "logs");
    assert_eq!(items[0]["event"], "started");
    assert_eq!(items[1]["trigger"], "startup");
    assert!(items[1]["replacement_blocked"].is_array());
    assert_eq!(items[1]["network"], "unconfigured");
    assert_eq!(items[1]["identity_unknown"], 1);
    assert_eq!(items[1]["content_withheld"], 1);
    assert_eq!(items[1]["held"], 2);
    assert!(items.iter().all(|i| i["at"].is_string()));
    let last = items.last().unwrap();
    assert_eq!(last["event"], "stopped");
    assert_eq!(last["final_scan_complete"], true);
    assert_eq!(
        pc.run(&["watch", "logs", "--lines", "1"])["items"][0],
        *last
    );
    assert_eq!(
        pc.run(&["watch", "logs", "-n", "0"])["items"],
        serde_json::json!([])
    );

    let output = pc.command().args(["watch", "logs"]).output().unwrap();
    assert!(output.status.success() && output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("identity_unknown") && text.contains("status"));
    assert!(text.contains("自動記録を停止") && text.contains("content_withheld"));
    for value in [
        filename,
        "secret.md",
        "before-watch-test",
        "after-watch-test",
        "TEST_WITHHOLD",
        "手元のPC",
        "作業ノート",
    ] {
        assert!(!text.contains(value) && !history.to_string().contains(value));
    }
    assert_eq!(fs::read_to_string(path).unwrap(), "after-watch-test");
    assert_eq!(fs::read_dir(&pc.root).unwrap().count(), 2);
    let db = rusqlite::Connection::open(dir.join("ledger.db")).unwrap();
    let sealed: Vec<u8> = db
        .query_row("SELECT sealed FROM watch_log WHERE seq=2", [], |r| r.get(0))
        .unwrap();
    assert!(sealed.starts_with(b"KKG1"));
    assert!(!String::from_utf8_lossy(&sealed).contains("identity_unknown"));
}

#[test]
fn successful_sync_still_reports_an_unsent_replacement() {
    let f = Fixture::new();
    let pc = f.init();
    let name = "private-note.md";
    pc.create(name, "before-replacement");
    assert_eq!(pc.run(&["sync"])["sent"], 1);
    let next = pc.root.join("next.tmp");
    fs::write(&next, "after-replacement").unwrap();
    fs::rename(next, pc.root.join(name)).unwrap();

    let watch = Watch::start(&pc);
    eventually(|| {
        pc.run(&["watch", "logs"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| {
                e["event"] == "sync_finished"
                    && e["sent"] == 0
                    && e["unsent"]["identity_unknown"] == 1
                    && e["next_step"] == "kakikake status"
            })
    });
    drop(watch);
    let status = pc.run(&["status"]);
    assert!(status["last_sync_success"].is_string());
    assert_eq!(status["unsent"]["identity_unknown"], 1);
    assert_eq!(pc.run(&["sync"])["unsent"], status["unsent"]);
    let path = pc.cli(&["status", "--path", name], "", 1);
    let working = &path["working_copy"];
    assert_eq!(working["reason"], "identity_unknown");
    assert_eq!(working["unsent"], true);
    let step = working["next_step"].as_str().unwrap();
    assert!(step.contains("--same --preview") && step.contains("--separate --preview"));
    assert!(path["cloud"].is_null());

    let logs = pc.run(&["watch", "logs"]).to_string();
    let out = pc.command().args(["watch", "logs"]).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.lines().any(|line| line.contains("通信成功")
        && line.contains("保留のため未送信")
        && line.contains("identity_unknown")
        && line.contains("kakikake status")));
    for value in [
        name,
        "after-replacement",
        "同期先.git",
        working["hold_id"].as_str().unwrap(),
    ] {
        assert!(!text.contains(value) && !logs.contains(value));
    }
}

#[test]
fn unavailable_log_key_does_not_stop_capture_or_replace_the_key() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    drop(Watch::start(&pc));
    let dir = directory(&pc);
    let key = dir.join("watch.key");
    let saved = dir.join("saved.key");
    fs::rename(&key, &saved).unwrap();
    let watch = Watch::start(&pc);
    fs::write(pc.root.join("note.md"), "ログを保存できない間の編集").unwrap();
    eventually(|| pc.ids().len() == 1);
    assert!(!key.exists());
    fs::rename(saved, key).unwrap();
    drop(watch);
    let log = pc.run(&["watch", "logs"]);
    let items = log["items"].as_array().unwrap();
    assert_eq!(items[0]["event"], "started");
    assert!(
        items
            .iter()
            .any(|e| e["event"] == "log_gap" && e["missed"].as_u64().unwrap() >= 2)
    );
    assert_eq!(items.last().unwrap()["event"], "stopped");
}

struct Follower {
    process: Child,
    lines: mpsc::Receiver<String>,
}

impl Follower {
    fn start(pc: &Pc, args: &[&str]) -> Self {
        let mut process = pc
            .command()
            .args(["watch", "logs"])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(process.stdout.take().unwrap());
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self { process, lines }
    }

    fn next(&self) -> String {
        self.lines
            .recv_timeout(Duration::from_secs(15))
            .expect("ログのリアルタイム表示")
    }

    fn item(&self) -> Value {
        let mut result: Value = serde_json::from_str(&self.next()).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        result["items"][0].take()
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn follow_flushes_while_running_and_keeps_its_position_across_restarts() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    drop(Watch::start(&pc));
    let follow = Follower::start(&pc, &["--follow", "-n", "1", "--json"]);
    let first = follow.item();
    assert_eq!(first["event"], "stopped");
    let mut seq = first["seq"].as_u64().unwrap();
    for value in ["初稿", "再開して追記"] {
        let watch = Watch::start(&pc);
        assert_eq!(pc.run(&["watch", "status"])["running"], true);
        fs::write(pc.root.join("note.md"), value).unwrap();
        let mut started = false;
        let mut captured = false;
        for _ in 0..60 {
            let entry = follow.item();
            seq += 1;
            assert_eq!(entry["seq"], seq);
            started |= entry["event"] == "started";
            if entry["recorded"] == 1 {
                captured = true;
                break;
            }
        }
        assert!(started && captured);
        drop(watch);
        let end = pc.run(&["watch", "logs", "-n", "1"])["items"][0].clone();
        assert_eq!(end["event"], "stopped");
        while seq < end["seq"].as_u64().unwrap() {
            let entry = follow.item();
            seq += 1;
            assert_eq!(entry["seq"], seq);
            if entry["event"] == "stopped" {
                assert_eq!(entry, end);
            }
        }
    }
}

#[test]
fn follow_can_skip_existing_lines_and_detach_without_stopping_the_watcher() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let _guard = Watch::start(&pc);
    let follow = Follower::start(&pc, &["-f", "-n", "0"]);
    assert!(follow.next().contains("定期"));
    drop(follow);
    assert_eq!(pc.run(&["watch", "status"])["running"], true);
}

#[test]
fn failed_auto_sync_reports_the_backoff_then_recovers_without_manual_sync() {
    let f = Fixture::new();
    let pc = f.init();
    let unavailable = f.remote.with_extension("offline");
    fs::rename(&f.remote, &unavailable).unwrap();
    let _guard = Watch::start(&pc);
    fs::write(pc.root.join("offline.md"), "手元で記録").unwrap();
    eventually(|| {
        let data = pc.run(&["watch", "logs"]);
        assert!(!data.to_string().contains("同期先.git"));
        data["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["event"] == "sync_failed" && i["retry_secs"] == 2 && i["code"].is_string())
    });
    fs::rename(&unavailable, &f.remote).unwrap();
    eventually(|| {
        let data = pc.run(&["watch", "logs"]);
        data["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["event"] == "sync_finished" && i["sent"] == 1 && i["incomplete"] == false)
    });
    assert!(f.paths().iter().all(|path| !path.contains("watch")));
}
