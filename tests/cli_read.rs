//! コマンドを一回ずつ起動し、一覧から原文への参照と終了コードを確かめる。
use std::collections::BTreeSet;
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str], expected: i32) -> Output {
    // A test without --demo must never open a user's registered work folder.
    let isolated = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kakikake"))
        .env("KAKIKAKE_HOME", isolated.path())
        .args(args)
        .output()
        .expect("launch kakikake");
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{args:?}, stderr = {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn json(args: &[&str], expected: i32) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    let output = run(&args, expected);
    assert!(output.stderr.is_empty());
    let value: Value = serde_json::from_slice(&output.stdout).expect("one UTF-8 JSON value");
    assert!(value.is_object());
    assert_eq!(value["schema_version"], 1);
    if expected != 0 {
        assert!(value["error"]["code"].is_string());
    }
    value
}

fn text(args: &[&str]) -> String {
    String::from_utf8(run(args, 0).stdout).expect("UTF-8 text")
}

#[test]
fn no_vault_or_demo_is_selected_implicitly_in_a_fresh_install() {
    let no_demo = json(&["log", "yesterday"], 2);
    assert_eq!(no_demo["demo"], false);
    assert_eq!(no_demo["items"], serde_json::json!([]));
    let no_demo = run(&["show", "--", "--demo", "--json"], 2);
    assert!(no_demo.stdout.is_empty());
    assert!(
        String::from_utf8(no_demo.stderr)
            .unwrap()
            .contains("invalid_argument")
    );
}

#[test]
fn log_pages_reach_the_overwritten_note_without_a_filename() {
    let mut next = None::<String>;
    let mut next_text = None::<String>;
    let mut seen = BTreeSet::new();
    let mut note = None;
    for page in 1..=52 {
        let mut args = vec!["--demo", "log", "yesterday"];
        if let Some(ref cursor) = next {
            args.extend(["--cursor", cursor.as_str()]);
        }
        let result = json(&args, 0);
        assert_eq!(result["command"], "log");
        assert_eq!(result["demo"], true);
        assert_eq!(result["coverage"]["scope"], "local_vault");
        assert_eq!(result["range"]["from"], "2026-12-28T00:00:00+09:00");
        assert_eq!(
            result["range"]["until_exclusive"],
            "2026-12-29T00:00:00+09:00"
        );
        if page == 1 {
            let hours = result["overview"].as_array().unwrap();
            assert_eq!(hours.len(), 2);
            assert_eq!(hours[0]["count"], 26);
            assert_eq!(hours[0]["samples"].as_array().unwrap().len(), 1);
            assert_eq!(hours[0]["samples"][0]["ref"], "v25");
            assert_eq!(hours[1]["count"], 1000);
            let samples: Vec<_> = hours[1]["samples"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["ref"].as_str().unwrap())
                .collect();
            assert_eq!(samples, ["x998", "x999", "x1000"]);
        } else {
            assert!(result["overview"].is_null());
        }
        let items = result["items"].as_array().unwrap();
        assert_eq!(items.len(), if page == 52 { 6 } else { 20 });
        let ids: Vec<_> = items
            .iter()
            .map(|item| item["ref"].as_str().unwrap())
            .collect();
        for item in items {
            let id = item["ref"].as_str().unwrap();
            assert!(seen.insert(id.to_owned()), "duplicate on page {page}");
        }
        let end = 1026 - 20 * (page - 1);
        let expected: Vec<_> = (end - ids.len()..end)
            .map(|n| match n {
                0 => "r2".to_owned(),
                1..=25 => format!("v{n}"),
                _ => format!("x{}", n - 25),
            })
            .collect();
        assert_eq!(ids, expected, "page {page}");
        // 通常表示の続きには、通常表示で実際に受け取った値だけを使う。
        let mut plain_args = vec!["--demo", "log", "yesterday"];
        if let Some(cursor) = &next_text {
            plain_args.extend(["--cursor", cursor.as_str()]);
        }
        let page_text = text(&plain_args);
        assert!(page_text.contains("デモ"));
        let rows: Vec<_> = page_text
            .lines()
            .filter(|l| l.contains("記録時刻"))
            .collect();
        assert_eq!(rows.len(), items.len());
        for (line, item) in rows.iter().zip(items) {
            let fields: Vec<_> = line.split_whitespace().collect();
            for key in ["ref", "path", "device"] {
                assert!(fields.contains(&item[key].as_str().unwrap()), "{line}");
            }
            let recorded_at = item["recorded_at"].as_str().unwrap();
            assert!(line.contains(&recorded_at[11..19]), "{line}");
        }
        next_text = page_text
            .lines()
            .find_map(|line| line.trim().strip_prefix("--cursor "))
            .map(str::to_owned);
        assert_eq!(next_text.is_none(), page == 52);
        if page == 52 {
            assert_eq!(ids, ["r2", "v1", "v2", "v3", "v4", "v5"]);
            note = Some(items[0].clone());
        }
        let cursor = result.get("next_cursor").unwrap();
        assert_eq!(cursor.is_null(), page == 52);
        next = cursor.as_str().map(str::to_owned);
    }
    assert_eq!(seen.len(), 1026);
    let note = note.unwrap();
    let id = note["ref"].as_str().unwrap();
    let args = ["--demo", "show", id, "--lines", "2-2"];
    let opened = json(&args, 0);
    let line = &opened["items"][0];
    for field in [
        "ref",
        "path",
        "device",
        "saved_at",
        "recorded_at",
        "received_at",
    ] {
        assert_eq!(line.get(field).unwrap(), note.get(field).unwrap());
    }
    let expected = "スマホで値段が見えない。商品名を短くしてみよう";
    assert_eq!(line["start_line"], 2);
    assert_eq!(line["text"], expected);
    assert_eq!(line["path"], "作業中.md");
    let rendered = text(&args);
    for field in [id, "作業中.md", "自宅", "17:10", expected] {
        assert!(rendered.contains(field), "missing {field}");
    }
    assert!(!rendered.contains("くるみパンの注文画面"));
}

#[test]
fn a_continuation_cannot_change_the_query() {
    let page = json(&["--demo", "log", "yesterday", "--limit", "1"], 0);
    let token = page["next_cursor"].as_str().unwrap();
    for (day, limit, cursor) in [
        ("today", "1", token),
        ("yesterday", "2", token),
        ("yesterday", "1", "not-a-cursor"),
    ] {
        let invalid = json(
            &["--demo", "log", day, "--limit", limit, "--cursor", cursor],
            2,
        );
        assert_eq!(invalid["error"]["code"], "invalid_cursor");
    }
}

#[test]
fn empty_day_does_not_fall_back_to_yesterday() {
    let today = json(&["--demo", "log", "today"], 0);
    assert!(today["items"].as_array().unwrap().is_empty());
    assert!(today["next_cursor"].is_null());
}

#[test]
fn log_can_narrow_the_window_without_knowing_the_filename() {
    let result = json(
        &[
            "--demo",
            "log",
            "yesterday",
            "--before",
            "v25",
            "--limit",
            "25",
        ],
        0,
    );
    assert_eq!(result["items"][0]["ref"], "r2");
    assert_eq!(result["items"][24]["ref"], "v24");
    assert!(result["next_cursor"].is_null());
    let partial = json(
        &[
            "--demo=missing",
            "log",
            "yesterday",
            "--before",
            "v25",
            "--limit",
            "25",
        ],
        0,
    );
    assert_eq!(partial["items"].as_array().unwrap().len(), 24);
    assert_eq!(partial["items"][0]["ref"], "v1");
    for marker in [
        "\"r2\"",
        "くるみパン",
        "商品名",
        "未記録だった",
        "未送信だった",
    ] {
        assert!(!partial.to_string().contains(marker));
    }
    let unavailable = json(&["--demo=missing", "show", "r2"], 3);
    assert_eq!(unavailable["error"]["code"], "ref_not_found");
    assert!(unavailable["items"].as_array().unwrap().is_empty());
}

#[test]
fn rejection_does_not_echo_arbitrary_input() {
    let marker = "試験用の非公開文字列";
    for mut args in [
        vec!["--demo", "log", marker],
        vec!["--demo", "show", "r2", "--lines", marker],
        vec!["--demo", "log", "--limit", marker],
        vec!["--demo", "log", "--cursor", marker],
    ] {
        for format in ["text", "json"] {
            if format == "json" {
                args.push("--json");
            }
            let output = run(&args, 2);
            for stream in [&output.stdout, &output.stderr] {
                assert!(!std::str::from_utf8(stream).unwrap().contains(marker));
            }
            if format == "json" {
                let error: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert!(error["error"]["message"].is_string());
            }
        }
    }
}

#[test]
fn history_finds_a_line_lost_from_the_current_copy() {
    let current = json(&["--demo", "search", "商品名"], 0);
    assert_eq!(current["items"], serde_json::json!([]));
    let past = json(&["--demo", "search", "商品名", "値段", "--history"], 0);
    assert_eq!(past["command"], "search");
    let items = past["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let hit = &items[0];
    assert_eq!(hit["ref"], "r2");
    assert_eq!(hit["first_ref"], "r2");
    assert_eq!(hit["version_count"], 1);
    assert_eq!(hit["is_current"], false);
    assert_eq!(hit["is_deleted"], false);
    assert_eq!(hit["matches"][0]["line"], 2);
    let original = json(
        &[
            "--demo",
            "show",
            hit["ref"].as_str().unwrap(),
            "--lines",
            "2-2",
        ],
        0,
    );
    assert_eq!(hit["matches"][0]["excerpt"], original["items"][0]["text"]);
    let pasted = json(&["--demo", "search", "画面\nスマホ", "--history"], 0);
    let matches = pasted["items"][0]["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0]["line"], 1);
    assert_eq!(matches[1]["line"], 2);
}

#[test]
fn group_versions_before_pagination_and_respect_deletion() {
    let mut args = vec![
        "--demo=history",
        "search",
        "商品名",
        "値段",
        "--history",
        "--limit",
        "1",
    ];
    let first = json(&args, 0);
    let group = &first["items"][0];
    assert_eq!(group["first_ref"], "h1");
    assert_eq!(group["ref"], "h20");
    assert_eq!(group["version_count"], 20);
    assert_eq!(group["matches"][0]["line"], 2);
    let token = first["next_cursor"].as_str().unwrap();
    args.extend(["--cursor", token]);
    let last = json(&args, 0);
    assert_eq!(last["items"][0]["ref"], "r0");
    assert!(last["next_cursor"].is_null());
    args[2] = "別の語";
    assert_eq!(json(&args, 2)["error"]["code"], "invalid_cursor");

    for (opts, wanted) in [
        (vec![], vec![]),
        (vec!["--history"], vec![]),
        (vec!["--deleted"], vec!["d2"]),
        (vec!["--history", "--deleted"], vec!["d2", "d1"]),
    ] {
        let mut args = vec!["--demo=history", "search", "納品"];
        args.extend(opts);
        let out = json(&args, 0);
        let items = out["items"].as_array().unwrap();
        assert_eq!(items.len(), wanted.len());
        for (item, id) in items.iter().zip(wanted) {
            assert_eq!(item["ref"], id);
            assert_eq!(item["is_deleted"], true);
            assert_eq!(item["is_current"], false);
        }
    }
}

#[test]
fn search_does_not_reveal_a_match_in_an_excluded_version() {
    for (mode, status, excluded) in [
        ("--demo=withheld", 0, "content_withheld"),
        ("--demo=pending", 0, "scan_pending"),
        ("--demo=partial", 8, "content_withheld"),
    ] {
        let hidden = "灯台のしおり";
        let other = "空にない文字列";
        for json_mode in [false, true] {
            let search = |term| {
                let mut args = vec![mode, "search", term, "--history"];
                if json_mode {
                    args.push("--json");
                }
                run(&args, status)
            };
            let a = search(hidden);
            let b = search(other);
            assert_eq!(a.stdout, b.stdout);
            assert_eq!(a.stderr, b.stderr);
            for s in [&a.stdout, &a.stderr] {
                let rendered = std::str::from_utf8(s).unwrap();
                assert!(!rendered.contains(hidden) && !rendered.contains("s1"));
            }
            if json_mode {
                let value: Value = serde_json::from_slice(&a.stdout).unwrap();
                assert_eq!(value["items"], serde_json::json!([]));
                assert_eq!(
                    value["coverage"]["exclusions"],
                    serde_json::json!([excluded])
                );
                if status == 8 {
                    assert_eq!(value["error"]["code"], "partial_result");
                    assert_eq!(value["coverage"]["issues"][0]["code"], "unreadable");
                }
            }
        }
    }
}

#[test]
fn refusing_comparison_is_distinct_from_partial_success() {
    let mode = "--demo=withheld";
    for (a, b) in [("s1", "s2"), ("s2", "s1")] {
        let blocked = json(&[mode, "show", a, "--compare", b], 4);
        assert_eq!(blocked["error"]["code"], "content_withheld");
        assert_eq!(blocked["items"], serde_json::json!([]));
        assert!(!blocked.to_string().contains("灯台のしおり"));
    }
    let partial = json(&[mode, "show", "s1", "s2"], 8);
    assert_eq!(partial["items"].as_array().unwrap().len(), 1);
    assert_eq!(partial["items"][0]["ref"], "s2");
    assert_eq!(partial["error"]["code"], "partial_result");
    let safe = json(&[mode, "show", "s2"], 0);
    assert!(!safe.to_string().contains("s1"));
    let local = json(&["--demo=unverified", "search", "該当しない語"], 0);
    assert_eq!(local["coverage"]["issues"][0]["code"], "sync_unverified");
    assert_eq!(
        json(&["--demo=locked", "search", "試験"], 4)["error"]["code"],
        "vault_locked"
    );
}

#[test]
fn search_and_comparison_keep_both_sides_of_a_conflict() {
    let mode = "--demo=conflict";
    let search = json(&[mode, "search", "朝"], 0);
    let hits = search["items"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    for (hit, (id, line)) in hits.iter().zip([("c2", "朝は北風"), ("c1", "朝は南風")]) {
        assert_eq!(hit["ref"], id);
        assert_eq!(hit["conflicted"], true);
        assert_eq!(hit["is_current"], true);
        assert_eq!(hit["current_refs"], serde_json::json!(["c1", "c2"]));
        assert_eq!(hit["matches"][0]["excerpt"], line);
    }
    let comparison = json(&[mode, "show", "c0", "--compare", "current"], 0);
    let versions = comparison["items"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["compare_ref"], "c1");
    assert_eq!(versions[1]["compare_ref"], "c2");
    let plain = text(&[mode, "search", "朝"]);
    for expected in ["競合", "c1", "c2", "朝は北風", "朝は南風"] {
        assert!(plain.contains(expected), "missing {expected}");
    }
}

#[test]
fn status_keeps_a_prior_upload_separate_from_the_saved_contents() {
    let path = "パン屋/調査メモ.md";
    let sent = json(&["--demo=unrecorded", "status", "r2"], 0);
    assert_eq!(sent["command"], "status");
    assert!(sent.get("working_copy").is_none());
    assert_eq!(sent["ref"], "r2");
    assert_eq!(sent["cloud"]["state"], "sent");

    let args = ["--demo=unrecorded", "status", "--path", path];
    let current = json(&args, 0);
    let working = &current["working_copy"];
    assert_eq!(working["state"], "unrecorded");
    assert_eq!(working["reason"], "modified");
    assert_eq!(working["last_recorded_ref"], "r2");
    assert_eq!(working["checked_at"], "2026-12-29T09:10:00+09:00");
    for key in ["ref", "local", "cloud", "peers", "attachments"] {
        assert_eq!(current.get(key), Some(&Value::Null), "{key}");
    }
    let plain = text(&args);
    assert!(plain.contains("未記録") && plain.contains("r2"));
    assert!(!plain.contains("送信済み"));
}

#[test]
fn cloud_confirmation_does_not_imply_delivery_to_another_pc() {
    let args = ["--demo=recorded", "status", "--path", "パン屋/調査メモ.md"];
    let after = json(&args, 0);
    assert_eq!(after["working_copy"]["state"], "matched");
    assert_eq!(
        after["working_copy"]["checked_at"],
        "2026-12-29T09:13:00+09:00"
    );
    assert_eq!(after["ref"], "r4");
    assert_eq!(after["local"]["device"], "ノートPC");
    assert_eq!(after["local"]["state"], "saved");
    assert_eq!(after["cloud"]["state"], "sent");
    assert_eq!(after["cloud"]["at"], "2026-12-29T09:12:00+09:00");
    let peer = &after["peers"][0];
    assert_eq!(peer["device"], "自宅");
    assert_eq!(peer["scope"], "excluded");
    assert_eq!(peer["scope_at"], "2026-12-29T08:31:00+09:00");
    assert_eq!(peer["state"], "unconfirmed");
    assert_eq!(peer.get("at"), Some(&Value::Null));
    let plain = text(&args);
    for expected in ["r4", "送信済み", "自宅", "対象外", "未確認"] {
        assert!(plain.contains(expected), "missing {expected}");
    }
}

#[test]
fn status_respects_the_requested_scope() {
    let summary = json(&["--demo", "status"], 0);
    assert!(summary.get("working_copy").is_none());
    for key in ["pending", "holds", "conflicts", "quarantines", "storage"] {
        assert!(summary.get(key).is_some(), "{key}");
    }
    let unknown = json(&["--demo", "status", "--path", "存在しない.md"], 3);
    assert_eq!(unknown["error"]["code"], "path_not_found");
    let both = json(&["--demo", "status", "r2", "--path", "作業中.md"], 2);
    assert_eq!(both["error"]["code"], "invalid_argument");
    let locked = json(&["--demo=locked", "status", "--path", "作業中.md"], 4);
    assert_eq!(locked["error"]["code"], "vault_locked");
}

#[test]
fn absence_conflict_and_deletion_are_distinct() {
    let absent = json(&["--demo", "status", "--path", "別件/1.png"], 1);
    assert_eq!(absent["error"]["code"], "io_error");
    assert_eq!(absent["working_copy"]["state"], "unverifiable");
    let conflict = json(&["--demo=conflict", "status", "--path", "航路/観測.md"], 0);
    let state = &conflict["working_copy"];
    assert_eq!(state["state"], "conflict");
    assert_eq!(state["current_refs"], serde_json::json!(["c1", "c2"]));
    assert!(state["conflict_id"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(state.get("last_recorded_ref"), Some(&Value::Null));
    for report in [&absent, &conflict] {
        for k in ["ref", "local", "cloud", "peers", "attachments"] {
            assert_eq!(report.get(k), Some(&Value::Null), "{k}");
        }
    }
    let removed = json(
        &["--demo=history", "status", "--path", "記録/引き渡し.md"],
        0,
    );
    assert_eq!(removed["working_copy"]["state"], "matched");
    assert_eq!(removed["working_copy"]["reason"], "deleted");
    assert_eq!(removed["ref"], "d3");
}

#[test]
fn storage_does_not_merge_the_local_drive_and_cloud() {
    let summary = json(&["--demo", "status"], 0);
    for location in ["local", "cloud"] {
        let capacity = &summary["storage"][location];
        for k in [
            "used_bytes",
            "history_bytes",
            "available_bytes",
            "reclaimable_bytes",
        ] {
            let value = capacity.get(k).unwrap();
            assert!(value.is_u64() || value.is_null(), "{location} {k}");
        }
    }
}

#[test]
fn a_hidden_previous_path_is_not_a_current_file() {
    for mode in ["--demo=withheld", "--demo=partial"] {
        for as_json in [true, false] {
            let lookup = |path| {
                let mut args = vec![mode, "status", "--path", path];
                if as_json {
                    args.push("--json");
                }
                run(&args, 3)
            };
            let old = lookup("内海/波音.md");
            let unknown = lookup("手元にない.md");
            assert_eq!(old.stdout, unknown.stdout);
            assert_eq!(old.stderr, unknown.stderr);
        }
    }
}

#[test]
fn the_same_upload_confirmation_cannot_be_shared_with_an_image() {
    let mode = "--demo=recorded";
    let note = json(&[mode, "status", "--path", "パン屋/調査メモ.md"], 0);
    assert_eq!(note["attachments"], serde_json::json!([]));
    let unrelated = json(&[mode, "status", "--path", "パン屋/資料.png"], 0);
    assert_eq!(unrelated["ref"], "r5");
    assert_eq!(unrelated["cloud"]["state"], "held");
    let linked = json(&[mode, "status", "--path", "図版/案内.md"], 0);
    assert_eq!(linked["cloud"]["state"], "sent");
    let prior_receipt = &linked["peers"][0];
    assert_eq!(prior_receipt["device"], "作業室");
    assert_eq!(prior_receipt["state"], "received");
    assert_eq!(prior_receipt["at"], "2026-12-29T09:03:00+09:00");
    assert_eq!(prior_receipt["scope"], "excluded");
    assert_eq!(prior_receipt["scope_at"], "2026-12-29T09:08:00+09:00");
    let image = &linked["attachments"][0];
    assert_eq!(image["ref"], "a2");
    assert_eq!(image["cloud"]["state"], "pending");
    let check = json(&[mode, "status", image["ref"].as_str().unwrap()], 0);
    assert_eq!(check["cloud"], image["cloud"]);
    assert_eq!(check["peers"], image["peers"]);
    assert_eq!(check["peers"][0]["scope"], "unknown");
    assert_eq!(check["peers"][0]["state"], "unconfirmed");
}

#[test]
fn a_new_cloud_check_is_not_a_successful_sync() {
    let unknown = json(&["--demo", "status"], 0);
    assert_eq!(
        unknown["coverage"]["last_cloud_check"],
        "2026-12-29T08:31:00+09:00"
    );
    for key in ["last_sync_success", "sync_stop"] {
        assert_eq!(unknown.get(key), Some(&Value::Null));
    }
    let previous = json(&["--demo=recorded", "status"], 0);
    assert_eq!(previous["last_sync_success"], "2026-12-29T08:31:00+09:00");
    assert_eq!(
        previous["coverage"]["last_cloud_check"],
        "2026-12-29T09:12:00+09:00"
    );
    assert_eq!(previous.get("sync_stop"), Some(&Value::Null));
    assert!(
        previous["pending"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "a2")
    );
    let quota = json(&["--demo=quota", "status"], 0);
    assert_eq!(quota["last_sync_success"], previous["last_sync_success"]);
    assert_eq!(
        quota["coverage"]["last_cloud_check"],
        previous["coverage"]["last_cloud_check"]
    );
    assert_eq!(quota["sync_stop"]["reason"], "cloud_full");
    assert_eq!(quota["sync_stop"]["at"], "2026-12-29T09:13:00+09:00");
    assert_eq!(quota["storage"]["cloud"]["available_bytes"], 0);
    assert_eq!(quota["pending"], previous["pending"]);
    let sent = json(&["--demo=quota", "status", "r4"], 0);
    let waiting = json(&["--demo=quota", "status", "a2"], 0);
    assert_eq!(sent["cloud"]["state"], "sent");
    assert_eq!(waiting["cloud"]["state"], "pending");
    let path = json(
        &["--demo=quota", "status", "--path", "パン屋/調査メモ.md"],
        0,
    );
    assert_eq!(path["cloud"], sent["cloud"]);
    let locked = json(&["--demo=locked", "status"], 4);
    for item in [&sent, &waiting, &path, &locked] {
        assert!(item.get("last_sync_success").is_none());
        assert!(item.get("sync_stop").is_none());
    }
}

#[test]
fn an_expired_login_does_not_erase_prior_observations() {
    let args = ["--demo=unverified", "status"];
    let summary = json(&args, 0);
    assert_eq!(summary["last_sync_success"], "2026-12-29T08:30:00+09:00");
    assert_eq!(
        summary["coverage"]["last_cloud_check"],
        "2026-12-29T08:31:00+09:00"
    );
    assert_eq!(summary["sync_stop"]["at"], "2026-12-29T08:45:00+09:00");
    assert_eq!(summary["sync_stop"]["reason"], "auth_expired");
    assert!(
        summary["coverage"]["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "sync_unverified")
    );
    let plain = text(&args);
    for field in ["08:30:00", "08:31:00", "08:45:00", "認証"] {
        assert!(plain.contains(field), "missing {field}");
    }
    let unrelated = json(&["--demo=partial", "status"], 0);
    assert_eq!(unrelated["storage"]["local"]["available_bytes"], 0);
    assert_eq!(unrelated.get("sync_stop"), Some(&Value::Null));
}

#[test]
fn log_continuation_keeps_coverage_but_a_new_cutoff_changes_it() {
    for mode in ["--demo=recorded", "--demo=quota"] {
        let first = json(&[mode, "log", "today", "--limit", "1"], 0);
        assert_eq!(
            first["coverage"]["exclusions"],
            serde_json::json!(["scan_pending"])
        );
        assert_eq!(first["items"][0]["ref"], "r4");
        let mut page = first.clone();
        for expected in ["a2", "a1"] {
            let cursor = page["next_cursor"].as_str().unwrap();
            let args = [mode, "log", "today", "--limit", "1", "--cursor", cursor];
            let next = json(&args, 0);
            assert_eq!(next["coverage"], first["coverage"]);
            assert_eq!(next["range"], first["range"]);
            assert!(next.get("overview").is_none());
            assert_eq!(next["items"][0]["ref"], expected);
            let plain = text(&args);
            assert!(plain.contains("scan_pending"));
            assert!(!plain.contains("資料.png"));
            page = next;
        }
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
        let filtered = json(&[mode, "log", "today", "--before", "r4", "--limit", "1"], 0);
        assert_eq!(filtered["items"][0]["ref"], "a2");
        assert_eq!(filtered["coverage"]["exclusions"], serde_json::json!([]));
    }
}

#[test]
fn the_practice_exercise_separates_a_proposal_and_a_recorded_result() {
    let mode = "--demo=practice";
    let log = json(&[mode, "log", "yesterday"], 0);
    let hours = log["overview"].as_array().unwrap();
    assert_eq!(hours[0]["count"], 5);
    assert_eq!(hours[0]["samples"].as_array().unwrap().len(), 1);
    let latest = hours[0]["samples"][0]["ref"].as_str().unwrap();
    let notes = json(&[mode, "log", "--file", latest], 0);
    let items = notes["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    let refs: Vec<_> = items.iter().map(|v| v["ref"].as_str().unwrap()).collect();
    assert_eq!(refs, ["p1", "p2", "p3", "p4", "p5"]);
    let current = json(&[mode, "search", "風防"], 0);
    assert_eq!(current["items"], serde_json::json!([]));
    let history = json(&[mode, "search", "風防", "--history"], 0);
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(history["items"][0]["ref"], refs[1]);
    let before = json(&[mode, "show", refs[1], "--lines", "3-3"], 0);
    assert_eq!(
        before["items"][0]["text"],
        "風防を付けて同じ場所で30秒録り直してみよう。"
    );
    let now = json(&[mode, "show", latest, "--lines", "3-3"], 0);
    assert_eq!(
        now["items"][0]["text"],
        "余白を12ミリに広げると凡例まで印刷できた。"
    );
    let help = text(&[mode, "--help"]);
    for spoiler in ["風防", "野外録音", "読書会", "凡例", "p2", "p5"] {
        assert!(!help.contains(spoiler));
    }
}
