use super::*;

const PRACTICE: &str = "--demo=practice";

fn run_json(args: &[&str]) -> Value {
    let mut command = vec![PRACTICE];
    command.extend_from_slice(args);
    command.push("--json");
    json_output(&command, 0)
}

#[test]
fn practice_help_only_announces_the_option() {
    for args in [&["--help"][..], &[PRACTICE, "--help", "--json"]] {
        let help = execute(args);
        assert_eq!(help.code, 0);
        assert!(help.stdout.contains("--demo=practice") && help.stdout.contains("初見で試す"));
        for clue in [
            " メモ.md",
            "風防",
            "凡例",
            "録音",
            "読書会",
            "p1",
            "p2",
            "p3",
            "p4",
            "p5",
            "15:",
            "16:",
        ] {
            assert!(!help.stdout.contains(clue));
        }
    }
}

#[test]
fn practice_log_uses_the_standard_overview_and_page_order() {
    let first = run_json(&["log", "yesterday"]);
    let overview = &first["overview"];
    assert_eq!(overview.as_array().unwrap().len(), 2);
    assert_eq!(overview[0]["count"], 5);
    assert_eq!(
        overview[0]["samples"],
        json!([{"ref":"p5","path":"メモ.md"}])
    );
    assert_eq!(overview[1]["count"], 28);
    assert_eq!(
        overview[1]["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| &s["ref"])
            .collect::<Vec<_>>(),
        ["x26", "x27", "x28"]
    );
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = run_json(&["log", "yesterday", "--cursor", cursor]);
    assert!(second.get("overview").is_none() && second["next_cursor"].is_null());
    assert_eq!(first["items"].as_array().unwrap().len(), 20);
    let rows: Vec<_> = [&second, &first]
        .into_iter()
        .flat_map(|p| p["items"].as_array().unwrap())
        .collect();
    assert_eq!(rows.len(), 33);
    for (i, row) in rows[5..].iter().enumerate() {
        let n = i + 1;
        assert_eq!(row["ref"], format!("x{n}"));
        assert_eq!(row["path"], format!("別件/{n}.png"));
        assert_eq!(row["recorded_at"], format!("2026-12-28T16:{i:02}:00+09:00"));
        assert_eq!(row["kind"], "image");
    }
    let wrong = json_output(
        &["--demo", "log", "yesterday", "--cursor", cursor, "--json"],
        2,
    );
    assert_eq!(wrong["error"]["code"], "invalid_cursor");
}

#[test]
fn practice_history_keeps_original_sources_and_direct_parents() {
    let log = run_json(&["log", "--file", "p5"]);
    let rows = log["items"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (i, row) in rows.iter().enumerate() {
        let id = format!("p{}", i + 1);
        assert_eq!(row["ref"], id);
        assert_eq!(row["current_refs"], json!(["p5"]));
        assert_eq!(row["device"], "自宅");
        assert_eq!(row["path"], "メモ.md");
        let minute = [6, 11, 20, 24, 32][i];
        assert_eq!(
            row["recorded_at"],
            format!("2026-12-28T15:{minute:02}:00+09:00")
        );
        assert_eq!(
            row["change"],
            ["created", "appended", "modified", "appended", "appended"][i]
        );
        let show = run_json(&["show", &id]);
        let prior = if i == 0 {
            json!([])
        } else {
            json!([format!("p{i}")])
        };
        assert_eq!(show["items"][0]["previous_refs"], prior);
    }
    assert_eq!(run_json(&["search", "風防"])["items"], json!([]));
    let earlier = run_json(&["search", "風防", "--history"]);
    assert_eq!(earlier["items"].as_array().unwrap().len(), 1);
    assert_eq!(earlier["items"][0]["ref"], "p2");
    let grouped = run_json(&["search", "凡例", "--history"]);
    let hits = grouped["items"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    for (row, start, end, count) in [(&hits[0], "p4", "p5", 2), (&hits[1], "p3", "p3", 1)] {
        assert_eq!(row["first_ref"], start);
        assert_eq!(row["ref"], end);
        assert_eq!(row["version_count"], count);
    }
}

#[test]
fn practice_status_uses_local_evidence_only() {
    let path = |file, code| {
        let out = execute(&[PRACTICE, "status", "--path", file, "--json"]);
        assert_eq!(out.code, code);
        serde_json::from_str::<Value>(&out.stdout).unwrap()
    };
    let note = path("メモ.md", 0);
    assert!(note["coverage"]["last_cloud_check"].is_null());
    assert_eq!(note["working_copy"]["state"], "matched");
    assert_eq!(note["ref"], "p5");
    assert_eq!(note["cloud"]["state"], "unconfirmed");
    assert_eq!(note["peers"], json!([]));
    let image = path("別件/1.png", 1);
    assert_eq!(image["working_copy"]["reason"], "not_downloaded");
    assert!(image["cloud"].is_null());
}
