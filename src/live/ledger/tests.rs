//! SQLite の接続ごとの制約で保存障害を起こす。OS の空き容量や権限は変更しない。
use super::*;
use crate::cli::{live::Add, run};
use std::{env, process::Command};

fn isolated(test: impl FnOnce(&Path)) {
    // テストランナーの他の試験と KAKIKAKE_HOME を共有しない。
    if env::var_os("KAKIKAKE_TEST_DB_CHILD").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .arg("--exact")
            .arg(std::thread::current().name().unwrap())
            .current_dir(temp.path())
            .env("KAKIKAKE_TEST_DB_CHILD", "1")
            .env("KAKIKAKE_HOME", temp.path().join("state"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let base = env::current_dir().unwrap();
    assert_eq!(env::var_os("KAKIKAKE_HOME").unwrap(), base.join("state"));
    let root = base.join("work");
    let init = run(vec![
        "vault".into(),
        "init".into(),
        root.clone().into_os_string(),
        "--device".into(),
        "A".into(),
    ]);
    assert_eq!(init.code, 0);
    disk::write(root.join("メモ.md"), "保存済み").unwrap();
    assert_eq!(Vault::open(&root).unwrap().scan().unwrap().captured, 1);
    test(&root);
    let db = Vault::open(&root).unwrap().db;
    let integrity: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
}

fn append(v: &mut Vault, text: &str) -> Result<crate::cli::Output> {
    v.add(
        Add {
            to: Some(v.state.versions[0].h.id.clone()),
            new: None,
            text: Some(text.into()),
            stdin: false,
            preview: false,
            confirm: None,
            request_id: Some("same-request".into()),
        },
        None,
        true,
    )
}

fn restrict_pages(v: &Vault) {
    let before: i64 =
        v.db.query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
    let max: i64 =
        v.db.query_row("PRAGMA max_page_count=1", [], |r| r.get(0))
            .unwrap();
    assert_eq!(max, before);
    let failure =
        v.db.execute("INSERT INTO body VALUES ('test',zeroblob(65536))", [])
            .unwrap_err();
    assert_eq!(
        failure.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DiskFull)
    );
}

#[test]
fn join_command_uses_registered_destination_and_quotes_target_arguments() {
    isolated(|root| {
        let invoke = |args: &[&str]| {
            let mut command = vec![
                "--vault".into(),
                root.as_os_str().to_owned(),
                "vault".into(),
                "join-command".into(),
            ];
            command.extend(args.iter().map(std::ffi::OsString::from));
            run(command)
        };
        assert_eq!(
            invoke(&["notes", "--device", "Mac", "--key-file", "notes.recovery"]).code,
            5,
        );
        let url = "git@github.com:example/notes.git#trial-0123456789abcdef0123456789abcdef";
        let mut vault = Vault::open(root).unwrap();
        vault.state.settings.remote = Some(super::super::storage::Remote::Git(url.into()));
        vault.save().unwrap();
        drop(vault);

        let args = [
            "new notes;$(exit 42)",
            "--device",
            "Laptop",
            "--key-file",
            "O'Neil.recovery",
        ];
        let both = invoke(&args);
        assert_eq!(both.code, 0, "{}", both.stderr);
        let start = format!("kakikake vault join --device='Laptop' --git='{url}' --private");
        let windows = format!("{start} --key-file='O''Neil.recovery' -- 'new notes;$(exit 42)'");
        let mac_linux =
            format!("{start} --key-file='O'\\''Neil.recovery' -- 'new notes;$(exit 42)'");
        assert_eq!(
            both.stdout,
            format!("Windows (PowerShell 7)\n{windows}\n\nMac / Linux (bash / zsh)\n{mac_linux}\n"),
        );
        let json = invoke(&[args.as_slice(), &["--json"]].concat());
        assert_eq!(json.code, 0);
        let out: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
        assert_eq!(out["join_commands"]["windows"], windows);
        assert_eq!(out["join_commands"]["mac_linux"], mac_linux);

        let powershell = invoke(&[
            "notes",
            "--shell",
            "powershell",
            "--device",
            "Family’s PC",
            "--op-account",
            "A".repeat(26).as_str(),
            "--op-vault",
            "b".repeat(26).as_str(),
            "--op-document",
            "c".repeat(26).as_str(),
            "--op-exe",
            r"C:\Program Files\1Password CLI\op.exe",
            "--json",
        ]);
        assert_eq!(powershell.code, 0, "{}", powershell.stderr);
        let out: serde_json::Value = serde_json::from_str(&powershell.stdout).unwrap();
        assert_eq!(
            out["join_command"],
            format!(
                "kakikake vault join --device='Family’’s PC' --git='{url}' --private --op-account='{}' --op-vault='{}' --op-document='{}' --op-exe='C:\\Program Files\\1Password CLI\\op.exe' -- 'notes'",
                "A".repeat(26),
                "b".repeat(26),
                "c".repeat(26)
            ),
        );
        let invalid = invoke(&["notes", "--device", "Mac", "--key-file", "two\nlines"]);
        assert_eq!(invalid.code, 2);
        assert!(invalid.stdout.is_empty());
    });
}

#[test]
fn provisional_outputs_are_not_readable_or_retained_if_a_later_item_fails() {
    use super::super::destination::{Destination, NOTICE};
    isolated(|root| {
        let base = root.parent().unwrap();
        let existing = base.join("保全.md");
        disk::write(&existing, "既存").unwrap();
        let dest = Destination::new(&base.join("不完全")).unwrap();
        let result = dest.write_tree(|tree| {
            tree.write("一.md", "最初".as_bytes())?;
            tree.write("次/二.md", "次".as_bytes())?;
            assert!(disk::read(dest.path.join("一.md")).is_err());
            Err(Error::Corrupt)
        });
        assert!(matches!(result, Err(Error::Corrupt)));
        assert!(dest.path.join(NOTICE).is_file());
        assert!(!dest.path.join("一.md").exists());
        assert!(!dest.path.join("次/二.md").exists());
        assert_eq!(disk::read_to_string(&existing).unwrap(), "既存");
        let next = Destination::new(&base.join("再開")).unwrap();
        next.write_tree(|tree| tree.write("一.md", "最初".as_bytes()))
            .unwrap();
        assert!(!next.path.join(NOTICE).exists());
        assert_eq!(
            disk::read_to_string(next.path.join("一.md")).unwrap(),
            "最初"
        );
        assert!(!disk::read_dir(base).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".kakikake-")
        }));
    });
}

