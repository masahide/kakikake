//! 置換保存を承認した後も、自動で結び付けたり配布したりできない場合。
use super::support::{Fixture, Pc, hold_file};
use serde_json::json;
use std::fs;

const NOTE: &str = "note.md";

fn approved(pc: &Pc, path: &str) -> String {
    let first = pc.create(path, "初稿");
    pc.confirm(&["replacement", "allow", "--path", path]);
    first
}

fn replace(pc: &Pc, text: &str) {
    let temp = pc.root.join("save.tmp");
    fs::write(&temp, text).unwrap();
    fs::rename(temp, pc.root.join(NOTE)).unwrap();
}

#[test]
fn original_under_another_name_prevents_continuation_even_outside_tracked_formats() {
    // a.md は note.md より先に走査される。先に改名として確定してはいけない。
    for alias in ["old.tmp", "a.md"] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        let first = approved(&pc, NOTE);
        fs::rename(pc.root.join(NOTE), pc.root.join(alias)).unwrap();
        fs::write(pc.root.join(NOTE), "別の原本").unwrap();
        for _ in 0..2 {
            assert_eq!(pc.run(&["scan"])["recorded"], 0);
        }
        assert_eq!(pc.ids(), [first.clone()].into());
        assert!(
            pc.run(&["status"])["holds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["reason"] == "identity_unknown" || h["reason"] == "identity_conflict")
        );
        pc.assert_text(alias, &first, "初稿");
        assert_eq!(fs::read_to_string(pc.root.join(NOTE)).unwrap(), "別の原本");
    }
}

#[test]
fn a_link_at_the_old_path_cannot_turn_the_original_into_an_unrelated_move() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = approved(&pc, NOTE);
    let original = pc.root.join(NOTE);
    fs::rename(&original, pc.root.join("a.md")).unwrap();
    fs::write(&original, "未確認").unwrap();
    let alias = tmp.path().join("link.md");
    fs::hard_link(&original, &alias).unwrap();
    assert_eq!(pc.cli(&["scan"], "", 8)["recorded"], 0);
    fs::remove_file(alias).unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.ids(), [first].into());
    assert_eq!(pc.run(&["status"])["unsent"]["identity_conflict"], 1);
}

#[test]
fn swapping_two_approved_originals_preserves_both_histories() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = approved(&pc, NOTE);
    let second = pc.create("other.md", "別の文書");
    pc.confirm(&["replacement", "allow", "--path", "other.md"]);
    let a = pc.root.join(NOTE);
    let b = pc.root.join("other.md");
    let stage = pc.root.join("swap.tmp");
    fs::rename(&a, &stage).unwrap();
    fs::rename(&b, &a).unwrap();
    fs::rename(&stage, &b).unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    let status = pc.run(&["status"]);
    let collisions = status["holds"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["reason"] == "identity_conflict")
        .count();
    assert_eq!(collisions, 2);
    pc.assert_text("other.md", &first, "初稿");
    pc.assert_text(NOTE, &second, "別の文書");
    assert_eq!(pc.ids(), [first, second].into());
}

#[test]
fn replacing_the_parent_directory_invalidates_the_location() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = "notes/note.md";
    let first = approved(&pc, path);
    // 旧親を Vault の外に退避し、別名実体の検出だけでは判定できない状況を作る。
    fs::rename(pc.root.join("notes"), tmp.path().join("old")).unwrap();
    fs::create_dir(pc.root.join("notes")).unwrap();
    fs::write(pc.root.join(path), "同じ名前の別の原本").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(
        pc.run(&["status"])["holds"][0]["reason"],
        "identity_unknown"
    );
    assert_eq!(pc.ids(), [first].into());
}

#[test]
fn unreadable_or_linked_sibling_blocks_automatic_continuation() {
    for link in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        let first = approved(&pc, NOTE);
        let other = pc.create("z.md", "別の文書");
        let sibling = pc.root.join("z.md");
        let alias = tmp.path().join("alias.md");
        let lock = if link {
            fs::hard_link(&sibling, &alias).unwrap();
            None
        } else {
            Some(hold_file(&sibling, false))
        };
        replace(&pc, "未確認の保存");
        // 最後のファイルで読み取りに失敗しても、先に見た置換は確定しない。
        assert_eq!(pc.cli(&["scan"], "", 8)["recorded"], 0);
        drop(lock);
        if link {
            fs::remove_file(alias).unwrap();
        }
        assert_eq!(pc.run(&["scan"])["recorded"], 0);
        assert_eq!(
            pc.run(&["status"])["holds"][0]["reason"],
            "identity_unknown"
        );
        assert_eq!(pc.ids(), [first, other].into());
    }
}

