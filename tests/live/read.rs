//! 保存・上書きしたファイルを、新しい CLI プロセスからバージョンIDでたどる。
use super::support::{Fixture, Pc};
use serde_json::json;
use std::fs;

fn text(pc: &Pc, args: &[&str]) -> String {
    let out = pc
        .command()
        .arg("--vault")
        .arg(&pc.root)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn switching_languages_preserves_user_text_confirmations_and_pagination() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    // 表示ラベルと同じ語や、フラグに似た文字列も原文のまま扱う。
    let path = "送信済み.md";
    let body = "現在のバージョン --lang=en";
    let first = pc.create(path, body);
    let offer = pc.run(&["--lang=en", "add", "--to", &first, "続き", "--preview"]);
    let change = pc.run(&[
        "add",
        "--to",
        &first,
        "続き",
        "--lang",
        "ja",
        "--confirm",
        offer["confirmation_id"].as_str().unwrap(),
    ]);
    let last = change["ref"].as_str().unwrap();
    let shown = text(&pc, &["show", &first, "--lang", "en"]);
    for part in [path, body, "手元のPC", "Next version", last] {
        assert!(shown.contains(part), "{part}");
    }
    assert_eq!(
        pc.run(&["--lang=en", "show", last]),
        pc.run(&["--lang=ja", "show", last])
    );
    assert!(text(&pc, &["--lang=en", "search", "--", "--lang=en"]).contains("Search results  1"));
    let page = pc.run(&["--lang=ja", "log", "--limit", "1"]);
    let token = page["next_cursor"].as_str().unwrap();
    let next = pc.run(&["log", "--limit", "1", "--cursor", token, "--lang=en"]);
    assert_eq!(next["items"][0]["ref"], first);
    assert_eq!(next["items"][0]["path"], path);
    assert_eq!(next["next_cursor"], json!(null));
}

#[test]
fn hold_guidance_changes_language_but_the_reason_and_id_stay_the_same() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    pc.create("memo.md", "draft");
    fs::remove_file(pc.root.join("memo.md")).unwrap();
    assert!(text(&pc, &["scan", "--lang=en"]).contains("New records"));
    let ja = pc.run(&["status", "--lang=ja"]);
    let en = pc.run(&["--lang", "en", "status"]);
    let ja = &ja["holds"][0];
    let en = &en["holds"][0];
    assert_eq!(en["hold_id"], ja["hold_id"]);
    assert_eq!(en["reason"], "deletion_pending");
    assert_eq!(en["reason"], ja["reason"]);
    assert!(ja["next_step"].as_str().unwrap().contains("削除"));
    let step = en["next_step"].as_str().unwrap();
    assert!(step.contains("deletion") && step.contains("--delete --preview"));
    assert!(text(&pc, &["--lang=en", "status"]).contains(step));
}

