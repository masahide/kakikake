use super::*;
use serde_json::{Value, json};

fn execute(args: &[&str]) -> Output {
    run(args.iter().map(OsString::from).collect())
}

fn json_output(args: &[&str], code: u8) -> Value {
    let out = execute(args);
    assert_eq!(out.code, code);
    assert!(out.stderr.is_empty());
    let obj: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(obj["schema_version"], 1);
    assert!(obj["coverage"]["issues"].is_array());
    assert!(obj["items"].is_array());
    obj
}

#[test]
fn help_and_errors_never_echo_arguments_or_give_away_the_target() {
    let help = execute(&[]);
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("--demo log yesterday"));
    assert!(!help.stdout.contains("r2"));
    assert!(!help.stdout.contains("くるみパン"));
    let no_demo = json_output(&["log", "yesterday", "--json"], 2);
    assert_eq!(no_demo["demo"], false);
    assert_eq!(no_demo["items"], json!([]));
    let raw = "非公開\u{1b}[31m";
    let invalid = json_output(&["--demo", "show", "r2", "--lines", raw, "--json"], 2);
    assert_eq!(invalid["command"], "show");
    assert_eq!(invalid["error"]["code"], "invalid_argument");
    assert!(!invalid.to_string().contains("非公開"));
    let text = execute(&["--demo", "log", "--unknown", raw]);
    assert_eq!(text.code, 2);
    assert!(!format!("{}{}", text.stdout, text.stderr).contains("非公開"));
}

#[test]
fn continuation_survives_a_new_reader_but_rejects_other_queries_and_bad_positions() {
    let page = json_output(&["--json", "--demo", "log", "yesterday"], 0);
    assert_eq!(page["demo"], true);
    assert_eq!(page["overview"][0]["count"], 26);
    assert_eq!(
        page["overview"][0]["samples"],
        json!([{"ref":"v25","path":"作業中.md"}])
    );
    assert_eq!(page["items"][0]["ref"], "x981");
    let token = page["next_cursor"].as_str().unwrap();
    let next = json_output(
        &["--demo", "log", "yesterday", "--cursor", token, "--json"],
        0,
    );
    assert!(next.get("overview").is_none());
    assert_eq!(next["items"][0]["ref"], "x961");
    let changed_position = token.replacen("03ee", "03ed", 1);
    for args in [
        vec!["--demo", "log", "yesterday", "--cursor", "--json"],
        vec!["--demo", "log", "yesterday", "--cursor", "-bad", "--json"],
        vec![
            "--demo",
            "log",
            "yesterday",
            "--cursor",
            &changed_position,
            "--json",
        ],
        vec![
            "--demo",
            "log",
            "yesterday",
            "--device",
            "自宅",
            "--cursor",
            token,
            "--json",
        ],
        vec![
            "--demo=missing",
            "log",
            "yesterday",
            "--cursor",
            token,
            "--json",
        ],
        vec!["--demo", "log", "today", "--cursor", token, "--json"],
        vec![
            "--demo",
            "log",
            "yesterday",
            "--limit",
            "19",
            "--cursor",
            token,
            "--json",
        ],
        vec![
            "--demo",
            "log",
            "yesterday",
            "--cursor",
            "999999999999999999999999",
            "--json",
        ],
    ] {
        let bad = json_output(&args, 2);
        assert_eq!(bad["error"]["code"], "invalid_cursor");
    }
}

#[test]
fn malformed_options_and_unsupported_commands_return_structured_errors() {
    for args in [
        vec!["--demo", "log", "--limit", "0"],
        vec!["--demo", "log", "2026-02-30"],
        vec!["--demo", "show", "v1", "v2", "--lines", "1-1"],
        vec![
            "--demo",
            "show",
            "v1",
            "--compare",
            "current",
            "--lines",
            "1-1",
        ],
        vec!["--demo", "sync"],
        vec!["--demo", "add", "非公開の入力"],
        vec!["--demo", "--vault", "非公開の入力", "log"],
    ] {
        let mut args = args;
        args.push("--json");
        let result = json_output(&args, 2);
        assert_eq!(result["error"]["code"], "invalid_argument");
        assert_eq!(result["items"], json!([]));
        assert!(!result.to_string().contains("非公開"));
    }
}