#[test]
fn sqlite_full_before_append_leaves_original_and_allows_one_retry() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        restrict_pages(&v);
        let text = "追加".repeat(16384);
        assert!(matches!(append(&mut v, &text), Err(Error::Io)));
        drop(v);
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.state.versions.len(), 1);
        assert!(v.state.writes.is_empty());
        assert_eq!(
            disk::read(root.join("メモ.md")).unwrap(),
            "保存済み".as_bytes()
        );
        assert_eq!(append(&mut v, &text).unwrap().code, 0);
        drop(v);
        let mut v = Vault::open(root).unwrap();
        let response = append(&mut v, &text).unwrap();
        let data: serde_json::Value = serde_json::from_str(&response.stdout).unwrap();
        assert_eq!(data["replayed"], true);
        assert_eq!(v.state.versions.len(), 2);
        assert_eq!(
            disk::read_to_string(root.join("メモ.md")).unwrap(),
            format!("保存済み\n{text}")
        );
    });
}

#[test]
fn failed_capture_is_unrecorded_until_a_successful_rescan() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        let old = v.state.versions[0].h.clone();
        let file = root.join("メモ.md");
        let edited = "編集".repeat(16384);
        disk::write(&file, edited.as_bytes()).unwrap();
        restrict_pages(&v);
        assert!(matches!(v.scan(), Err(Error::Io)));
        drop(v);
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.state.versions.len(), 1);
        assert_eq!(v.bytes(&old).unwrap(), "保存済み".as_bytes());
        assert_eq!(disk::read_to_string(&file).unwrap(), edited);
        assert!(matches!(
            v.check_binding(&v.state.bindings[&old.file]),
            Err(Error::Stale)
        ));
        v.db.execute_batch("PRAGMA query_only=ON").unwrap();
        assert!(matches!(v.scan(), Err(Error::Io)));
        drop(v);
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.scan().unwrap().captured, 1);
        assert_eq!(v.scan().unwrap().captured, 0);
        assert_eq!(v.state.versions.len(), 2);
        assert_eq!(v.bytes(&v.state.versions[1].h).unwrap(), edited.as_bytes());
    });
}

#[test]
fn failed_commit_after_flush_finishes_once_without_another_write() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        // 追記予約と書き込み開始の2回は通し、原本を検証した直後の確定だけを拒否する。
        v.db.execute_batch(
            "
            CREATE TEMP TABLE attempts(n INTEGER);
            INSERT INTO attempts VALUES(0);
            CREATE TEMP TRIGGER fail_finish BEFORE UPDATE ON state BEGIN
              UPDATE attempts SET n=n+1;
              SELECT CASE WHEN (SELECT n FROM attempts)=3 THEN RAISE(ABORT,'test') END;
            END;",
        )
        .unwrap();
        assert!(matches!(append(&mut v, "追加"), Err(Error::InDoubt)));
        drop(v);
        let file = root.join("メモ.md");
        assert_eq!(disk::read_to_string(&file).unwrap(), "保存済み\n追加");
        let timestamp = disk::metadata(&file).unwrap().modified().unwrap();
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.state.writes["same-request"].step, Step::Writing);
        assert_eq!(v.state.versions.len(), 1);
        v.recover().unwrap();
        let response = append(&mut v, "追加").unwrap();
        let data: serde_json::Value = serde_json::from_str(&response.stdout).unwrap();
        assert_eq!(data["replayed"], true);
        assert_eq!(v.state.versions.len(), 2);
        assert_eq!(v.state.writes["same-request"].step, Step::Done);
        assert_eq!(
            disk::metadata(&file).unwrap().modified().unwrap(),
            timestamp
        );
        assert_eq!(disk::read_to_string(file).unwrap(), "保存済み\n追加");
    });
}

