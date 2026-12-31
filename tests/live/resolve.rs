//! 置換、削除、競合の解決試験。
use super::support::{Fixture, Pc};
use serde_json::json;
use std::fs;

const NOTE: &str = "原稿.md";

fn hold(pc: &Pc, reason: &str) -> String {
    pc.run(&["status"])["holds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["reason"] == reason)
        .expect("対応する保留")["hold_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn retire_working_copy(pc: &Pc) -> String {
    fs::rename(pc.root.join(NOTE), pc.root.join("退避.tmp")).unwrap();
    pc.run(&["scan"]);
    let file = hold(pc, "deletion_pending");
    pc.confirm(&["sync", "resolve", &file, "--delete"])["ref"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn missing_candidate_can_be_cancelled_but_never_implies_a_deletion() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "初稿");
    let original = pc.root.join(NOTE);
    let moved = pc.root.join("別名.md");
    fs::rename(&original, pc.root.join("旧稿.tmp")).unwrap();
    fs::write(&original, "候補").unwrap();
    pc.run(&["scan"]);
    let file = hold(&pc, "identity_unknown");
    fs::rename(&original, &moved).unwrap();
    pc.run(&["scan"]);
    let preview = ["sync", "resolve", &file, "--cancel", "--preview"];
    pc.fails(&preview, "", 6, "stale_ref");
    fs::rename(&moved, pc.root.join("候補.tmp")).unwrap();
    pc.run(&["scan"]);
    let offer = pc.run(&preview);
    let ticket = offer["confirmation_id"].as_str().unwrap();
    fs::write(&moved, "再作成").unwrap();
    pc.fails(
        &["sync", "resolve", &file, "--cancel", "--confirm", ticket],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(fs::read_to_string(&moved).unwrap(), "再作成");
    assert_eq!(hold(&pc, "identity_unknown"), file);
    fs::rename(&moved, pc.root.join("保全.tmp")).unwrap();
    let result = pc.confirm(&["sync", "resolve", &file, "--cancel"]);
    assert_eq!(result["deletion_pending"], true);
    assert_eq!(hold(&pc, "deletion_pending"), file);
    assert_eq!(pc.ids(), [first].into());
    pc.confirm(&["sync", "resolve", &file, "--delete"]);
    assert_eq!(pc.run(&["status"])["holds"], json!([]));
    assert!(!original.exists() && !moved.exists());
}

#[test]
fn empty_replacement_after_delete_is_a_new_appendable_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    pc.create(NOTE, "前");
    let deleted = retire_working_copy(&pc);
    fs::write(pc.root.join(NOTE), "").unwrap();
    pc.run(&["scan"]);
    let file = hold(&pc, "identity_unknown");
    let result = pc.confirm(&["sync", "resolve", &file, "--same"]);
    let created = result["ref"].as_str().unwrap();
    assert_ne!(created, deleted);
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.run(&["status", "--path", NOTE])["ref"], created);
    let next = pc.append(created, "新稿");
    pc.assert_text(NOTE, &next, "新稿");
}

#[test]
fn either_candidate_choice_rejects_a_replacement_after_preview() {
    for choice in ["--same", "--separate"] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        let first = pc.create(NOTE, "初稿");
        let path = pc.root.join(NOTE);
        fs::rename(&path, pc.root.join("旧.tmp")).unwrap();
        fs::write(&path, "同じ本文").unwrap();
        pc.run(&["scan"]);
        let file = hold(&pc, "identity_unknown");
        let offer = pc.run(&["sync", "resolve", &file, choice, "--preview"]);
        assert_eq!(offer["resolution"], choice.trim_start_matches("--"));
        fs::rename(&path, pc.root.join("候補.tmp")).unwrap();
        fs::write(&path, "同じ本文").unwrap();
        pc.fails(
            &[
                "sync",
                "resolve",
                &file,
                choice,
                "--confirm",
                offer["confirmation_id"].as_str().unwrap(),
            ],
            "",
            6,
            "stale_ref",
        );
        assert_eq!(pc.ids(), [first].into());
        assert_eq!(hold(&pc, "identity_unknown"), file);
        assert_eq!(fs::read_to_string(path).unwrap(), "同じ本文");
    }
}

