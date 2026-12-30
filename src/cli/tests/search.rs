use super::*;

#[test]
fn search_requires_a_demo_and_nonempty_terms_and_never_echoes_bad_input() {
    for args in [
        vec!["search", "個人用の語"],
        vec!["--demo", "search"],
        vec!["--demo", "search", ""],
        vec!["--demo", "search", "個人用の語", "--limit", "0"],
        vec!["--demo=withheld", "search", "個人用の語", "--demo"],
        vec!["--demo", "search", "個人用の語", "--path", ""],
    ] {
        let plain = execute(&args);
        assert_eq!(plain.code, 2);
        assert!(plain.stdout.is_empty() && !plain.stderr.contains("個人用の語"));
        let mut args = args;
        args.push("--json");
        let value = json_output(&args, 2);
        assert_eq!(value["command"], "search");
        assert_eq!(value["error"]["code"], "invalid_argument");
        assert!(!value.to_string().contains("個人用の語"));
    }
}

#[test]
fn literal_search_reopens_the_same_lines_and_keeps_filename_separate() {
    let current = json_output(&["--demo", "search", "商品名", "--json"], 0);
    assert_eq!(current["command"], "search");
    assert_eq!(current["items"], json!([]));
    let page = json_output(
        &[
            "--demo",
            "--json",
            "search",
            "作業中.md",
            "商品名",
            "--history",
        ],
        0,
    );
    let hit = &page["items"][0];
    assert_eq!(hit["ref"], "r2");
    assert_eq!(hit["is_current"], false);
    assert_eq!(hit["is_deleted"], false);
    assert_eq!(hit["matches"][0]["field"], "name");
    assert_eq!(hit["matches"][0]["excerpt"], "作業中.md");
    let line = json_output(&["--demo", "show", "r2", "--lines", "2-2", "--json"], 0);
    assert_eq!(
        hit["matches"][1],
        json!({"field":"body","line":2,"excerpt":line["items"][0]["text"]})
    );
    let mut args = vec!["--demo", "search", "画面\nスマホ", "--history"];
    let plain = execute(&args);
    assert_eq!(plain.code, 0);
    for part in [
        "r2",
        "過去",
        "1行目",
        "2行目",
        "くるみパンの注文画面",
        "商品名を短くしてみよう",
    ] {
        assert!(plain.stdout.contains(part));
    }
    args.push("--json");
    let page = json_output(&args, 0);
    let hits = &page["items"][0]["matches"];
    assert_eq!(hits[0]["line"], 1);
    assert_eq!(hits[1]["line"], 2);
    assert_eq!(hits.as_array().unwrap().len(), 2);
    let page = json_output(
        &["--demo", "search", "画面\r\nスマホ", "--history", "--json"],
        0,
    );
    assert_eq!(page["items"], json!([]));
}

#[test]
fn grouped_history_pages_keep_sources_and_use_the_last_lines() {
    let args = [
        "--demo=history",
        "search",
        "商品名",
        "値段",
        "--history",
        "--limit",
        "1",
    ];
    let plain = execute(&args);
    assert_eq!(plain.code, 0);
    for part in ["h1", "h20", "20版", "現在", "2行目", "--cursor"] {
        assert!(plain.stdout.contains(part), "{part}");
    }
    let mut args = args.to_vec();
    args.push("--json");
    let page = json_output(&args, 0);
    let hit = &page["items"][0];
    assert_eq!(hit["ref"], "h20");
    assert_eq!(hit["first_ref"], "h1");
    assert_eq!(hit["version_count"], 20);
    assert_eq!(hit["is_current"], true);
    assert_eq!(hit["matches"][0]["line"], 2);
    let token = page["next_cursor"].as_str().unwrap();
    assert!(plain.stdout.contains(token));
    assert!(!token.contains("商品名") && !token.contains("値段"));
    args.extend(["--cursor", token]);
    let old = json_output(&args, 0);
    assert_eq!(old["items"][0]["ref"], "r0");
    assert_eq!(old["items"][0]["path"], "通販/調査.md");
    assert_eq!(old["items"][0]["is_current"], false);
    assert_eq!(old["items"][0]["version_count"], 1);
    assert!(old["next_cursor"].is_null());
    let scoped = json_output(
        &[
            "--demo=history",
            "search",
            "商品名",
            "値段",
            "--history",
            "--path",
            "通販",
            "--json",
        ],
        0,
    );
    assert_eq!(scoped["items"], old["items"]);
}