#[test]
fn find_an_overwritten_line_by_term_and_open_the_original_version() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let dir = pc.root.join("予定");
    fs::create_dir(&dir).unwrap();
    let note = dir.join("打ち合わせ.md");
    let original = "見出し\r\n集合は北口\r\n\r\n電車で移動\r\n";
    fs::write(&note, original).unwrap();
    pc.local_init(&["--include-existing"], 0);
    let first = pc.ids().pop_first().unwrap();
    let latest = "見出し\r\n集合は南口\r\n";
    fs::write(&note, latest).unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    let current = pc.run(&["status", "--path", "予定/打ち合わせ.md"]);
    let last = current["ref"].as_str().unwrap();
    assert_ne!(first, last);
    assert_eq!(pc.run(&["search", "北口"])["items"], json!([]));
    let hits = pc.run(&["search", "北口", "電車", "--history", "--path", "予定/"]);
    let hit = &hits["items"][0];
    let id = hit["ref"].as_str().unwrap();
    assert_eq!(id, first);
    assert_eq!(hit["matches"][0]["line"], 2);
    assert_eq!(hit["is_current"], false);
    assert_eq!(hit["current_refs"], json!([last]));
    let args = ["show", id, "--lines", "2-3"];
    let selected = pc.run(&args);
    let line = &selected["items"][0];
    assert_eq!(line["start_line"], 2);
    assert_eq!(line["text"], "集合は北口\r\n");
    assert_eq!(line["next_line"], 4);
    assert_eq!(line["next_refs"], json!([last]));
    let display = text(&pc, &args);
    assert!(display.contains("2  集合は北口\n3  \n"));
    assert!(display.contains("続きは4行目から"));
    assert!(!display.contains("見出し") && !display.contains("電車で移動"));
    assert!(display.contains("次のバージョン") && display.contains(last));
    let previous = text(&pc, &["show", last]);
    assert!(previous.contains("前のバージョン") && previous.contains(id));
    let history = text(&pc, &["search", "北口", "--history"]);
    assert!(history.contains("過去のバージョン") && history.contains(id));
    let both = pc.run(&["show", id, last]);
    assert_eq!(both["items"][0]["text"], original);
    assert_eq!(both["items"][1]["text"], latest);
    assert_eq!(both["items"][1]["previous_refs"], json!([first]));
    let cmp = pc.run(&["show", id, "--compare", "current"]);
    assert_eq!(cmp, pc.run(&["show", id, "--compare", last]));
    let diff = cmp["items"][0]["diff"].as_str().unwrap();
    assert!(diff.contains("-集合は北口") && diff.contains("+集合は南口"));
    assert_eq!(fs::read_to_string(note).unwrap(), latest);
}

#[test]
fn pages_survive_restarts_and_reject_changed_filters_or_foreign_vaults() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("一.md", "手順");
    let second = pc.create("二.md", "手順");
    let third = pc.append(&first, "補足");
    let args = ["log", "--limit", "1"];
    let start = pc.run(&args);
    let cursor = start["next_cursor"].as_str().unwrap();
    assert_eq!(start["items"][0]["ref"], third);
    let after = pc.create("四.md", "あとで追加");
    let next = pc.run(&["log", "--limit", "1", "--cursor", cursor]);
    assert_eq!(next["items"][0]["ref"], second);
    assert_eq!(next["coverage"], start["coverage"]);
    let end = pc.run(&[
        "log",
        "--limit",
        "1",
        "--cursor",
        next["next_cursor"].as_str().unwrap(),
    ]);
    assert_eq!(end["items"][0]["ref"], first);
    assert!(end["next_cursor"].is_null());
    assert_eq!(pc.run(&args)["items"][0]["ref"], after);

    for other in [
        &["log", "--cursor", cursor][..],
        &["log", "yesterday", "--limit", "1", "--cursor", cursor],
        &["log", "--limit", "1", "--cursor", "bad"],
        &["log", "--limit", "1", "--cursor"],
        &["search", "手順", "--limit", "1", "--cursor", cursor],
    ] {
        pc.fails(other, "", 2, "invalid_cursor");
    }
    let separate = tempfile::tempdir().unwrap();
    let other = Pc::local(&separate);
    other.local_init(&[], 0);
    other.fails(
        &["log", "--limit", "1", "--cursor", cursor],
        "",
        2,
        "invalid_cursor",
    );
}

