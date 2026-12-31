use super::support::Fixture;
use std::{fs, os::windows::fs::OpenOptionsExt};

const NOTE: &str = "draft.md";

#[test]
fn renaming_or_restoring_excluded_bytes_requires_explicit_approval() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("端末B");
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    let first = a.create(NOTE, "非公開の文面");
    let moved = "移動先.md";
    fs::rename(a.root.join(NOTE), a.root.join(moved)).unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert!(b.ids().is_empty());
    // 再編集後に旧稿へ戻した場合も、直接の親だけで公開可否を判定しない。
    fs::write(a.root.join(moved), "公開する新稿").unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 1);
    fs::write(a.root.join(moved), "非公開の文面").unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 0);
    let current = a.run(&["search", "非公開の文面"])["items"][0]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(current, first);
    assert_eq!(a.run(&["status", &current])["cloud"]["state"], "excluded");
    assert_eq!(b.run(&["sync"])["received"], 1);
    assert_eq!(
        fs::read_to_string(b.root.join(moved)).unwrap(),
        "公開する新稿"
    );
    a.confirm(&["vault", "scope", "--send-current", &current]);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["received"], 1);
    b.assert_text(moved, &current, "非公開の文面");
    assert!(!b.ids().contains(&first));
}

#[test]
fn cancelling_a_candidate_does_not_publish_its_renamed_file() {
    let f = Fixture::new();
    let a = f.init();
    a.create(NOTE, "元の文面");
    a.run(&["sync"]);
    let b = f.join("端末B");
    fs::rename(a.root.join(NOTE), a.root.join("old.tmp")).unwrap();
    fs::write(a.root.join(NOTE), "未承認の候補").unwrap();
    assert_eq!(a.run(&["scan"])["held"], 1);
    let status = a.run(&["status"]);
    let file = status["holds"][0]["hold_id"].as_str().unwrap();
    fs::rename(a.root.join(NOTE), a.root.join("一時退避.tmp")).unwrap();
    a.confirm(&["sync", "resolve", file, "--cancel"]);
    let moved = "新しい名前.md";
    fs::rename(a.root.join("一時退避.tmp"), a.root.join(moved)).unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert_eq!(b.run(&["sync"])["received"], 0);
    assert!(!b.root.join(moved).exists());
    let found = a.run(&["search", "未承認の候補"]);
    let current = found["items"][0]["ref"].as_str().unwrap();
    a.confirm(&["vault", "scope", "--send-current", current]);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["received"], 1);
    b.assert_text(moved, current, "未承認の候補");
}

#[test]
fn only_the_explicitly_approved_current_version_leaves_exclusion() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("端末B");
    a.run(&["sync", "pause"]);
    let original = a.create(NOTE, "旧稿");
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    a.fails(
        &["vault", "scope", "--send-current", &original, "--preview"],
        "",
        5,
        "needs_input",
    );
    // 監視を起動せずに外部編集。範囲を戻す直前に旧設定で記録しなければならない。
    fs::write(a.root.join(NOTE), "最終稿").unwrap();
    a.confirm(&["vault", "scope", "--include", "DRAFT.md"]);
    let latest = a.run(&["search", "最終稿"])["items"][0]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    a.run(&["sync", "resume"]);
    for _ in 0..2 {
        assert_eq!(a.run(&["sync"])["sent"], 0);
        assert_eq!(b.run(&["sync"])["received"], 0);
        assert!(!b.root.join(NOTE).exists());
    }
    for id in [&original, &latest] {
        assert_eq!(a.run(&["status", id])["cloud"]["state"], "excluded");
    }
    a.fails(
        &["vault", "scope", "--send-current", &original, "--preview"],
        "",
        6,
        "stale_ref",
    );
    let offer = a.run(&["vault", "scope", "--send-current", &latest, "--preview"]);
    let token = offer["confirmation_id"].as_str().unwrap();
    fs::write(a.root.join(NOTE), "追加の編集").unwrap();
    a.fails(
        &[
            "vault",
            "scope",
            "--send-current",
            &latest,
            "--confirm",
            token,
        ],
        "",
        6,
        "stale_ref",
    );
    fs::write(a.root.join(NOTE), "最終稿").unwrap();
    let confirmed = a.confirm(&["vault", "scope", "--send-current", &latest]);
    assert_eq!(confirmed["cloud"]["state"], "pending");
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["received"], 1);
    b.assert_text(NOTE, &latest, "最終稿");
    assert_eq!(b.ids(), [latest].into());
    assert_eq!(a.run(&["status", &original])["cloud"]["state"], "excluded");
}