#[test]
fn continuation_is_bound_to_the_demo_command_and_every_search_option() {
    let args = [
        "--demo=history",
        "search",
        "商品名",
        "値段",
        "--history",
        "--limit",
        "1",
        "--json",
    ];
    let page = json_output(&args, 0);
    let token = page["next_cursor"].as_str().unwrap();
    let log = json_output(&["--demo=history", "log", "--limit", "1", "--json"], 0);
    for value in [
        "",
        "-invalid",
        "999999999999999",
        "d1-ffff-0000000000000000",
        log["next_cursor"].as_str().unwrap(),
    ] {
        let mut altered = args.to_vec();
        altered.extend(["--cursor", value]);
        assert_eq!(json_output(&altered, 2)["error"]["code"], "invalid_cursor");
    }
    for mut altered in [
        vec!["--demo=history", "log", "--limit", "1"],
        vec![
            "--demo",
            "search",
            "商品名",
            "値段",
            "--history",
            "--limit",
            "1",
        ],
        vec![
            "--demo=history",
            "search",
            "商品名",
            "--history",
            "--limit",
            "1",
        ],
        vec!["--demo=history", "search", "商品名", "値段", "--limit", "1"],
        vec![
            "--demo=history",
            "search",
            "商品名",
            "値段",
            "--history",
            "--limit",
            "2",
        ],
        vec![
            "--demo=history",
            "search",
            "商品名",
            "値段",
            "--history",
            "--limit",
            "1",
            "--deleted",
        ],
        vec![
            "--demo=history",
            "search",
            "商品名",
            "値段",
            "--history",
            "--limit",
            "1",
            "--path",
            "通販",
        ],
    ] {
        altered.extend(["--cursor", token, "--json"]);
        let reply = json_output(&altered, 2);
        assert_eq!(reply["error"]["code"], "invalid_cursor");
        assert_eq!(reply["items"], json!([]));
    }
}

#[test]
fn deleted_versions_and_unresolved_conflicts_are_explicit() {
    for (flags, ids) in [
        (vec![], vec![]),
        (vec!["--history"], vec![]),
        (vec!["--deleted"], vec!["d2"]),
        (vec!["--deleted", "--history"], vec!["d2", "d1"]),
    ] {
        let mut args = vec!["--demo=history", "search", "納品"];
        args.extend(flags);
        if !ids.is_empty() {
            assert!(execute(&args).stdout.contains("削除済み"));
        }
        args.push("--json");
        let result = json_output(&args, 0);
        let items = result["items"].as_array().unwrap();
        assert_eq!(items.len(), ids.len());
        for (item, id) in items.iter().zip(ids) {
            assert_eq!(item["ref"], id);
            assert_eq!(item["is_current"], false);
            assert_eq!(item["is_deleted"], true);
        }
    }
    let args = ["--demo=conflict", "search", "南風"];
    let plain = execute(&args);
    assert!(
        plain.stdout.contains("競合中")
            && plain.stdout.contains("c1")
            && plain.stdout.contains("c2")
    );
    let mut args = args.to_vec();
    args.push("--json");
    let page = json_output(&args, 0);
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["conflicted"], true);
    assert_eq!(page["items"][0]["current_refs"], json!(["c1", "c2"]));
}

#[test]
fn hidden_and_absent_words_have_identical_outputs_including_diagnostics() {
    for (demo, reason, code) in [
        ("--demo=withheld", "content_withheld", 0),
        ("--demo=pending", "scan_pending", 0),
        ("--demo=partial", "content_withheld", 8),
    ] {
        for json in [true, false] {
            let search = |term| {
                let mut args = vec![demo, "search", term, "--history"];
                if json {
                    args.push("--json");
                }
                execute(&args)
            };
            let a = search("灯台のしおり");
            let b = search("無関係の語");
            assert_eq!(a.code, code);
            assert_eq!(
                (a.code, &a.stdout, &a.stderr),
                (b.code, &b.stdout, &b.stderr)
            );
            let both = format!("{}{}", a.stdout, a.stderr);
            assert!(both.contains(reason));
            assert_eq!(both.contains("unreadable"), code == 8);
            for marker in ["灯台のしおり", "内海", "浜辺端末", "s1", "t1"] {
                assert!(!both.contains(marker));
            }
        }
    }
}

