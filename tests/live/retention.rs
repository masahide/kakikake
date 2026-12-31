//! 日数が経過しただけでは変更しない。試験では明示指定した0日を起点の境界に使う。
use super::support::{Fixture, Pc};
use serde_json::{Value, json};
use std::fs;

const LOCAL: &[&str] = &["vault", "prune", "--text-days", "0"];
const SHARED: &[&str] = &["vault", "prune", "--text-days", "0", "--shared"];

fn preview(pc: &Pc, args: &[&str]) -> Value {
    pc.run(&[args, &["--preview"]].concat())
}

fn assert_pruned(pc: &Pc, old: &str) {
    pc.fails(&["show", old], "", 3, "history_pruned");
    let path = pc.root.with_file_name("消した履歴.md");
    pc.fails(
        &["restore", old, "--to", path.to_str().unwrap()],
        "",
        3,
        "history_pruned",
    );
    assert!(!path.exists());
    assert_eq!(pc.run(&["status", old])["local"]["state"], "history_pruned");
    let found = pc.run(&["search", "行", "--history"]);
    assert!(
        found["coverage"]["exclusions"]
            .to_string()
            .contains("history_pruned")
    );
}

#[test]
fn preview_is_bound_to_retention_and_preserves_newest_attachment_and_protected_files() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("一.md", "一行目");
    let second = pc.append(&first, "二行目");
    let protected = pc.create("二.md", "保護対象の旧バージョン");
    fs::write(pc.root.join("二.md"), "TEST_WITHHOLD").unwrap();
    fs::write(pc.root.join("図.png"), b"old").unwrap();
    pc.run(&["scan"]);
    fs::write(pc.root.join("図.png"), b"new").unwrap();
    pc.run(&["scan"]);
    let report = pc.run(&["status"]);
    let storage = &report["storage"]["local"];
    assert!(storage["used_bytes"].as_u64().unwrap() > 0);
    assert!(storage["history_bytes"].as_u64().unwrap() >= 12);
    assert_eq!(storage["reclaimable_bytes"], 0);
    assert_eq!(report["storage"]["cloud"]["reclaimable_bytes"], Value::Null);
    assert_eq!(preview(&pc, &["vault", "prune"])["items"], json!([]));
    let plan = preview(&pc, LOCAL);
    let token = plan["confirmation_id"].as_str().unwrap();
    assert_eq!(plan["items"].as_array().unwrap().len(), 1);
    assert_eq!(plan["items"][0]["ref"], first);
    assert_eq!(plan["management_format_after"], 2);
    assert_eq!(pc.run(&["status"])["management_format"], 1);
    assert!(!plan.to_string().contains(&protected));
    pc.fails(
        &[LOCAL, &["--attachment-days", "0", "--confirm", token]].concat(),
        "",
        5,
        "confirmation_required",
    );
    pc.run(&["show", &first]);
    let current = pc.append(&second, "三行目");
    pc.fails(
        &[LOCAL, &["--confirm", token]].concat(),
        "",
        5,
        "confirmation_required",
    );
    assert_eq!(pc.confirm(LOCAL)["pruned"], 2);
    assert_eq!(pc.run(&["status"])["management_format"], 2);
    assert_pruned(&pc, &first);
    assert_pruned(&pc, &second);
    pc.assert_text("一.md", &current, "一行目\n二行目\n三行目");
    pc.run(&["show", &protected]);
    assert_eq!(
        pc.confirm(&[LOCAL, &["--attachment-days", "0"]].concat())["pruned"],
        1
    );
    assert_eq!(fs::read(pc.root.join("図.png")).unwrap(), b"new");
    assert_eq!(preview(&pc, LOCAL)["items"], json!([]));
    let out = tmp.path().join("保持分");
    let args = [
        "vault",
        "export",
        "--to",
        out.to_str().unwrap(),
        "--history",
    ];
    let plan = preview(&pc, &args);
    assert_eq!(plan["omissions"]["history_pruned"], 3);
    assert_eq!(plan["omissions"]["content_withheld"], 1);
    let result = pc.cli(
        &[
            &args[..],
            &["--confirm", plan["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        8,
    );
    assert_eq!(result["complete"], false);
    assert_eq!(fs::read(out.join("図.png")).unwrap(), b"new");
    assert_eq!(
        fs::read_to_string(out.join("一.md")).unwrap(),
        "一行目\n二行目\n三行目"
    );
    let index = fs::read_to_string(out.join(".history/index.json")).unwrap();
    for forbidden in [&first, &second, "TEST_WITHHOLD"] {
        assert!(!index.contains(forbidden));
    }
}

#[test]
fn unrecorded_edit_blocks_confirmation_and_a_held_file_is_never_a_candidate() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("一.md", "一行");
    pc.append(&first, "二行");
    let plan = preview(&pc, LOCAL);
    fs::write(pc.root.join("一.md"), "未記録の編集").unwrap();
    pc.fails(
        &[
            LOCAL,
            &["--confirm", plan["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        6,
        "stale_ref",
    );
    pc.run(&["show", &first]);
    assert_eq!(
        fs::read_to_string(pc.root.join("一.md")).unwrap(),
        "未記録の編集"
    );
    fs::remove_file(pc.root.join("一.md")).unwrap();
    pc.run(&["scan"]);
    assert_eq!(preview(&pc, LOCAL)["items"], json!([]));
}

#[test]
fn shared_preview_and_confirmation_require_sync_after_a_new_device_joins() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create("原稿.md", "一行");
    a.append(&first, "二行");
    a.run(&["sync"]);
    let _b = f.join("端末B");
    a.run(&["sync"]);
    let previous = preview(&a, SHARED);
    assert_eq!(previous["devices"].as_array().unwrap().len(), 2);
    let _c = f.join("端末C");
    let before = f.paths();
    for parameters in [
        vec!["--preview"],
        vec!["--confirm", previous["confirmation_id"].as_str().unwrap()],
        vec!["--preview"],
    ] {
        let result = a.cli(&[SHARED, &parameters].concat(), "", 5);
        assert_eq!(result["error"]["reason"], "shared_catalog_changed");
        assert_eq!(result["error"]["next"][0], "sync");
        assert!(
            result["error"]["message"]
                .as_str()
                .unwrap()
                .contains("sync")
        );
        assert!(result.get("confirmation_id").is_none());
    }
    a.run(&["show", &first]);
    assert_eq!(before, f.paths());
    a.run(&["sync"]);
    let updated = preview(&a, SHARED);
    assert_eq!(updated["devices"].as_array().unwrap().len(), 3);
    assert_eq!(a.confirm(SHARED)["pruned"], 1);
    assert_pruned(&a, &first);
}

#[test]
fn shared_prune_requires_receipts_and_never_redistributes_an_old_body() {
    let f = Fixture::new();
    let a = f.init();
    a.fails(&["vault", "prune", "--preview"], "", 5, "needs_input");
    let first = a.create("一.md", "一行");
    a.run(&["sync"]);
    let b = f.join("端末B");
    a.run(&["sync"]);
    let second = a.append(&first, "二行");
    assert_eq!(preview(&a, SHARED)["items"], json!([]));
    a.run(&["sync"]);
    assert_eq!(preview(&a, SHARED)["items"], json!([]));
    b.run(&["sync"]);
    a.run(&["sync"]);
    let plan = preview(&a, SHARED);
    assert_eq!(plan["items"][0]["ref"], first);
    assert_eq!(plan["cloud_reclaimable_bytes"], Value::Null);
    assert_eq!(plan["older_clients_can_sync"], false);
    assert_eq!(plan["sync_on_other_devices"], "next_connection");
    assert!(
        plan["devices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d == "端末B")
    );
    assert_eq!(plan["older_storage_may_remain"], true);
    let unconfirmed = b.create("保留.md", "一件");
    b.run(&["sync"]);
    a.fails(
        &[
            SHARED,
            &["--confirm", plan["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        5,
        "confirmation_required",
    );
    a.run(&["sync"]);
    b.run(&["sync"]);
    a.run(&["sync"]);
    let previous = f.paths();
    let offline = b.append(&second, "未送信の行");
    let result = a.confirm(SHARED);
    assert_eq!(result["pruned"], 1);
    assert_eq!(f.paths().len() + 1, previous.len());
    assert_pruned(&a, &first);
    assert_eq!(b.run(&["sync"])["sent"], 1);
    assert_pruned(&b, &first);
    b.assert_text("一.md", &offline, "一行\n二行\n未送信の行");
    let c = f.join("端末C");
    assert_pruned(&c, &first);
    c.assert_text("一.md", &offline, "一行\n二行\n未送信の行");
    c.assert_text("保留.md", &unconfirmed, "一件");
    assert_eq!(c.run(&["sync"])["sent"], 0);
    let d = f.pc("端末D");
    d.register(&f, "join", &["--exclude", "一.md"], 0);
    assert_pruned(&d, &first);
    let path = d.root.with_file_name("未受信.md");
    d.fails(
        &["restore", &offline, "--to", path.to_str().unwrap()],
        "",
        3,
        "not_downloaded",
    );
    assert!(!path.exists());
    let previous = f.paths();
    a.run(&["sync"]);
    a.confirm(&["vault", "purge", "--file", &offline]);
    b.run(&["sync"]);
    assert_eq!(f.paths().len() + 2, previous.len());
}
