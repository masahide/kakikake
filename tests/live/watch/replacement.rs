use super::{Fixture, Pc, Watch, eventually};
use serde_json::json;
use std::fs;

const NOTE: &str = "note.md";

fn replace(pc: &Pc, body: &str) {
    // 元の実体が存在する間に、同じディレクトリに別の実体を作る。
    let temp = pc.root.join("save.tmp");
    fs::write(&temp, body).unwrap();
    fs::rename(temp, pc.root.join(NOTE)).unwrap();
}

// 既に進行中の同期を数えず、この時点から照合・通信した結果を確認する。
fn expect_no_upload(pc: &Pc) {
    let last = pc.run(&["watch", "logs", "-n", "1"]);
    let seq = last["items"][0]["seq"].as_u64().unwrap();
    eventually(|| {
        let log = pc.run(&["watch", "logs"]);
        let mut events = log["items"]
            .as_array()
            .unwrap()
            .iter()
            .skip_while(|e| e["seq"].as_u64().unwrap() <= seq || e["event"] != "sync_started");
        events.any(|e| {
            if e["event"] != "sync_finished" {
                return false;
            }
            assert_eq!(e["sent"], 0);
            e["incomplete"] == false
        })
    });
}

#[test]
fn same_path_replacements_reach_a_peer_by_default_until_held() {
    exercise_replacements(replace);
}

#[test]
fn a_burst_of_replacement_notifications_sends_the_final_text_once() {
    let f = Fixture::new();
    let pc = f.init();
    let first = pc.create(NOTE, "初稿");
    pc.run(&["sync"]);
    let peer = f.join("試験端末B");
    let _local = Watch::start(&pc);
    let _peer = Watch::start(&peer);
    for n in 0..12 {
        replace(&pc, &format!("連続保存 {n}"));
    }
    eventually(|| {
        pc.run(&["watch", "logs"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["trigger"] == "notification")
    });
    eventually(|| fs::read_to_string(peer.root.join(NOTE)).as_deref().ok() == Some("連続保存 11"));
    assert_eq!(pc.run(&["status"])["holds"], json!([]));
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    let current = pc.run(&["status", "--path", NOTE]);
    let entry = pc.run(&["show", current["ref"].as_str().unwrap()]);
    assert_eq!(entry["items"][0]["text"], "連続保存 11");
    assert_eq!(entry["items"][0]["previous_refs"], json!([first]));
    assert_eq!(pc.ids().len(), 2);
    assert_eq!(pc.ids(), peer.ids());
}

#[test]
fn a_replacement_while_stopped_and_its_next_edit_stay_pending_across_restarts() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "初稿");
    drop(Watch::start(&pc));
    replace(&pc, "停止中の保存");
    let watch = Watch::start(&pc);
    let status = pc.run(&["status"]);
    assert!(
        pc.run(&["watch", "logs"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["replacement_blocked"] == json!(["observation_gap"]))
    );
    let hold = &status["holds"][0];
    assert_eq!(hold["reason"], "identity_unknown");
    let file = hold["hold_id"].as_str().unwrap();
    replace(&pc, "再開後の保存");
    drop(watch);
    drop(Watch::start(&pc));
    assert_eq!(pc.ids(), [first].into());
    let pending = pc.run(&["sync", "resolve", file, "--same", "--preview"]);
    assert_eq!(pending["candidates"], 2);
    pc.confirm(&["sync", "resolve", file, "--same"]);
    assert_eq!(pc.ids().len(), 3);
}

#[test]
#[ignore = "PATH に Vim がある環境で実行"]
fn vim_replacement_saves_reach_a_peer_by_default_until_held() {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    use std::process::{Command, Stdio};

    exercise_replacements(|pc, body| {
        let path = pc.root.join(NOTE);
        #[cfg(unix)]
        let before = fs::metadata(&path).unwrap().ino();
        // 試験専用の Vim だけに指定。/tmp 内でもバックアップ経由で実体を置き換える。
        let lines = json!(body.lines().collect::<Vec<_>>());
        let result = Command::new("vim")
            .current_dir(&pc.root)
            .stdin(Stdio::null())
            .args([
                "-Nu",
                "NONE",
                "-i",
                "NONE",
                "-n",
                "-es",
                "--cmd",
                "set encoding=utf-8",
            ])
            .args([
                "-c",
                "set backupcopy=no writebackup nobackup backupdir=. backupskip=",
            ])
            .args(["-c", "set binary noendofline", "-c", "%delete _"])
            .arg("-c")
            .arg(format!("call setline(1, {lines})"))
            .args(["-c", "wq", NOTE])
            .status()
            .unwrap();
        assert!(result.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
        #[cfg(unix)]
        assert_ne!(fs::metadata(path).unwrap().ino(), before);
    });
}

fn exercise_replacements(save: fn(&Pc, &str)) {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "初稿");
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    b.assert_text(NOTE, &first, "初稿");
    let _local = Watch::start(&a);
    let _peer = Watch::start(&b);

    save(&a, "初稿");
    expect_no_upload(&a);
    assert_eq!(a.run(&["status", "--path", NOTE])["ref"], first);
    assert_eq!(a.ids(), [first.clone()].into());

    let mut parent = first.clone();
    for body in ["初稿\n追記", "初稿\n追記\n続き", "全文を書き換え"] {
        save(&a, body);
        eventually(|| fs::read_to_string(b.root.join(NOTE)).as_deref().ok() == Some(body));
        let current = a.run(&["status", "--path", NOTE]);
        let child = current["ref"].as_str().unwrap();
        assert_eq!(b.run(&["status", "--path", NOTE])["ref"], child);
        for pc in [&a, &b] {
            let entry = pc.run(&["show", child]);
            assert_eq!(entry["items"][0]["text"], body);
            assert_eq!(entry["items"][0]["previous_refs"], json!([parent]));
        }
        parent = child.to_owned();
    }
    for pc in [&a, &b] {
        assert_eq!(pc.run(&["scan"])["recorded"], 0);
        let log = pc.run(&["log", "--file", &first]);
        assert_eq!(log["items"].as_array().unwrap().len(), 4);
        assert_eq!(pc.ids().len(), 4);
    }

    a.confirm(&["replacement", "hold", "--path", NOTE]);
    save(&a, "保留設定後");
    eventually(|| a.run(&["status"])["holds"][0]["reason"] == "identity_unknown");
    expect_no_upload(&a);
    assert_eq!(a.ids(), b.ids());
    b.assert_text(NOTE, &parent, "全文を書き換え");
}
