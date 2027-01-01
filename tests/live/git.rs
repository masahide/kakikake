//! 端末別の NTFS 管理領域と一時 bare で双方向同期を確認する。
use super::support::Fixture;
#[cfg(windows)]
use super::support::Pc;
use serde_json::json;
use std::{collections::BTreeSet, fs};

const NOTE: &str = "調査/旅の計画.md";

#[test]
fn setup_adds_only_the_sync_branch_to_an_existing_repository() {
    for with_readme in [false, true] {
        let f = Fixture::new();
        let git = |args: &[&str]| String::from_utf8(f.git(args)).unwrap().trim().to_owned();
        if with_readme {
            let blob = git(&["hash-object", "-w", "--stdin"]);
            git(&[
                "update-index",
                "--add",
                "--cacheinfo",
                "100644",
                &blob,
                "README.md",
            ]);
        }
        let tree = git(&["write-tree"]);
        let initial = git(&[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.org",
            "commit-tree",
            &tree,
            "-m",
            "Initial commit",
        ]);
        git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(&["update-ref", "refs/heads/main", &initial]);
        if with_readme {
            git(&["update-ref", "refs/tags/keep", &initial]);
        }
        let existing = git(&["show-ref"]);
        let setup = |device, action: &str| {
            let pc = f.pc(device);
            pc.detached(
                &[
                    "setup",
                    action,
                    pc.root.to_str().unwrap(),
                    "--git",
                    f.remote.to_str().unwrap(),
                    "--key-file",
                    f.key.to_str().unwrap(),
                    "--non-interactive",
                ],
                0,
            )
        };
        let created = setup("A", "init");
        assert_eq!(created["status"], "ready");
        assert_eq!(setup("B", "join")["vault_id"], created["vault_id"]);
        let refs = git(&["show-ref"]);
        assert_eq!(git(&["rev-parse", "HEAD"]), initial);
        assert_eq!(
            refs.lines()
                .filter(|line| !line.ends_with(" refs/heads/kakikake-v1"))
                .collect::<Vec<_>>()
                .join("\n"),
            existing
        );
        assert!(!f.paths().contains(&"README.md".to_owned()));
    }
}

#[cfg(windows)]
fn pad_cache_path(pc: &mut Pc, length: usize) {
    use std::os::windows::ffi::OsStrExt;

    let cache = pc
        .home
        .join("vaults-v1")
        .join("0".repeat(64))
        .join("cache.git");
    let extra = length.saturating_sub(cache.as_os_str().encode_wide().count());
    pc.home.as_mut_os_string().push("長".repeat(extra));
}

#[test]
#[cfg(windows)]
fn long_git_cache_allows_join_and_round_trip() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "最初のバージョン");
    assert_eq!(a.run(&["sync"])["sent"], 1);

    // 既知の失敗例と同じ 205 文字以上にして、pack の絶対パスを MAX_PATH より長くする。
    let mut b = f.pc("試験端末B");
    pad_cache_path(&mut b, 205);
    b.register(&f, "join", &[], 0);
    b.assert_text(NOTE, &first, "最初のバージョン");
    b.run(&["sync", "pause"]);
    let second = b.append(&first, "参加側の追記");
    assert_eq!(b.run(&["status", &second])["cloud"]["state"], "pending");
    assert_eq!(b.run(&["sync", "resume"])["sent"], 1);
    assert_eq!(a.run(&["sync"])["applied"], 1);
    a.assert_text(NOTE, &second, "最初のバージョン\n参加側の追記");
    let third = a.append(&second, "作成側の返信");
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["applied"], 1);
    b.assert_text(NOTE, &third, "最初のバージョン\n参加側の追記\n作成側の返信");
    assert_eq!(a.ids(), b.ids());
}

