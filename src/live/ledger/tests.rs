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
fn older_bindings_use_the_known_root_and_learn_subfolders_only_from_originals() {
    isolated(|root| {
        let mut v = Vault::open(root).unwrap();
        disk::create_dir(root.join("sub")).unwrap();
        disk::write(root.join("sub/known.md"), "初稿").unwrap();
        disk::write(root.join("sub/unknown.md"), "初稿").unwrap();
        assert_eq!(v.scan().unwrap().captured, 2);
        // 以前の履歴データベースには親 ID がなく、開発ビルドでは許可だけを保存していた。
        let mut old = serde_json::to_value(&v.state).unwrap();
        for binding in old["bindings"].as_object_mut().unwrap().values_mut() {
            binding.as_object_mut().unwrap().remove("parent_id");
        }
        old["replacements"] =
            serde_json::json!([{"path":"sub","file":null,"parent_id":"previous"}]);
        v.state = serde_json::from_value(old).unwrap();
        v.state.reindex().unwrap();
        assert!(v.state.replacement_holds.is_empty());
        for path in ["メモ.md", "sub/unknown.md"] {
            disk::write(root.join(path).with_extension("tmp"), "次稿").unwrap();
        }
        for path in ["メモ.md", "sub/unknown.md"] {
            disk::rename(root.join(path).with_extension("tmp"), root.join(path)).unwrap();
        }
        let stats = v.scan().unwrap();
        assert_eq!(stats.captured, 1);
        assert_eq!(stats.identity_unknown, 1);
        assert_eq!(
            v.state.candidates.values().next().unwrap()[0].path,
            "sub/unknown.md"
        );
        drop(v);
        let mut v = Vault::open(root).unwrap();
        disk::write(root.join("sub/save.tmp"), "次稿").unwrap();
        disk::rename(root.join("sub/save.tmp"), root.join("sub/known.md")).unwrap();
        assert_eq!(v.scan().unwrap().captured, 1);
        assert_eq!(v.scan().unwrap().identity_unknown, 1);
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