#[test]
fn withheld_records_cannot_escape_via_comparison_log_or_related_ids() {
    for demo in ["--demo=withheld", "--demo=partial"] {
        for (base, target) in [("s1", "s2"), ("s2", "s1")] {
            let result = json_output(&[demo, "show", base, "--compare", target, "--json"], 4);
            assert_eq!(result["items"], json!([]));
            assert_eq!(result["error"]["code"], "content_withheld");
            assert!(!result.to_string().contains("diff"));
        }
        let line = json_output(&[demo, "show", "s1", "--lines", "1-2", "--json"], 4);
        assert_eq!(line["items"], json!([]));
        let mixed = json_output(&[demo, "show", "s1", "s2", "--json"], 8);
        assert_eq!(mixed["coverage"]["issues"][0]["request_index"], 0);
        assert_eq!(mixed["items"][0]["ref"], "s2");
        assert_eq!(mixed["items"][0]["previous_refs"], json!([]));
        let log = json_output(
            &[demo, "log", "yesterday", "--json"],
            if demo == "--demo=partial" { 8 } else { 0 },
        );
        assert_eq!(log["items"][0]["ref"], "s2");
        assert!(log["items"][0]["excerpt"].is_null());
        assert_eq!(log["overview"][0]["count"], 1);
        for marker in ["灯台のしおり", "内海", "浜辺端末", "s1", "t1"] {
            assert!(!mixed.to_string().contains(marker));
            assert!(!log.to_string().contains(marker));
            assert!(!execute(&["--help"]).stdout.contains(marker));
        }
    }
}

#[test]
fn advisory_and_lock_are_distinct_from_read_failures() {
    let out = json_output(
        &[
            "--demo=unverified",
            "search",
            "商品名",
            "--history",
            "--json",
        ],
        0,
    );
    assert_eq!(
        out["coverage"]["issues"],
        json!([{"code":"sync_unverified"}])
    );
    assert_eq!(out["items"][0]["ref"], "r2");
    for args in [vec!["log"], vec!["search", "商品名"], vec!["show", "r2"]] {
        let mut input = vec!["--demo=locked", "--json"];
        input.extend(args);
        let out = json_output(&input, 4);
        assert_eq!(out["error"]["code"], "vault_locked");
        assert_eq!(out["items"], json!([]));
        assert!(out["coverage"]["last_cloud_check"].is_null());
    }
}

#[test]
fn partial_results_keep_the_readable_hit_and_only_report_failures_in_scope() {
    let mut args = vec!["--demo=partial", "search", "余白", "--history", "--json"];
    let page = json_output(&args, 8);
    assert_eq!(page["items"][0]["ref"], "s2");
    assert_eq!(page["coverage"]["issues"], json!([{"code":"unreadable"}]));
    assert_eq!(page["coverage"]["exclusions"], json!(["content_withheld"]));
    args.extend(["--path", "編集"]);
    let scoped = json_output(&args, 0);
    assert_eq!(scoped["coverage"]["issues"], json!([]));
    assert_eq!(
        scoped["coverage"]["exclusions"],
        page["coverage"]["exclusions"]
    );
    assert_eq!(scoped["items"], page["items"]);
}

#[test]
fn search_treats_flags_after_the_separator_as_literal_terms() {
    let plain = execute(&[
        "--demo=history",
        "search",
        "--",
        "--json",
        "--demo=withheld",
    ]);
    assert_eq!(plain.code, 0);
    assert!(plain.stdout.contains("0件"));
    let result = json_output(
        &[
            "--json",
            "--demo=history",
            "search",
            "--",
            "--history",
            "--json",
        ],
        0,
    );
    assert_eq!(result["items"], json!([]));
}