#[test]
#[cfg(windows)]
fn management_path_limit_precedes_registration_and_key_export() {
    let f = Fixture::new();
    let mut a = f.pc("作成側");
    a.root.push("新規");
    // 非BMP文字も含め、台帳の初期化に必要な -journal と終端の境界を確認する。
    a.home.as_mut_os_string().push("📒");
    let short = a.home.clone();
    for length in [252, 260, 340] {
        a.home = short.clone();
        pad_cache_path(&mut a, length);
        check_path_error(&a, &f, "init");
        assert!(!a.root.try_exists().unwrap());
        assert!(!f.key.try_exists().unwrap());
    }
    a.home = short;
    pad_cache_path(&mut a, 251);
    a.register(&f, "init", &[], 0);
    assert!(f.key.is_file());
}

#[cfg(windows)]
fn check_path_error(pc: &Pc, f: &Fixture, action: &str) {
    let result = pc.register(f, action, &[], 1);
    let err = &result["error"];
    assert_eq!(err["code"], "io_error");
    assert_eq!(err["reason"], "management_path_too_long");
    let message = err["message"].as_str().unwrap();
    for word in [
        "データフォルダ",
        "長すぎ",
        "作業ファイル",
        "同期キー",
        "未送信",
        "短い",
        "KAKIKAKE_HOME",
    ] {
        assert!(message.contains(word));
    }
    assert!(!message.contains("長長"));
    assert!(!pc.home.try_exists().unwrap());
}

#[test]
#[cfg(windows)]
fn management_path_limit_distinguishes_local_and_git_with_verbatim_paths() {
    let f = Fixture::new();
    let mut a = f.pc("拡張表記");
    let base = a.root.parent().unwrap().canonicalize().unwrap();
    a.home = base.join("管理");
    // 拡張表記で台帳が作れても、Git の作業ディレクトリには長すぎる。
    pad_cache_path(&mut a, 260);
    check_path_error(&a, &f, "init");
    assert!(!f.key.try_exists().unwrap());
    a.local_init(&[], 0);
}

#[test]
fn short_management_folder_io_failure_does_not_blame_length() {
    let mut f = Fixture::new();
    f.key.push("存在しない親/控え.kr");
    let a = f.pc("短い場所");
    let result = a.register(&f, "init", &[], 1);
    assert_eq!(result["error"]["code"], "io_error");
    assert!(result["error"].get("reason").is_none());
    assert!(!f.key.try_exists().unwrap());
}

#[test]
#[cfg(windows)]
fn management_path_limit_preserves_pending_edits_and_original_key_on_join() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "送信済み");
    a.run(&["sync"]);
    let pending = a.append(&first, "手元の追記");
    let tip = f.tip();
    let key_time = fs::metadata(&f.key).unwrap().modified().unwrap();
    let mut b = f.pc("参加側");
    let short = b.home.clone();
    for length in [252, 260, 340] {
        b.home = short.clone();
        pad_cache_path(&mut b, length);
        let duplicate = b.register(&f, "init", &[], 6);
        assert_eq!(duplicate["error"]["code"], "already_exists");
        check_path_error(&b, &f, "join");
        assert!(fs::read_dir(&b.root).unwrap().next().is_none());
        assert_eq!(fs::metadata(&f.key).unwrap().modified().unwrap(), key_time);
        assert_eq!(f.tip(), tip);
    }
    a.assert_text(NOTE, &pending, "送信済み\n手元の追記");
    assert_eq!(a.run(&["status", &pending])["cloud"]["state"], "pending");
    b.home = short;
    pad_cache_path(&mut b, 251);
    b.register(&f, "join", &[], 0);
    b.assert_text(NOTE, &first, "送信済み");
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["applied"], 1);
    b.assert_text(NOTE, &pending, "送信済み\n手元の追記");
}

