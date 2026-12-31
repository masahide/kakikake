//! 実際の CLI を再起動し、履歴と NTFS 上の原本を別々に照合する。
use super::support::Pc;
use std::{
    fs::{self, File},
    path::Path,
};

const NOTE: &str = "旅の記録.md";

#[test]
fn no_registered_vault_rejects_queries_and_watch_logs_without_echoing_input() {
    // 未登録の条件は専用の管理領域で作る。開発中の PC の既定 Vault を開かない。
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    for args in [
        &["search", "個人用の語"][..],
        &["status", "--path", "未許可"],
        &["watch", "logs"],
    ] {
        let plain = pc.command().args(args).output().unwrap();
        assert_eq!(plain.status.code(), Some(2));
        assert!(plain.stdout.is_empty());
        let result = pc.detached(args, 2);
        assert_eq!(result["command"], args[0]);
        assert_eq!(result["error"]["code"], "invalid_argument");
        assert!(result["coverage"]["issues"].is_array() && result["items"].is_array());
        assert!(result.get("text").is_none());
        for value in ["個人用の語", "未許可"] {
            assert!(!String::from_utf8_lossy(&plain.stderr).contains(value));
            assert!(!result.to_string().contains(value));
        }
    }
    assert!(!pc.home.exists());
}

#[test]
fn setup_requires_consent_and_does_not_touch_existing_or_external_files() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let note = pc.root.join(NOTE);
    let outside = tmp.path().join("outside.md");
    fs::write(&note, "初稿").unwrap();
    fs::write(&outside, "保存対象外").unwrap();
    assert_eq!(pc.local_init(&[], 5)["error"]["code"], "needs_input");
    assert_eq!(pc.local_init(&["--include-existing"], 0)["recorded"], 1);
    pc.fails(&["add", "--new", NOTE, "二稿"], "", 6, "already_exists");
    pc.fails(
        &["add", "--new", "../outside.md", "変更"],
        "",
        2,
        "invalid_argument",
    );
    pc.fails(
        &["add", "--new", "nul.md", "変更"],
        "",
        2,
        "invalid_argument",
    );
    assert_eq!(fs::read_to_string(&note).unwrap(), "初稿");
    assert_eq!(fs::read_to_string(outside).unwrap(), "保存対象外");
    assert!(
        pc.run(&["search", "保存対象外"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn same_size_same_timestamp_external_edit_and_rename_preserve_history() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let path = pc.root.join(NOTE);
    fs::write(&path, "東京").unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    let first = pc.ids().pop_first().unwrap();
    File::create(&path).unwrap();
    fs::write(&path, "大阪").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    let compared = pc.run(&["show", &first, "--compare", "current"]);
    let diff = compared["items"][0]["diff"].as_str().unwrap();
    assert!(diff.contains("東京") && diff.contains("大阪"));
    fs::rename(&path, pc.root.join("移動.md")).unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(
        pc.run(&["log", "--file", &first])["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        pc.run(&["search", "東京", "--history"])["items"][0]["ref"],
        first
    );
}

#[test]
fn preview_replay_and_stale_checks_keep_bom_crlf_and_original_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let path = pc.root.join(NOTE);
    let before = "\u{feff}一行目\r\n二行目";
    fs::write(&path, before).unwrap();
    pc.local_init(&["--include-existing", "--default", NOTE], 0);
    let base = pc.ids().pop_first().unwrap();
    let body = "三行目\n四行目\n";
    let offer = pc.input(&["add", "--stdin", "--preview"], body);
    let token = offer["confirmation_id"].as_str().unwrap();
    assert_eq!(offer["base_ref"], base);
    assert_eq!(fs::read(&path).unwrap(), before.as_bytes());
    let args = [
        "add",
        "--stdin",
        "--request-id",
        "exact-1",
        "--confirm",
        token,
    ];
    pc.fails(&args, "異なる本文", 5, "confirmation_required");
    let change = pc.input(&args, body);
    let again = pc.input(&args, body);
    assert_eq!(again["ref"], change["ref"]);
    assert_eq!(again["replayed"], true);
    pc.fails(&args, "その他", 6, "request_id_reused");
    let stale = pc.cli(&["add", "--to", &base, "古いバージョンに追記"], "", 6);
    assert_eq!(stale["error"]["code"], "stale_ref");
    assert_eq!(stale["error"]["base_ref"], base);
    assert_eq!(stale["error"]["current_refs"][0], change["ref"]);
    assert_eq!(
        fs::read(&path).unwrap(),
        format!("{before}\r\n三行目\r\n四行目\r\n").as_bytes()
    );
    assert_eq!(pc.ids().len(), 2);
}

#[test]
fn preview_cannot_cross_an_out_of_band_edit_or_a_scope_change() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "原文");
    let offer = pc.run(&["add", "--to", &first, "追記", "--preview"]);
    let token = offer["confirmation_id"].as_str().unwrap();
    let args = ["add", "--to", &first, "追記", "--confirm", token];
    pc.confirm(&["vault", "scope", "--exclude", NOTE]);
    pc.fails(&args, "", 5, "confirmation_required");
    let path = pc.root.join(NOTE);
    fs::write(&path, "更新").unwrap();
    pc.fails(&args, "", 6, "stale_ref");
    assert_eq!(fs::read_to_string(&path).unwrap(), "更新");
    assert_eq!(pc.ids().len(), 1);
}