#[test]
fn show_and_missing_use_the_same_safe_response_format() {
    let line = json_output(&["--demo", "show", "r2", "--lines", "2-2", "--json"], 0);
    let row = &line["items"][0];
    assert_eq!(row["recorded_at"], "2026-12-28T17:10:00+09:00");
    assert_eq!(
        row["text"],
        "スマホで値段が見えない。商品名を短くしてみよう"
    );
    let missing = json_output(&["--demo=missing", "show", "r2", "--json"], 3);
    assert_eq!(missing["error"]["code"], "ref_not_found");
    assert_eq!(missing["items"], json!([]));
    let mixed = json_output(&["--demo=missing", "--json", "show", "r2", "v1"], 8);
    assert_eq!(mixed["error"]["code"], "partial_result");
    assert_eq!(mixed["items"][0]["previous_refs"], json!([]));
    assert!(!mixed.to_string().contains("くるみパン"));
    let comparison = json_output(
        &["--demo", "show", "r2", "--compare", "current", "--json"],
        0,
    );
    assert_eq!(comparison["items"][0]["compare_ref"], "v25");
    assert!(
        comparison["items"][0]["diff"]
            .as_str()
            .unwrap()
            .contains("レビュー")
    );
}

#[test]
fn duplicate_demo_is_rejected_before_reading_in_either_output_format() {
    for first in ["--demo=missing", "--demo", "--demo=standard"] {
        for second in ["--demo", "--demo=missing", "--demo=standard"] {
            for args in [
                [first, "show", "r2", second],
                [first, second, "show", "r2"],
                ["show", "r2", first, second],
            ] {
                let mut json_args = args.to_vec();
                json_args.push("--json");
                let reply = json_output(&json_args, 2);
                assert_eq!(reply["error"]["code"], "invalid_argument");
                assert_eq!(reply["items"], json!([]));
                assert_eq!(reply["coverage"]["last_cloud_check"], Value::Null);
                let plain = execute(&args);
                assert_eq!(plain.code, 2);
                assert!(plain.stdout.is_empty());
                assert!(plain.stderr.contains("invalid_argument"));
                for value in ["r2", "作業中.md", "くるみパン", "スマホ", "--demo="] {
                    assert!(!reply.to_string().contains(value));
                    assert!(!plain.stderr.contains(value));
                }
            }
        }
    }
}

#[test]
fn duplicate_json_always_returns_one_json_error() {
    for args in [
        ["--json", "--demo", "log", "yesterday", "--json"],
        ["--demo", "--json", "--json", "log", "yesterday"],
        ["--demo", "log", "yesterday", "--json", "--json"],
    ] {
        let reply = json_output(&args, 2);
        assert_eq!(reply["error"]["code"], "invalid_argument");
        assert_eq!(reply["items"], json!([]));
        assert!(reply.get("overview").is_none());
    }
}

#[test]
fn option_terminator_also_ends_global_flag_detection_on_errors() {
    let no_demo = execute(&["show", "--", "--demo", "--json"]);
    assert_eq!(no_demo.code, 2);
    assert!(no_demo.stdout.is_empty());
    assert!(no_demo.stderr.contains("invalid_argument"));

    let literal = json_output(
        &["--demo=missing", "--json", "show", "--", "--demo", "--json"],
        3,
    );
    assert_eq!(literal["error"]["code"], "ref_not_found");

    let duplicate = execute(&["--demo", "show", "r2", "--demo=missing", "--", "--json"]);
    assert_eq!(duplicate.code, 2);
    assert!(duplicate.stdout.is_empty());
    assert!(duplicate.stderr.contains("invalid_argument"));
}

mod log;
mod practice;
mod search;
mod show_lines;
mod status;