#[test]
fn recreating_an_excluded_revision_by_appending_is_still_private() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "原稿");
    a.run(&["sync"]);
    let b = f.join("端末B");
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    let hidden = a.append(&first, "下書き");
    a.confirm(&["vault", "scope", "--include", NOTE]);
    fs::write(a.root.join(NOTE), "原稿").unwrap();
    a.run(&["scan"]);
    let reverted = a.run(&["search", "原稿"])["items"][0]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    let plan = a.run(&["add", "--to", &reverted, "下書き", "--preview"]);
    assert_eq!(plan["holds"], serde_json::json!(["excluded"]));
    let current = a.append(&reverted, "下書き");
    assert_ne!(current, hidden);
    assert_eq!(a.run(&["status", &current])["cloud"]["state"], "excluded");
    a.run(&["sync"]);
    b.run(&["sync"]);
    assert!(!b.ids().contains(&current));
    assert!(!b.ids().contains(&hidden));
    assert_eq!(fs::read_to_string(b.root.join(NOTE)).unwrap(), "原稿");
}

#[test]
fn prepared_append_does_not_resume_after_scope_changed() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("端末B");
    a.confirm(&["vault", "scope", "--exclude", NOTE]);
    let id = a.create(NOTE, "対象外の原文");
    let ticket = a.run(&["add", "--to", &id, "追記", "--preview"]);
    let args = [
        "add",
        "--to",
        &id,
        "追記",
        "--confirm",
        ticket["confirmation_id"].as_str().unwrap(),
        "--request-id",
        "blocked-plan",
    ];
    // 読み取りは可能だが、書き込みの排他が取れない状態を作る。
    let held = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(a.root.join(NOTE))
        .unwrap();
    a.fails(&args, "", 1, "io_error");
    drop(held);
    a.confirm(&["vault", "scope", "--include", NOTE]);
    a.fails(&args, "", 6, "stale_ref");
    assert_eq!(a.run(&["sync"])["sent"], 0);
    b.run(&["sync"]);
    assert!(!b.root.join(NOTE).exists());
    a.assert_text(NOTE, &id, "対象外の原文");
}

#[test]
fn unconfirmed_replacement_never_bypasses_a_distribution_stop_by_renaming() {
    let f = Fixture::new();
    let a = f.init();
    let id = a.create(NOTE, "配布済み");
    a.run(&["sync"]);
    let b = f.join("端末B");
    b.run(&["sync", "pause"]);
    fs::write(b.root.join("uncommitted.tmp"), "保留する原本").unwrap();
    fs::rename(b.root.join("uncommitted.tmp"), b.root.join(NOTE)).unwrap();
    assert_eq!(b.run(&["scan"])["held"], 1);
    fs::rename(b.root.join(NOTE), b.root.join("other.md")).unwrap();
    a.confirm(&["vault", "purge", "--file", &id]);
    assert_eq!(b.run(&["sync", "resume"])["sent"], 0);
    assert_eq!(b.run(&["sync"])["sent"], 0);
    assert_eq!(
        fs::read_to_string(b.root.join("other.md")).unwrap(),
        "保留する原本"
    );
    let c = f.join("端末C");
    assert!(c.ids().is_empty());
    assert_eq!(f.paths(), ["head"]);
}
