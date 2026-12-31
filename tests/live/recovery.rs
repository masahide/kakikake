//! 出力は既存の作業領域や同期先から独立し、復元先では同期を始めない。
use super::support::{Fixture, Pc};
use std::{fs, path::Path};

#[path = "recovery/working.rs"]
mod working;

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn export_preserves_bytes_and_history_without_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let name = "本文/メモ.md";
    let old = pc.create(name, "原文");
    let current = pc.append(&old, "追記");
    let image = [0x89, 0xff, 0, 0x1a, 42];
    fs::write(pc.root.join("図.png"), image).unwrap();
    pc.run(&["scan"]);
    let out = tmp.path().join("移行先");
    let args = ["vault", "export", "--to", path(&out), "--history"];
    let plan = pc.run(&[&args[..], &["--preview"]].concat());
    assert!(!out.exists());
    assert_eq!(plan["items"].as_array().unwrap().len(), 3);
    let data = pc.confirm(&args);
    assert_eq!(data["items"], plan["items"]);
    assert_eq!(fs::read(out.join("図.png")).unwrap(), image);
    assert_eq!(fs::read(out.join(name)).unwrap(), "原文\n追記".as_bytes());
    assert_eq!(
        fs::read(out.join(format!(".history/{old}/{name}"))).unwrap(),
        "原文".as_bytes()
    );
    let index = fs::read_to_string(out.join(".history/index.json")).unwrap();
    assert!(index.contains(&current) && index.contains(&old));
    pc.fails(&args, "", 6, "already_exists");
    pc.assert_text(name, &current, "原文\n追記");
    let one = tmp.path().join("以前.md");
    pc.run(&["restore", &old, "--to", path(&one)]);
    pc.fails(
        &["restore", &current, "--to", path(&one)],
        "",
        6,
        "already_exists",
    );
    assert_eq!(fs::read(one).unwrap(), "原文".as_bytes());
}

#[test]
fn output_refuses_other_vaults_stale_previews_and_existing_destinations() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let id = pc.create("元.md", "初稿");
    let sibling = tmp.path().join("別");
    pc.run(&["vault", "init", path(&sibling), "--device", "別"]);
    for parent in [&pc.root, &sibling, &pc.home, &pc.home.join("vaults-v1")] {
        let out = parent.join("出力");
        pc.fails(
            &["vault", "export", "--to", path(&out), "--preview"],
            "",
            2,
            "invalid_argument",
        );
        pc.fails(
            &["restore", &id, "--to", path(&out)],
            "",
            2,
            "invalid_argument",
        );
        pc.fails(
            &[
                "backup",
                "create",
                "--to",
                path(&tmp.path().join("保管")),
                "--key-file",
                path(&out),
                "--preview",
            ],
            "",
            2,
            "invalid_argument",
        );
        assert!(!out.exists());
    }
    let out = tmp.path().join("旧案");
    let other = tmp.path().join("宛先変更");
    let ticket = pc.run(&["vault", "export", "--to", path(&out), "--preview"]);
    let token = ticket["confirmation_id"].as_str().unwrap();
    pc.fails(
        &["vault", "export", "--to", path(&other), "--confirm", token],
        "",
        5,
        "confirmation_required",
    );
    pc.append(&id, "追記");
    pc.fails(
        &["vault", "export", "--to", path(&out), "--confirm", token],
        "",
        5,
        "confirmation_required",
    );
    assert!(!out.exists() && !other.exists());
    fs::create_dir(&out).unwrap();
    pc.fails(
        &["vault", "export", "--to", path(&out), "--preview"],
        "",
        6,
        "already_exists",
    );
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
}