#[test]
fn failed_state_update_rolls_back_insertions_and_removals_together_with_state() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        let old = v.state.versions[0].h.clone();
        let new = id().unwrap();
        let old_epoch = v.state.epoch.clone();
        v.state.epoch = id().unwrap();
        v.db.execute_batch("CREATE TEMP TRIGGER refuse BEFORE UPDATE ON state BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        assert!(matches!(
            v.store(&[(&new, b"pending")], &[&old.id]),
            Err(Error::Io)
        ));
        drop(v);
        let v = Vault::open(root).unwrap();
        assert_eq!(v.state.epoch, old_epoch);
        assert_eq!(v.bytes(&old).unwrap(), "保存済み".as_bytes());
        assert!(!v.has_body(&new).unwrap());
    });
}

#[test]
fn state_requires_parent_ids_replacement_policy_and_registration_status() {
    isolated(|root| {
        let v = Vault::open(root).unwrap();
        let state = serde_json::to_value(&v.state).unwrap();
        let mut missing = state.clone();
        for binding in missing["bindings"].as_object_mut().unwrap().values_mut() {
            binding.as_object_mut().unwrap().remove("parent_id");
        }
        assert!(serde_json::from_value::<State>(missing).is_err());
        assert_eq!(state.get("op_registration"), Some(&serde_json::Value::Null));
        for field in ["replacement_holds", "op_registration"] {
            let mut missing = state.clone();
            missing.as_object_mut().unwrap().remove(field).unwrap();
            assert!(serde_json::from_value::<State>(missing).is_err());
        }
    });
}

#[test]
fn a_modify_notification_can_cover_a_replacement_and_an_in_place_edit() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        disk::write(root.join("edit.md"), "初稿").unwrap();
        assert_eq!(v.scan().unwrap().captured, 1);
        disk::write(root.join("edit.md"), "上書き").unwrap();
        disk::write(root.join("save.tmp"), "置換").unwrap();
        disk::rename(root.join("save.tmp"), root.join("メモ.md")).unwrap();
        let stats = v
            .modified(
                vec!["edit.md".into(), "メモ.md".into()],
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(stats.captured, 2);
        assert_eq!(stats.held, 0);
        assert_eq!(v.scan().unwrap().captured, 0);
        assert_eq!(v.state.versions.len(), 4);
    });
}

#[test]
fn a_scan_during_a_notification_gap_cannot_promote_a_replacement() {
    isolated(|root| {
        let v = Vault::open(root).unwrap();
        let old = v.state.versions[0].h.clone();
        drop(v);
        disk::write(root.join("save.tmp"), "通知の欠落中").unwrap();
        disk::rename(root.join("save.tmp"), root.join(&old.path)).unwrap();
        let output = crate::cli::dispatch(
            vec!["scan".into()],
            Some(super::super::Served {
                root,
                input: None,
                gap: &std::sync::atomic::AtomicBool::new(true),
            }),
            crate::cli::Language::Ja,
        );
        assert_eq!(output.code, 0);
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.scan().unwrap().identity_unknown, 1);
        assert_eq!(v.state.heads(&old.file), [old.id]);
    });
}

#[test]
fn interrupted_automatic_resolution_leaves_the_candidate_and_its_base_intact() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        let old = v.state.versions[0].h.clone();
        disk::write(root.join("save.tmp"), "変更後").unwrap();
        disk::rename(root.join("save.tmp"), root.join(&old.path)).unwrap();
        // 候補の永続化には成功し、昇格のトランザクションだけ失敗する。
        v.db.execute_batch(
            "
            CREATE TEMP TABLE attempts(n INTEGER);
            INSERT INTO attempts VALUES(0);
            CREATE TEMP TRIGGER fail_commit BEFORE UPDATE ON state BEGIN
              UPDATE attempts SET n=n+1;
              SELECT CASE WHEN (SELECT n FROM attempts)=2 THEN RAISE(ABORT,'test') END;
            END;",
        )
        .unwrap();
        assert!(matches!(v.scan(), Err(Error::Io)));
        drop(v);
        let mut v = Vault::open(root).unwrap();
        assert_eq!(v.scan().unwrap().captured, 0);
        assert_eq!(v.state.heads(&old.file), [old.id]);
        let held = &v.state.candidates[&old.file];
        assert_eq!(held.len(), 1);
        assert_eq!(v.raw(&held[0].id).unwrap(), "変更後".as_bytes());
    });
}
