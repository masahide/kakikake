use super::*;

const NEXT: &str = "次の指定を付けてください。すでに指定している場合は前の値を置き換えてください。";

#[test]
fn log_cursor_keeps_the_original_scope_and_an_explicit_before_changes_it() {
    for before in [false, true] {
        let mut args = vec!["--demo=recorded", "log", "today", "--limit", "1"];
        let mut ids = &["r4", "a2", "a1"][..];
        let exclusions = if before {
            args.extend(["--before", "r4"]);
            ids = &ids[1..];
            json!([])
        } else {
            json!(["scan_pending"])
        };
        let mut cursor = None;
        let mut initial = None;
        for (i, id) in ids.iter().enumerate() {
            let mut page = args.clone();
            if let Some(token) = cursor.as_deref() {
                page.extend(["--cursor", token]);
            }
            let plain = execute(&page);
            page.push("--json");
            let result = json_output(&page, 0);
            assert_eq!(result["items"][0]["ref"], *id);
            assert_eq!(result["items"].as_array().unwrap().len(), 1);
            assert_eq!(result.get("overview").is_some(), i == 0);
            assert_eq!(result["coverage"]["exclusions"], exclusions, "{id}");
            let first = initial.get_or_insert_with(|| result.clone());
            assert_eq!(result["coverage"], first["coverage"]);
            assert_eq!(result["range"], first["range"]);
            assert_eq!(plain.code, 0);
            assert_eq!(plain.stdout.contains("判定待ち"), !before);
            assert_eq!(plain.stdout.contains("時台"), i == 0);
            for marker in ["r5", "資料.png"] {
                assert!(!result.to_string().contains(marker) && !plain.stdout.contains(marker));
            }
            cursor = result["next_cursor"].as_str().map(String::from);
            assert_eq!(cursor.is_some(), i + 1 < ids.len());
        }
    }
}

#[test]
fn log_partial_diagnostics_and_exit_code_survive_to_the_last_page() {
    use kakikake::policy::ScanState;
    let scenario = Scenario::Standard;
    let mut reader = demo::reader(scenario);
    reader
        .set_policy(demo::lookup("x999"), ScanState::Pending)
        .unwrap();
    reader
        .set_policy(demo::lookup("x1000"), ScanState::Failed)
        .unwrap();
    let filters = LogFilters {
        day: None,
        last_active_day: true,
        before: None,
        file: None,
        path: Some("別件".into()),
        device: Some("自宅".into()),
        limit: 400,
    };
    let mut cursor = None;
    for oldest in ["x599", "x199", "x1"] {
        let mut page = |json| {
            pages::log_from(&mut reader, scenario, &filters, cursor.as_deref(), json).unwrap()
        };
        let out = page(true);
        assert_eq!(out.code, 8, "{oldest}");
        let result: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(result["items"][0]["ref"], oldest);
        assert_eq!(result["coverage"]["exclusions"], json!(["scan_pending"]));
        assert_eq!(result["coverage"]["issues"], json!([{"code":"unreadable"}]));
        assert_eq!(result["error"]["code"], "partial_result");
        let plain = page(false);
        assert_eq!(plain.code, 8);
        assert!(plain.stdout.contains("判定待ち") && plain.stdout.contains("読み取り失敗"));
        cursor = result["next_cursor"].as_str().map(String::from);
    }
    assert!(cursor.is_none());
    let earlier = LogFilters {
        before: Some("x998".into()),
        ..filters
    };
    let out = pages::log_from(&mut reader, scenario, &earlier, None, true).unwrap();
    assert_eq!(out.code, 0);
    let page: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(page["coverage"]["exclusions"], json!([]));
    assert_eq!(page["coverage"]["issues"], json!([]));
}