#[test]
fn withheld_head_never_falls_back_to_old_visible_version() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let old = pc.create("限定.md", "旧バージョン");
    let visible = pc.create("通常.md", "読める");
    fs::write(pc.root.join("限定.md"), "TEST_WITHHOLD").unwrap();
    pc.run(&["scan"]);
    let out = tmp.path().join("手元");
    let args = ["vault", "export", "--to", path(&out)];
    let plan = pc.run(&[&args[..], &["--preview"]].concat());
    assert_eq!(plan["complete"], false);
    let data = pc.cli(
        &[
            &args[..],
            &["--confirm", plan["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        8,
    );
    assert_eq!(data["omissions"]["content_withheld"], 1);
    assert_eq!(data["items"][0]["ref"], visible);
    for marker in ["TEST_WITHHOLD", "限定.md", &old] {
        assert!(!data.to_string().contains(marker));
    }
    assert!(!out.join("限定.md").exists());
    assert_eq!(fs::read_to_string(out.join("通常.md")).unwrap(), "読める");
}

#[test]
fn detached_backup_restores_without_registration_and_detects_a_missing_body() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let old = pc.create("原本.md", "最初の文");
    pc.append(&old, "追記");
    let backup = tmp.path().join("控え");
    let key = tmp.path().join("復元用.kr");
    let restored = tmp.path().join("復元先");
    pc.confirm(&[
        "backup",
        "create",
        "--to",
        path(&backup),
        "--key-file",
        path(&key),
        "--history",
    ]);
    assert!(!backup.join("原本.md").exists());
    for entry in fs::read_dir(&backup).unwrap() {
        let data = fs::read(entry.unwrap().path()).unwrap();
        assert!(data.starts_with(b"KKG1"));
        assert!(
            !data
                .windows("最初の文".len())
                .any(|s| s == "最初の文".as_bytes())
        );
    }
    let tmp2 = tempfile::tempdir().unwrap();
    let fresh = Pc::local(&tmp2);
    let verify = [
        "backup",
        "verify",
        "--from",
        path(&backup),
        "--key-file",
        path(&key),
    ];
    assert_eq!(fresh.detached(&verify, 0)["complete"], true);
    let restore = [
        "restore",
        "--from",
        path(&backup),
        "--key-file",
        path(&key),
        "--to",
        path(&restored),
    ];
    assert_eq!(fresh.detached(&restore, 0)["sync_started"], false);
    assert_eq!(
        fs::read_to_string(restored.join("原本.md")).unwrap(),
        "最初の文\n追記"
    );
    assert!(!fresh.home.exists());
    fs::remove_file(backup.join(format!("{old}-0.kk"))).unwrap();
    assert_eq!(
        fresh.detached(&verify, 8)["omissions"]["backup_unreadable"],
        1
    );
    let partial = tmp.path().join("一部");
    let result = fresh.detached(&[&restore[..5], &["--to", path(&partial)]].concat(), 8);
    assert_eq!(result["complete"], false);
    assert!(!partial.exists());
    assert_eq!(result["restored"], false);
}

#[test]
fn history_backup_includes_deleted_files_while_plaintext_export_requires_opt_in() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let before = pc.create("旧稿.md", "初稿");
    let last = pc.append(&before, "最終稿");
    fs::remove_file(pc.root.join("旧稿.md")).unwrap();
    pc.run(&["scan"]);
    let status = pc.run(&["status"]);
    let hold = status["holds"][0]["hold_id"].as_str().unwrap();
    pc.confirm(&["sync", "resolve", hold, "--delete"]);
    let plain = tmp.path().join("通常");
    let result = pc.confirm(&["vault", "export", "--to", path(&plain), "--history"]);
    assert_eq!(result["include"]["deleted"], false);
    assert_eq!(result["items"].as_array().unwrap().len(), 0);
    let backup = tmp.path().join("履歴");
    let key = tmp.path().join("履歴.kr");
    let out = tmp.path().join("復元");
    let args = [
        "backup",
        "create",
        "--to",
        path(&backup),
        "--history",
        "--key-file",
        path(&key),
    ];
    let plan = pc.run(&[&args[..], &["--preview"]].concat());
    assert_eq!(plan["include"]["deleted"], true);
    let created = pc.confirm(&args);
    let verified = pc.detached(
        &[
            "backup",
            "verify",
            "--from",
            path(&backup),
            "--key-file",
            path(&key),
        ],
        0,
    );
    let restored = pc.detached(
        &[
            "restore",
            "--from",
            path(&backup),
            "--key-file",
            path(&key),
            "--to",
            path(&out),
        ],
        0,
    );
    for response in [&plan, &created, &verified, &restored] {
        assert_eq!(response["include"]["history"], true);
        assert_eq!(response["include"]["deleted"], true);
        assert_eq!(response["items"].as_array().unwrap().len(), 2);
        assert_eq!(response["complete"], true);
    }
    for (id, body) in [(before, "初稿"), (last, "初稿\n最終稿")] {
        assert_eq!(
            fs::read_to_string(out.join(format!(".history/{id}/旧稿.md"))).unwrap(),
            body
        );
    }
    assert!(!out.join("旧稿.md").exists());
    assert!(!pc.root.join("旧稿.md").exists());
}

#[test]
fn read_only_restore_from_git_does_not_publish_or_register() {
    let f = Fixture::new();
    let pc = f.init();
    let old = pc.create("メモ.md", "送信分");
    pc.run(&["sync"]);
    pc.append(&old, "未送信");
    let tip = f.tip();
    let fresh = f.pc("未参加");
    let out = fresh.root.with_file_name("読み出し先");
    let args = [
        "restore",
        "--from",
        "cloud",
        "--git",
        path(&f.remote),
        "--key-file",
        path(&f.key),
        "--to",
        path(&out),
    ];
    let data = fresh.detached(&args, 0);
    assert_eq!(data["sync_started"], false);
    assert_eq!(data["items"][0]["ref"], old);
    assert_eq!(fs::read_to_string(out.join("メモ.md")).unwrap(), "送信分");
    assert_eq!(f.tip(), tip);
    fresh.fails(&["status"], "", 2, "invalid_argument");
}
