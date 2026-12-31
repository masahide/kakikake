//! 初回起動と入力の拒否は、登録のない管理領域で実行ファイルを起動して確認する。
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str], expected: i32) -> Output {
    run_with_locale(args, expected, &[])
}

fn run_with_locale(args: &[&str], expected: i32, locale: &[(&str, &str)]) -> Output {
    let isolated = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kakikake"))
        .current_dir(isolated.path())
        .env("KAKIKAKE_HOME", isolated.path().join("home"))
        .env_remove("KAKIKAKE_LANG")
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env_remove("LANG")
        .envs(locale.iter().copied())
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
fn explicit_language_overrides_environment_and_the_first_nonempty_locale_wins() {
    let overview = |args: &[&str], locale: &[(&str, &str)]| {
        let out = run_with_locale(args, 0, locale);
        assert!(out.stderr.is_empty());
        let help = String::from_utf8(out.stdout).unwrap();
        assert!(help.lines().count() <= 25);
        assert!(help.contains("--lang") && help.contains("KAKIKAKE_LANG"));
        help
    };
    let en = overview(&["--lang=en"], &[("KAKIKAKE_LANG", "ja")]);
    let ja = overview(&["--lang", "ja"], &[("KAKIKAKE_LANG", "en")]);
    assert!(en.contains("Getting started") && ja.contains("はじめに"));
    for (vars, expected) in [
        (
            &[("KAKIKAKE_LANG", "EN"), ("LC_ALL", "ja_JP.UTF-8")][..],
            &en,
        ),
        (&[("LC_ALL", "ja-JP"), ("LC_MESSAGES", "en_GB")], &ja),
        (
            &[
                ("LC_ALL", ""),
                ("LC_MESSAGES", "en_GB.UTF-8"),
                ("LANG", "ja"),
            ],
            &en,
        ),
        (&[("KAKIKAKE_LANG", "unknown"), ("LANG", "en-US")], &en),
        (&[("LC_ALL", "C.UTF-8"), ("LANG", "ja")], &en),
        (&[("LANG", "fr_FR.UTF-8")], &en),
    ] {
        assert_eq!(&overview(&["--help"], vars), expected);
    }
}

#[test]
fn localized_json_errors_keep_the_same_machine_readable_fields() {
    let mut en = json(&["--lang=en", "log"], 2);
    let mut ja = json(&["log", "--lang", "ja"], 2);
    assert_eq!(en["error"]["code"], "invalid_argument");
    assert!(
        en["error"]["message"]
            .as_str()
            .unwrap()
            .contains("register a folder")
    );
    assert!(ja["error"]["message"].as_str().unwrap().contains("準備"));
    en["error"]["message"].take();
    ja["error"]["message"].take();
    assert_eq!(en, ja);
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