#[test]
fn log_rejects_a_valid_token_if_its_id_is_no_longer_a_page_boundary() {
    let scenario = Scenario::Recorded;
    let filters = LogFilters {
        day: Some("today".into()),
        last_active_day: false,
        before: None,
        file: None,
        path: None,
        device: None,
        limit: 2,
    };
    let mut reader = demo::reader(scenario);
    let first = pages::log_from(&mut reader, scenario, &filters, None, true).unwrap();
    let page: Value = serde_json::from_str(&first.stdout).unwrap();
    assert_eq!(page["items"][0]["ref"], "a2");
    let token = page["next_cursor"].as_str().unwrap();
    // 位置が先頭になった場合、位置自体が消えた場合、区切りがずれた場合。
    for removed in ["a1", "a2", "r4"] {
        let mut changed = demo::reader(scenario);
        changed.prune(demo::lookup(removed)).unwrap();
        assert!(matches!(
            pages::log_from(&mut changed, scenario, &filters, Some(token), true),
            Err(QueryError::InvalidCursor)
        ));
    }
}

#[test]
fn log_explains_page_order_and_points_to_older_records_only_when_available() {
    for (demo, limit) in [("--demo", "1000"), ("--demo=practice", "20")] {
        let mut args = vec![demo, "log", "yesterday", "--limit", limit];
        let first = execute(&args);
        args.push("--json");
        let page = json_output(&args, 0);
        let cursor = page["next_cursor"].as_str().unwrap();
        assert!(
            first
                .stdout
                .contains(&format!("詳細  {limit}件（このページ内は古い順）"))
        );
        assert!(first.stdout.ends_with(&format!(
            "\nさらに古い記録があります。{NEXT}\n--cursor {cursor}\n"
        )));
        args.pop();
        args.extend(["--cursor", cursor]);
        let last = execute(&args);
        assert_eq!(last.code, 0);
        assert!(last.stdout.contains("件（このページ内は古い順）"));
        for hint in ["さらに古い記録", "続きがあります", "--cursor"] {
            assert!(!last.stdout.contains(hint));
        }
    }
}

#[test]
fn empty_log_and_search_keep_their_own_wording() {
    let empty = execute(&["--demo", "log", "today"]);
    assert!(
        empty
            .stdout
            .ends_with("このPCで確認できた範囲では、条件に合う記録は0件です。\n")
    );
    assert!(!empty.stdout.contains("詳細  "));
    let search = execute(&["--demo", "search", ".png"]);
    assert!(search.stdout.contains("検索結果  20件（新しい順）"));
    assert!(
        search
            .stdout
            .contains(&format!("\n続きがあります。{NEXT}\n--cursor "))
    );
    let none = execute(&["--demo", "search", "該当のない語"]);
    assert!(none.stdout.ends_with("0件です。\n"));
    for result in [empty, none] {
        assert!(!result.stdout.contains(NEXT) && !result.stdout.contains("--cursor"));
    }
}

#[test]
fn replacing_the_cursor_reaches_the_third_page_but_adding_a_second_is_invalid() {
    for (command, term, prefix, first_ids) in [
        (
            "log",
            "yesterday",
            "さらに古い記録があります。",
            ["x601", "x201", "x1"],
        ),
        (
            "search",
            ".png",
            "続きがあります。",
            ["x1000", "x600", "x200"],
        ),
    ] {
        let base = ["--demo", command, term, "--path", "別件", "--limit", "400"];
        let mut cursor = None;
        for (index, first_id) in first_ids.iter().enumerate() {
            let mut args = base.to_vec();
            if let Some(previous) = cursor.as_deref() {
                args.extend(["--cursor", previous]);
            }
            let plain = execute(&args);
            assert_eq!(plain.code, 0);
            args.push("--json");
            let page = json_output(&args, 0);
            assert_eq!(page["items"][0]["ref"], *first_id);
            if index == 2 {
                assert!(page["next_cursor"].is_null());
                for hint in [prefix, NEXT, "--cursor"] {
                    assert!(!plain.stdout.contains(hint));
                }
                break;
            }
            let next = page["next_cursor"].as_str().unwrap();
            assert!(
                plain
                    .stdout
                    .ends_with(&format!("\n{prefix}{NEXT}\n--cursor {next}\n"))
            );
            if index == 1 {
                args.pop();
                args.extend(["--cursor", next]);
                assert_eq!(execute(&args).code, 2);
                args.push("--json");
                assert_eq!(json_output(&args, 2)["error"]["code"], "invalid_argument");
            }
            cursor = Some(next.to_owned());
        }
    }
}