#[test]
fn another_pcs_move_can_be_followed_without_overwriting_local_work() {
    let f = Fixture::new();
    let a = f.init();
    let origin = a.create(NOTE, "初稿");
    a.run(&["sync"]);
    let b = f.join("端末B");
    let destination = "改名後.md";
    fs::rename(a.root.join(NOTE), a.root.join(destination)).unwrap();
    fs::write(a.root.join(destination), "初稿\n移動して加筆").unwrap();
    a.run(&["sync"]);
    let moved = a.run(&["search", "移動して加筆"])["items"][0]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(b.run(&["sync"])["received"], 1);
    let file = hold(&b, "remote_move");
    assert!(!b.root.join(destination).exists());
    b.assert_text(NOTE, &origin, "初稿");
    assert_eq!(b.run(&["show", &moved])["items"][0]["path"], destination);

    // 移動は本人が実行。別の内容があればどちらも保全して確認を待つ。
    fs::rename(b.root.join(NOTE), b.root.join(destination)).unwrap();
    b.run(&["scan"]);
    b.run(&["sync"]);
    assert_eq!(hold(&b, "conflict"), file);
    assert_eq!(
        fs::read_to_string(b.root.join(destination)).unwrap(),
        "初稿"
    );
    let chosen = b.confirm(&["sync", "resolve", &file, "--use", &moved]);
    let adopted = chosen["ref"].as_str().unwrap();
    b.run(&["sync"]);
    a.run(&["sync"]);
    for pc in [&a, &b] {
        pc.assert_text(destination, adopted, "初稿\n移動して加筆");
        assert!(!pc.root.join(NOTE).exists());
        assert_eq!(pc.run(&["status"])["holds"], json!([]));
        let history = pc.run(&["search", "初稿", "--history"]);
        let refs = pc.run(&["log", "--file", adopted]);
        assert!(!history["items"].as_array().unwrap().is_empty());
        assert!(
            refs["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["ref"] == origin)
        );
    }
}

#[test]
fn fresh_peer_does_not_hold_or_create_a_deleted_file() {
    let f = Fixture::new();
    let a = f.init();
    a.create(NOTE, "最初の記録");
    retire_working_copy(&a);
    a.run(&["sync"]);
    let b = f.join("端末B");
    assert_eq!(b.run(&["sync"])["applied"], 0);
    assert_eq!(b.run(&["status"])["holds"], json!([]));
    assert!(!b.root.join(NOTE).exists());
}

#[test]
fn deletion_and_parallel_edit_can_be_resolved_on_the_deleting_pc() {
    let f = Fixture::new();
    let a = f.init();
    let start = a.create(NOTE, "起点");
    a.run(&["sync"]);
    let b = f.join("端末B");
    retire_working_copy(&a);
    let edit = b.append(&start, "追加");
    b.run(&["sync"]);
    a.run(&["sync"]);
    let file = hold(&a, "conflict");
    let preview = a.run(&["sync", "resolve", &file, "--use", &edit, "--preview"]);
    let path = a.root.join(NOTE);
    fs::write(&path, "外部の原本").unwrap();
    a.fails(
        &[
            "sync",
            "resolve",
            &file,
            "--use",
            &edit,
            "--confirm",
            preview["confirmation_id"].as_str().unwrap(),
        ],
        "",
        6,
        "already_exists",
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部の原本");
    fs::rename(path, a.root.join("外部.tmp")).unwrap();
    let done = a.confirm(&["sync", "resolve", &file, "--use", &edit]);
    let selected = done["ref"].as_str().unwrap();
    a.assert_text(NOTE, selected, "起点\n追加");
    let new = a.append(selected, "続き");
    a.run(&["sync"]);
    b.run(&["sync"]);
    b.assert_text(NOTE, &new, "起点\n追加\n続き");
}

#[test]
fn alias_of_an_excluded_parent_remains_private() {
    let f = Fixture::new();
    let a = f.init();
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    a.create(NOTE, "非公開の原本");
    let original = a.root.join(NOTE);
    fs::rename(&original, a.root.join("旧.tmp")).unwrap();
    fs::write(&original, "別のファイル").unwrap();
    a.run(&["scan"]);
    let file = hold(&a, "identity_unknown");
    a.confirm(&["sync", "resolve", &file, "--separate"]);
    let alias = "同期対象の場所.md";
    let p = a.run(&["sync", "resolve", &file, "--as", alias, "--preview"]);
    assert_eq!(p["private"], true);
    let result = a.confirm(&["sync", "resolve", &file, "--as", alias]);
    let reference = result["ref"].as_str().unwrap();
    a.assert_text(alias, reference, "非公開の原本");
    assert_eq!(a.run(&["status", reference])["cloud"]["state"], "excluded");
    a.confirm(&["vault", "scope", "--include", NOTE]);
    assert_eq!(a.run(&["sync"])["sent"], 0);
    let b = f.join("端末B");
    assert!(!b.root.join(alias).exists() && !b.root.join(NOTE).exists());
    assert!(b.ids().is_empty());
}

#[test]
fn choosing_a_private_offline_edit_never_publishes_it() {
    let f = Fixture::new();
    let a = f.init();
    let notes = [("選択.md", "--use"), ("手元.md", "--keep-local")];
    let bases = notes.map(|(path, _)| a.create(path, "起点"));
    a.run(&["sync"]);
    let b = f.join("端末B");
    for ((path, choice), base) in notes.into_iter().zip(bases) {
        a.confirm(&["vault", "scope", "--exclude", path]);
        let private = a.append(&base, "対象外の編集");
        a.confirm(&["vault", "scope", "--include", path]);
        let remote = b.append(&base, "同期する編集");
        b.run(&["sync"]);
        assert_eq!(a.run(&["sync"])["sent"], 0);
        let file = hold(&a, "conflict");
        let mut args = vec!["sync", "resolve", &file, choice];
        if choice == "--use" {
            args.push(&private);
        }
        let result = a.confirm(&args);
        let selected = result["ref"].as_str().unwrap();
        a.assert_text(path, selected, "起点\n対象外の編集");
        assert_eq!(a.run(&["status", selected])["cloud"]["state"], "excluded");
        assert_eq!(a.run(&["sync"])["sent"], 0);
        b.run(&["sync"]);
        b.assert_text(path, &remote, "起点\n同期する編集");
        assert!(!b.ids().contains(selected));
    }
}

#[test]
fn reclassifying_and_renaming_identical_bytes_keeps_the_original_detection() {
    for choice in ["--same", "--separate"] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        let held = pc.root.join("TEST_WITHHOLD_非表示.md");
        fs::write(&held, "同じ本文").unwrap();
        pc.run(&["scan"]);
        fs::rename(&held, pc.root.join("旧.tmp")).unwrap();
        fs::write(&held, "同じ本文").unwrap();
        pc.run(&["scan"]);
        fs::rename(&held, pc.root.join(NOTE)).unwrap();
        pc.run(&["scan"]);
        let file = hold(&pc, "identity_unknown");
        let result = pc.confirm(&["sync", "resolve", &file, choice]);
        let id = result["ref"].as_str().unwrap();
        let status = pc.run(&["status", id]);
        assert_eq!(status["cloud"]["state"], "held");
        assert!(status["path"].is_null());
        pc.fails(&["show", id], "", 4, "content_withheld");
    }
}

#[test]
fn repeated_replacement_bytes_do_not_lose_their_scope_protection() {
    let f = Fixture::new();
    let a = f.init();
    for (path, choice) in [("同一.md", "--same"), ("別物.md", "--separate")] {
        a.confirm(&["vault", "scope", "--exclude", path]);
        a.create(path, "対象外の原本");
        a.confirm(&["vault", "scope", "--include", path]);
        let original = a.root.join(path);
        fs::rename(&original, a.root.join(format!("{path}.tmp"))).unwrap();
        fs::write(&original, "対象外の原本").unwrap();
        a.run(&["scan"]);
        let file = hold(&a, "identity_unknown");
        let result = a.confirm(&["sync", "resolve", &file, choice]);
        let id = result["ref"].as_str().unwrap();
        assert_eq!(a.run(&["status", id])["cloud"]["state"], "excluded");
    }
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert!(f.join("端末B").ids().is_empty());
}