#[test]
fn joining_editing_and_receipts_are_separate_steps() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "月曜の計画");
    assert_eq!(a.run(&["sync"])["sent"], 1);
    let b = f.join("試験端末B");
    b.assert_text(NOTE, &first, "月曜の計画");
    assert_eq!(b.ids(), BTreeSet::from([first.clone()]));
    let next = b.append(&first, "火曜の追記");
    assert_eq!(b.run(&["sync"])["sent"], 1);
    b.assert_peer(&next, &a, "unconfirmed");
    assert_eq!(fs::read_to_string(a.root.join(NOTE)).unwrap(), "月曜の計画");
    let receive = a.run(&["sync"]);
    assert_eq!(receive["received"], 1);
    assert_eq!(receive["applied"], 1);
    a.assert_text(NOTE, &next, "月曜の計画\n火曜の追記");
    a.assert_peer(&first, &b, "received");
    let published = f.tip();
    assert_eq!(b.run(&["sync"])["received"], 0);
    b.assert_peer(&next, &a, "received");
    assert_eq!(f.tip(), published, "確認済みの状態でコミットを増やさない");
    assert!(!a.root.join(".git").exists() && !b.root.join(".git").exists());
}

#[test]
fn divergent_offline_edits_require_an_explicit_merge() {
    let f = Fixture::new();
    let a = f.init();
    let base = a.create(NOTE, "起点");
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    b.run(&["sync", "pause"]);
    let left = a.append(&base, "東");
    let right = b.append(&base, "西");
    b.fails(&["sync"], "", 7, "sync_paused");
    a.run(&["sync"]);
    assert_eq!(b.run(&["sync", "resume"])["conflicts"], 1);
    assert_eq!(a.run(&["sync"])["conflicts"], 1);
    a.assert_text(NOTE, &left, "起点\n東");
    b.assert_text(NOTE, &right, "起点\n西");
    assert_eq!(
        a.ids(),
        BTreeSet::from([base.clone(), left.clone(), right.clone()])
    );
    assert_eq!(a.ids(), b.ids());
    a.fails(
        &["add", "--to", &left, "--stdin"],
        "勝手に追記しない",
        6,
        "conflict",
    );
    let status = a.run(&["status"]);
    let conflict = &status["conflicts"][0];
    let id = conflict["conflict_id"].as_str().unwrap();
    let mut refs = [left.clone(), right];
    refs.sort();
    assert_eq!(conflict["current_refs"], json!(refs));
    let hits = a.run(&["search", "起点"]);
    let comparison = a.run(&["show", &base, "--compare", "current"]);
    for (result, field) in [(&hits, "ref"), (&comparison, "compare_ref")] {
        let rows = result["items"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let mut found: Vec<_> = rows
            .iter()
            .map(|row| row[field].as_str().unwrap())
            .collect();
        found.sort_unstable();
        assert_eq!(found, refs);
    }
    let merged = "起点\n東と西を巡る";
    let preview = a.input(&["sync", "resolve", id, "--stdin", "--preview"], merged);
    assert_eq!(preview["heads"], json!(refs));
    a.assert_text(NOTE, &left, "起点\n東");
    let ticket = preview["confirmation_id"].as_str().unwrap();
    a.fails(
        &["sync", "resolve", id, "--stdin", "--confirm", ticket],
        "確認した内容とは別の案",
        5,
        "confirmation_required",
    );
    a.assert_text(NOTE, &left, "起点\n東");
    let done = a.input(
        &["sync", "resolve", id, "--stdin", "--confirm", ticket],
        merged,
    );
    let reference = done["ref"].as_str().unwrap();
    assert_eq!(done["resolved"], true);
    a.assert_text(NOTE, reference, merged);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert_eq!(b.run(&["sync"])["applied"], 1);
    b.assert_text(NOTE, reference, merged);
    assert_eq!(b.run(&["status"])["conflicts"], json!([]));
    assert_eq!(b.ids().len(), 4);
}

#[test]
fn identical_concurrent_results_share_one_append_target() {
    let f = Fixture::new();
    let a = f.init();
    let base = a.create(NOTE, "予定");
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    let left = a.append(&base, "集合");
    let right = b.append(&base, "集合");
    assert_ne!(left, right);
    a.run(&["sync"]);
    assert_eq!(b.run(&["sync"])["conflicts"], 0);
    assert_eq!(a.run(&["sync"])["conflicts"], 0);
    let representative = left.min(right);
    for pc in [&a, &b] {
        let current = pc.run(&["status", "--path", NOTE]);
        assert_eq!(current["working_copy"]["state"], "matched");
        assert_eq!(current["ref"], representative);
        assert_eq!(pc.ids().len(), 3, "同じ結果の出典も残す");
    }
    let next = a.append(&representative, "解散");
    a.run(&["sync"]);
    assert_eq!(b.run(&["sync"])["conflicts"], 0);
    b.assert_text(NOTE, &next, "予定\n集合\n解散");
}

#[test]
fn excluded_join_waits_for_inclusion_before_receiving_or_acknowledging() {
    let f = Fixture::new();
    let a = f.init();
    let excluded = a.create(NOTE, "あとで取り込む");
    let included = a.create("一般.md", "公開対象");
    a.run(&["sync"]);
    let b = f.pc("試験端末B");
    let registration = b.register(&f, "join", &["--exclude", "調査"], 0);
    assert_eq!(registration["recorded"], 1);
    assert!(!b.root.join(NOTE).exists());
    b.assert_text("一般.md", &included, "公開対象");
    assert_eq!(
        b.run(&["status", &excluded])["local"]["state"],
        "not_downloaded"
    );
    b.fails(&["show", &excluded], "", 3, "not_downloaded");
    a.run(&["sync"]);
    a.assert_peer(&excluded, &b, "unconfirmed");
    a.assert_peer(&included, &b, "received");
    b.confirm(&["vault", "scope", "--include", "調査"]);
    let receive = b.run(&["sync"]);
    assert_eq!(receive["received"], 1);
    b.assert_text(NOTE, &excluded, "あとで取り込む");
    a.run(&["sync"]);
    a.assert_peer(&excluded, &b, "received");
}

#[test]
fn distinct_files_with_the_same_path_are_both_held_on_a_fresh_peer() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.join("試験端末B");
    let one = a.create(NOTE, "A の原本");
    let two = b.create(NOTE, "B の原本");
    a.run(&["sync"]);
    b.run(&["sync"]);
    a.run(&["sync"]);
    a.assert_text(NOTE, &one, "A の原本");
    b.assert_text(NOTE, &two, "B の原本");
    let c = f.join("試験端末C");
    assert!(!c.root.join(NOTE).exists(), "ID の順序で原本を選ばない");
    assert_eq!(c.ids(), BTreeSet::from([one.clone(), two.clone()]));
    assert_eq!(c.run(&["sync"])["applied"], 0);
    let status = c.run(&["status"]);
    let held = status["holds"].as_array().unwrap();
    assert_eq!(held.len(), 2);
    assert!(held.iter().all(|item| item["reason"] == "path_occupied"));
    assert_ne!(held[0]["hold_id"], held[1]["hold_id"]);
    assert!(!c.root.join(NOTE).exists());

    // 保留IDの順序はランダム。プレビューに示された出典と別名の内容を照合する。
    let alias = "調査/別名.md";
    let id = held[0]["hold_id"].as_str().unwrap();
    let preview = c.run(&["sync", "resolve", id, "--as", alias, "--preview"]);
    assert_eq!(preview["path"], alias);
    assert!(!c.root.join(alias).exists() && !c.root.join(NOTE).exists());
    let (as_text, original_id, original_text) = if preview["heads"] == json!([one]) {
        ("A の原本", two, "B の原本")
    } else {
        assert_eq!(preview["heads"], json!([two]));
        ("B の原本", one, "A の原本")
    };
    let ticket = preview["confirmation_id"].as_str().unwrap();
    let resolved = c.run(&["sync", "resolve", id, "--as", alias, "--confirm", ticket]);
    assert_eq!(resolved["file_id"], id);
    c.run(&["sync"]);
    c.assert_text(alias, resolved["ref"].as_str().unwrap(), as_text);
    c.assert_text(NOTE, &original_id, original_text);
    assert_eq!(c.run(&["status"])["holds"], json!([]));
}

