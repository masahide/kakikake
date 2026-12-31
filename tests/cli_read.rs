//! 初回起動と入力の拒否は、登録のない管理領域で実行ファイルを起動して確認する。
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str], expected: i32) -> Output {
    let isolated = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kakikake"))
        .current_dir(isolated.path())
        .env("KAKIKAKE_HOME", isolated.path().join("home"))
        .args(args)
        .output()
        .expect("launch kakikake");
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{args:?}, stderr = {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!isolated.path().join("home").exists());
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
fn help_and_argument_errors_have_only_their_declared_fields() {
    let fields = |args: &[&str], code| {
        let mut names = json(args, code)
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        names.sort_unstable();
        names
    };
    assert_eq!(
        fields(&["--help"], 0),
        [
            "command",
            "coverage",
            "items",
            "next_cursor",
            "schema_version",
            "topic",
            "usage"
        ]
    );
    assert_eq!(
        fields(&["--unknown-option"], 2),
        ["command", "coverage", "error", "items", "schema_version"]
    );
}

#[test]
fn overview_is_short_and_available_before_registration() {
    let help = text(&[]);
    assert!(help.lines().count() <= 25);
    for s in [
        "vault init",
        "watch start",
        "watch logs -f",
        "sync",
        "log",
        "show",
    ] {
        assert!(help.contains(s));
    }
    for flag in ["-h", "-help", "--help"] {
        assert_eq!(text(&[flag]), help);
        assert_eq!(json(&[flag], 0)["usage"], help);
    }
}

#[test]
fn unknown_flags_cannot_open_a_vault_or_start_a_writer() {
    for args in [
        &["--unknown-option", "log"][..],
        &["log", "--unknown-option=history"],
        &[
            "--unknown-option",
            "vault",
            "init",
            "notes",
            "--device",
            "test",
        ],
        &["--vault", "notes", "watch", "start", "--unknown-option"],
        &["--unknown-option", "--help"],
    ] {
        let out = json(args, 2);
        assert_eq!(out["error"]["code"], "invalid_argument");
        assert_eq!(out["items"], serde_json::json!([]));
        assert!(run(args, 2).stdout.is_empty());
    }
}

#[test]
fn unregistered_reader_explains_how_to_get_started() {
    for args in [&["log", "yesterday"][..], &["show", "--", "--json"]] {
        let output = run(args, 2);
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("vault init")
        );
    }
}