#[test]
fn history_filters_use_real_ids_device_folder_and_calendar_date() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    fs::create_dir(pc.root.join("資料")).unwrap();
    pc.local_init(&[], 0);
    let first = pc.create("資料/書類.md", "初稿");
    pc.create("別件.md", "対象外");
    let last = pc.append(&first, "追記");
    let filtered = pc.run(&[
        "log",
        "--device",
        "手元のPC",
        "--path",
        "資料",
        "--before",
        &last,
    ]);
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["ref"], first);
    let timestamp = filtered["items"][0]["recorded_at"].as_str().unwrap();
    let day = &timestamp[..10];
    let page = pc.run(&["log", day, "--file", &first, "--limit", "1"]);
    assert!(page["range"]["from"].as_str().unwrap().starts_with(day));
    assert!(page["overview"].is_array());
    assert_eq!(pc.run(&["log", "2001-01-01"])["items"], json!([]));
    assert_eq!(pc.run(&["log", "--device", "別端末"])["items"], json!([]));
    assert_eq!(
        pc.run(&["log", "--file", &first])["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn history_search_groups_file_revisions_and_keeps_deletion_explicit() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("記録.md", "読書");
    let second = pc.append(&first, "つづき");
    let other = pc.create("別件.md", "読書");
    let first_page = pc.run(&["search", "読書", "--history", "--limit", "1"]);
    assert_eq!(first_page["items"][0]["ref"], other);
    let cursor = first_page["next_cursor"].as_str().unwrap();
    let page = pc.run(&[
        "search",
        "読書",
        "--history",
        "--limit",
        "1",
        "--cursor",
        cursor,
    ]);
    assert_eq!(page["items"][0]["version_count"], 2);
    assert_eq!(page["items"][0]["first_ref"], first);
    assert_eq!(page["items"][0]["ref"], second);
    assert!(page["next_cursor"].is_null());
    fs::remove_file(pc.root.join("別件.md")).unwrap();
    pc.run(&["scan"]);
    let status = pc.run(&["status"]);
    let hold = status["holds"][0]["hold_id"].as_str().unwrap();
    pc.confirm(&["sync", "resolve", hold, "--delete"]);
    let history = pc.run(&["search", "読書", "--history"]);
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    let deleted = pc.run(&["search", "読書", "--history", "--deleted"]);
    assert!(
        deleted["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["ref"] == other && row["is_deleted"] == true)
    );
}

#[test]
fn invalid_queries_do_not_echo_input_or_change_the_registered_file() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let first = pc.create("メモ.md", "保存済み");
    let bad = "入力した私用の語";
    for args in [
        &["log", bad][..],
        &["log", "2025-02-29"],
        &["log", "--limit", "0"],
        &["log", "--device", ""],
        &["log", "--file", bad],
        &["log", "--before", bad],
        &["log", "--path", "../親"],
        &["search", bad, "--limit", "0"],
        &["show", bad],
        &["show", &first, "--lines", bad],
        &["show", &first, "--compare", bad],
    ] {
        let result = pc.cli(args, "", 2);
        assert_eq!(result["error"]["code"], "invalid_argument");
        assert_eq!(result["items"], json!([]));
        assert!(!result.to_string().contains(bad));
        assert!(!result.to_string().contains("保存済み"));
    }
    let missing = "00000000000000000000000000000000";
    let partial = pc.cli(&["show", &first, missing], "", 8);
    assert_eq!(partial["items"][0]["ref"], first);
    assert_eq!(partial["coverage"]["issues"][0]["request_index"], 1);
    assert_eq!(pc.ids(), [first].into());
    assert_eq!(
        fs::read_to_string(pc.root.join("メモ.md")).unwrap(),
        "保存済み"
    );
}

#[test]
fn status_distinguishes_a_sent_version_from_an_unrecorded_edit() {
    let f = Fixture::new();
    let pc = f.init();
    let first = pc.create("週報.md", "送った内容");
    pc.run(&["sync"]);
    let path = ["status", "--path", "週報.md"];
    let sent = pc.run(&path);
    assert_eq!(sent["cloud"]["state"], "sent");
    assert_eq!(sent["working_copy"]["state"], "matched");
    fs::write(pc.root.join("週報.md"), "未記録の変更").unwrap();
    let unsaved = pc.run(&path);
    assert_eq!(unsaved["working_copy"]["state"], "unrecorded");
    assert_eq!(unsaved["working_copy"]["last_recorded_ref"], first);
    for k in ["ref", "local", "cloud", "peers"] {
        assert!(unsaved[k].is_null());
    }
    assert!(!text(&pc, &path).contains("送信済み"));
    assert_eq!(pc.run(&["status", &first])["cloud"]["state"], "sent");
    pc.run(&["scan"]);
    assert_eq!(pc.run(&path)["cloud"]["state"], "pending");
}