#[test]
fn purge_blocks_offline_republication_but_does_not_claim_erasure() {
    let f = Fixture::new();
    let a = f.init();
    let sent = a.create(NOTE, "保管済みの原本");
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    b.run(&["sync", "pause"]);
    b.append(&sent, "未送信の編集");
    let old = f.tip();
    let body = f.paths().into_iter().find(|name| name != "head").unwrap();
    let preview = a.run(&["vault", "purge", "--file", &sent, "--preview"]);
    assert_eq!(preview["versions"], 1);
    assert_eq!(preview["erased"], false);
    assert_eq!(f.tip(), old);
    let ticket = preview["confirmation_id"].as_str().unwrap();
    let done = a.run(&["vault", "purge", "--file", &sent, "--confirm", ticket]);
    assert_eq!(done["stopped"], true);
    assert_eq!(done["erased"], false);
    assert_eq!(f.paths(), ["head"]);
    assert_eq!(b.run(&["sync", "resume"])["sent"], 0);
    assert_eq!(b.run(&["sync"])["sent"], 0);
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert_eq!(a.run(&["status"])["quarantines"], json!([]));
    let status = b.run(&["status"]);
    assert_eq!(
        status["quarantines"],
        json!([{
            "quarantine_id":done["file_id"], "device":"試験端末B", "reason":"local_changes_after_stop"
        }])
    );
    assert!(!status.to_string().contains("未送信の編集"));
    assert!(!status.to_string().contains(NOTE));
    assert_eq!(
        fs::read_to_string(b.root.join(NOTE)).unwrap(),
        "保管済みの原本\n未送信の編集"
    );
    let c = f.join("試験端末C");
    assert!(!c.root.join(NOTE).exists());
    assert!(c.ids().is_empty());
    assert_eq!(f.paths(), ["head"]);
    // 最新の配布対象から消えても旧コミットの暗号文は Git で読める。
    assert!(
        !f.git(&["cat-file", "blob", &format!("{old}:{body}")])
            .is_empty()
    );
}