#[test]
fn ambiguous_replacement_keeps_identity_hold_after_a_second_rename() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "初稿");
    pc.confirm(&["replacement", "hold", "--path", NOTE]);
    let original = pc.root.join(NOTE);
    let replacement = pc.root.join("replacement.tmp");
    fs::write(&replacement, "新しい内容").unwrap();
    fs::rename(replacement, &original).unwrap();
    assert_eq!(pc.run(&["scan"])["held"], 1);
    let hold = pc.run(&["status"])["holds"][0].clone();
    assert_eq!(hold["reason"], "identity_unknown");
    let file = hold["hold_id"].as_str().unwrap();
    let choice = ["sync", "resolve", file, "--same"];
    let offer = pc.run(&["sync", "resolve", file, "--same", "--preview"]);
    fs::rename(original, pc.root.join("別名.md")).unwrap();
    let scan = pc.run(&["scan"]);
    assert_eq!(scan["recorded"], 0);
    assert_eq!(pc.ids(), [first.clone()].into());
    pc.fails(
        &[
            "sync",
            "resolve",
            file,
            "--same",
            "--confirm",
            offer["confirmation_id"].as_str().unwrap(),
        ],
        "",
        5,
        "confirmation_required",
    );
    let resolved = pc.confirm(&choice);
    let current = resolved["ref"].as_str().unwrap();
    pc.assert_text("別名.md", current, "新しい内容");
    pc.append(current, "次の内容");
    assert_eq!(
        pc.run(&["log", "--file", &first])["items"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn detected_or_unreadable_content_never_appears_as_an_ordinary_result() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "公開用");
    let path = pc.root.join(NOTE);
    pc.fails(
        &["add", "--to", &first, "--stdin"],
        "TEST_WITHHOLD",
        4,
        "content_withheld",
    );
    fs::write(&path, "TEST_WITHHOLD_escaped").unwrap();
    assert_eq!(pc.run(&["scan"])["held"], 1);
    fs::rename(&path, pc.root.join("別名.png")).unwrap();
    assert_eq!(pc.run(&["scan"])["held"], 1);
    fs::write(pc.root.join("key.jpg"), b"KKR1\xff\0binary").unwrap();
    assert_eq!(pc.run(&["scan"])["held"], 1);
    for args in [
        &["log"][..],
        &["search", "escaped", "--history"],
        &["status"],
    ] {
        let result = pc.run(args).to_string();
        assert!(!result.contains("TEST_WITHHOLD") && !result.contains("KKR1"));
    }
    assert!(
        pc.run(&["search", "escaped", "--history"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(pc.ids(), [first].into());
}

#[test]
fn locked_files_cause_partial_results_without_losing_other_results() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "取得できる本文");
    let path = pc.root.join("busy.md");
    fs::write(&path, "途中").unwrap();
    let exclusive = super::support::hold_file(&path, false);
    let partial = pc.cli(&["scan"], "", 8);
    assert_eq!(partial["error"]["code"], "partial_result");
    assert_eq!(partial["recorded"], 0);
    assert_eq!(partial["held"], 0);
    assert_eq!(partial["incomplete"], true);
    assert_eq!(partial["coverage"]["scope"], "local_vault");
    assert_eq!(
        partial["coverage"]["issues"],
        serde_json::json!([{"code":"unreadable"}])
    );
    let visible = pc.cli(&["search", "本文"], "", 8);
    assert_eq!(visible["items"][0]["ref"], first);
    drop(exclusive);
    fs::write(path, "確定").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.ids().len(), 2);
    assert!(
        pc.run(&["search", "途中", "--history"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

fn check_storage(dir: &Path, markers: &[&str]) -> usize {
    let mut files = 0;
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            files += check_storage(&path, markers);
        } else {
            let bytes = fs::read(&path).unwrap();
            for marker in markers {
                assert!(!bytes.windows(marker.len()).any(|b| b == marker.as_bytes()));
            }
            files += usize::from(path.file_name().unwrap() == "ledger.db");
        }
    }
    files
}

#[test]
fn history_and_metadata_are_not_plaintext_in_the_management_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let name = "synthetic-private-note.md";
    let sample = "synthetic-body-never-in-the-ledger";
    let first = pc.create(name, sample);
    pc.assert_text(name, &first, sample);
    assert_eq!(check_storage(&pc.home, &[name, sample]), 1);
}

#[test]
fn missing_working_copy_is_never_assumed_to_be_a_confirmed_deletion() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "削除前");
    fs::remove_file(pc.root.join(NOTE)).unwrap();
    pc.run(&["scan"]);
    let hold = pc.run(&["status"])["holds"][0].clone();
    assert_eq!(hold["reason"], "deletion_pending");
    pc.fails(&["add", "--to", &first, "上書き禁止"], "", 6, "conflict");
    assert!(!pc.root.join(NOTE).exists());
    pc.confirm(&[
        "sync",
        "resolve",
        hold["hold_id"].as_str().unwrap(),
        "--delete",
    ]);
    assert_eq!(pc.run(&["show", &first])["items"][0]["text"], "削除前");
    assert!(pc.run(&["status"])["holds"].as_array().unwrap().is_empty());
}