#[test]
fn a_confirmed_deletion_does_not_authorize_recreation() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    approved(&pc, NOTE);
    fs::remove_file(pc.root.join(NOTE)).unwrap();
    pc.run(&["scan"]);
    let status = pc.run(&["status"]);
    let hold = &status["holds"][0];
    assert_eq!(hold["reason"], "deletion_pending");
    let file = hold["hold_id"].as_str().unwrap();
    pc.confirm(&["sync", "resolve", file, "--delete"]);
    let before = pc.ids();
    fs::write(pc.root.join(NOTE), "再作成").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    let status = pc.run(&["status"]);
    assert_eq!(status["holds"][0]["hold_id"], file);
    assert_eq!(status["holds"][0]["reason"], "identity_unknown");
    assert_eq!(pc.ids(), before);
}

#[test]
fn replacement_after_distribution_stops_is_quarantined() {
    let f = Fixture::new();
    let a = f.init();
    let original = approved(&a, NOTE);
    a.run(&["sync"]);
    let stopped = a.confirm(&["vault", "purge", "--file", &original]);
    replace(&a, "配布停止後の変更");
    assert_eq!(a.run(&["sync"])["sent"], 0);
    let status = a.run(&["status"]);
    assert_eq!(
        status["quarantines"][0]["quarantine_id"],
        stopped["file_id"]
    );
    assert!(a.ids().is_empty());
    assert_eq!(f.paths(), ["head"]);
}

#[test]
fn restoring_excluded_bytes_or_replacing_with_detected_content_never_sends_them() {
    let f = Fixture::new();
    let a = f.init();
    let first = approved(&a, NOTE);
    a.run(&["sync"]);
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    fs::write(a.root.join(NOTE), "対象外の原稿").unwrap();
    a.confirm(&["vault", "scope", "--include", NOTE]);
    fs::write(a.root.join(NOTE), "公開する原稿").unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 1);
    let public = a.run(&["status", "--path", NOTE])["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    replace(&a, "対象外の原稿");
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert_eq!(
        a.run(&["status", "--path", NOTE])["cloud"]["state"],
        "excluded"
    );
    replace(&a, "TEST_WITHHOLD");
    assert_eq!(a.run(&["sync"])["sent"], 0);
    let status = a.run(&["status"]);
    assert_eq!(status["scans"][0]["kind"], "test");
    assert!(!status.to_string().contains("TEST_WITHHOLD"));
    let b = f.join("試験端末B");
    b.assert_text(NOTE, &public, "公開する原稿");
    assert_eq!(b.ids(), [first, public].into());
}

#[test]
fn approved_offline_replacement_branches_from_the_working_version() {
    let f = Fixture::new();
    let a = f.init();
    let first = approved(&a, NOTE);
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    assert_eq!(b.run(&["replacement", "list"])["rules"], json!([]));
    a.run(&["sync", "pause"]);
    let remote = b.append(&first, "相手の追記");
    b.run(&["sync"]);
    replace(&a, "手元で書き換え");
    assert_eq!(a.run(&["scan"])["recorded"], 1);
    let local = a.run(&["status", "--path", NOTE])["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(a.run(&["sync", "resume"])["conflicts"], 1);
    assert_eq!(b.run(&["sync"])["conflicts"], 1);
    a.assert_text(NOTE, &local, "手元で書き換え");
    b.assert_text(NOTE, &remote, "初稿\n相手の追記");
    let mut heads = [local, remote];
    heads.sort();
    for pc in [&a, &b] {
        assert_eq!(
            pc.run(&["status"])["conflicts"][0]["current_refs"],
            json!(heads)
        );
        for head in &heads {
            assert_eq!(
                pc.run(&["show", head])["items"][0]["previous_refs"],
                json!([first])
            );
        }
    }
}