#[test]
fn purge_requires_reconfirmation_after_a_peer_publishes_and_preserves_unscanned_edits() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create(NOTE, "最初の原本");
    a.run(&["sync"]);
    let b = f.join("試験端末B");
    a.run(&["sync"]);
    let preview = a.run(&["vault", "purge", "--file", &first, "--preview"]);
    let ticket = preview["confirmation_id"].as_str().unwrap();
    let next = b.append(&first, "別端末から到着");
    b.run(&["sync"]);
    let new_tip = f.tip();
    a.fails(
        &["vault", "purge", "--file", &first, "--confirm", ticket],
        "",
        5,
        "confirmation_required",
    );
    assert_eq!(f.tip(), new_tip);
    a.fails(
        &["vault", "purge", "--file", &first, "--preview"],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(f.tip(), new_tip);
    a.run(&["sync"]);
    a.assert_text(NOTE, &next, "最初の原本\n別端末から到着");
    let preview = a.run(&["vault", "purge", "--file", &next, "--preview"]);
    assert_eq!(preview["versions"], 2);
    let ticket = preview["confirmation_id"].as_str().unwrap();
    let confirmed_tip = f.tip();
    let file = a.root.join(NOTE);
    fs::write(&file, "スキャン直前の変更").unwrap();
    a.fails(
        &["vault", "purge", "--file", &next, "--confirm", ticket],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(fs::read_to_string(file).unwrap(), "スキャン直前の変更");
    assert_eq!(f.tip(), confirmed_tip);
}

#[test]
fn rollback_stops_before_publish_and_restoring_tip_preserves_the_pending_edit() {
    let f = Fixture::new();
    let a = f.init();
    let old = f.tip();
    let sent = a.create(NOTE, "元の内容");
    a.run(&["sync"]);
    let latest = f.tip();
    let pending = a.append(&sent, "同期を待つ追記");
    f.switch_tip(&latest, &old);
    a.fails(&["sync"], "", 4, "verification_failed");
    assert_eq!(
        a.run(&["status"])["sync_stop"]["reason"],
        "verification_failed"
    );
    assert_eq!(a.run(&["status", &pending])["cloud"]["state"], "pending");
    assert_eq!(f.tip(), old);
    a.assert_text(NOTE, &pending, "元の内容\n同期を待つ追記");
    f.switch_tip(&old, &latest);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    assert!(a.run(&["status"])["sync_stop"].is_null());
    let b = f.join("試験端末B");
    b.assert_text(NOTE, &pending, "元の内容\n同期を待つ追記");
    assert_eq!(b.ids(), BTreeSet::from([sent, pending]));
}

#[test]
fn unrelated_recovery_key_cannot_join_or_overwrite_a_catalog() {
    let mut f = Fixture::new();
    let a = f.init();
    let id = a.create(NOTE, "別の保管先からは読めない");
    a.run(&["sync"]);
    let before = f.tip();
    let b = f.pc("試験端末B");
    // もう一つの一時領域で正規に生成した別の控え。キーの中身は扱わない。
    let other = Fixture::new();
    other.init();
    let original = std::mem::replace(&mut f.key, other.key.clone());
    let answer = b.register(&f, "join", &[], 4);
    assert_eq!(answer["error"]["code"], "verification_failed");
    assert!(!b.root.join(NOTE).exists());
    assert_eq!(f.tip(), before);
    f.key = original;
    b.register(&f, "join", &[], 0);
    b.assert_text(NOTE, &id, "別の保管先からは読めない");
}

#[test]
fn corrupted_cache_stops_before_writing_or_acknowledging_and_can_retry() {
    let f = Fixture::new();
    let a = f.init();
    let id = a.create(NOTE, "照合対象の本文");
    a.run(&["sync"]);
    let before = f.tip();
    let pending = a.append(&id, "未送信");
    a.swap_cached_ciphertexts(&f);
    a.fails(&["sync"], "", 4, "verification_failed");
    assert_eq!(f.tip(), before);
    a.assert_text(NOTE, &pending, "照合対象の本文\n未送信");
    assert_eq!(a.run(&["status", &pending])["cloud"]["state"], "pending");
    a.swap_cached_ciphertexts(&f);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    let b = f.join("試験端末B");
    b.assert_text(NOTE, &pending, "照合対象の本文\n未送信");
}

#[test]
fn held_revision_never_reaches_a_peer_and_git_objects_contain_no_cleartext() {
    let f = Fixture::new();
    let a = f.init();
    let public = "最初のメモをここに保存";
    let first = a.create(NOTE, public);
    a.run(&["sync"]);
    let before = f.tip();
    let file = a.root.join(NOTE);
    let held = "KAKIKAKE_TEST_SECRET_送信保留の試験用";
    fs::write(&file, held).unwrap();
    assert_eq!(a.run(&["scan"])["held"], 1);
    let status = a.run(&["status"]);
    assert!(!status.to_string().contains(held));
    let hidden = status["held_transfers"][0].as_str().unwrap();
    assert_eq!(a.run(&["status", hidden])["cloud"]["state"], "held");
    a.fails(&["show", hidden], "", 4, "content_withheld");
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert_eq!(f.tip(), before);
    let corrected = "安全な内容へ差し替えた別のバージョン";
    fs::write(file, corrected).unwrap();
    assert_eq!(a.run(&["sync"])["sent"], 1);
    let b = f.join("試験端末B");
    assert_eq!(fs::read_to_string(b.root.join(NOTE)).unwrap(), corrected);
    let ids = b.ids();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&first) && !ids.contains(hidden));
    b.fails(&["show", hidden], "", 3, "ref_not_found");
    assert_eq!(f.paths().len(), 3);
    // 到達不能なものも含めて展開し、圧縮されたパックの単純検索で済ませない。
    let all = f.git(&["cat-file", "--batch-all-objects", "--batch"]);
    let contains = |s: &str| all.windows(s.len()).any(|bytes| bytes == s.as_bytes());
    assert!(contains("Kakikake <sync@kakikake.invalid>"));
    for needle in [
        public,
        held,
        corrected,
        "旅の計画.md",
        "試験端末A",
        "試験端末B",
        hidden,
        &first,
    ] {
        assert!(!contains(needle), "Git オブジェクトに平文が残った");
    }
}
