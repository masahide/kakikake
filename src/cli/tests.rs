use super::*;
use serde_json::Value;

fn execute(args: &[&str]) -> Output {
    dispatch(
        args.iter().map(OsString::from).collect(),
        None,
        Language::Ja,
    )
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
fn help_is_scoped_to_the_command_even_with_global_options() {
    let topics = [
        ("vault", "--include-existing"),
        ("scan", "保存済み"),
        ("replacement", "replacement hold"),
        ("status", "--path"),
        ("watch", "--sync-interval-secs"),
        ("sync", "--same"),
        ("log", "--last-active-day"),
        ("show", "--lines"),
        ("search", "--history"),
        ("add", "--new"),
        ("backup", "backup verify"),
        ("restore", "--from"),
    ];
    for (name, example) in topics {
        let out = json_output(&["--json", "--vault", "sync", name, "--help"], 0);
        assert_eq!(out["command"], "help");
        assert_eq!(out["topic"], name);
        let usage = out["usage"].as_str().unwrap();
        assert!(usage.contains(example), "{name}");
        assert_eq!(execute(&[name, "-h"]).stdout, usage);
    }
    for args in [&["--help"][..], &["show", "--help"], &["restore", "--help"]] {
        assert!(execute(args).stdout.contains("バージョンID"));
    }
    let logs = execute(&["--vault=log", "watch", "logs", "--help"]);
    assert!(logs.stdout.contains("watch logs -n 0 -f"));
    assert!(!logs.stdout.contains("--key-file"));
}

#[test]
fn every_command_has_matching_help_in_both_languages() {
    use clap::CommandFactory;
    use std::collections::BTreeSet;

    let option = regex::Regex::new(r"--[a-z][a-z-]*").unwrap();
    let flags = |usage: &str| {
        option
            .find_iter(usage)
            .map(|m| m.as_str().to_owned())
            .collect::<BTreeSet<_>>()
    };
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        let en = json_output(
            &["--vault", "log", name, "--help", "--lang=en", "--json"],
            0,
        );
        let ja = json_output(&["--lang", "ja", "--json", name, "-h"], 0);
        assert_eq!(en["topic"], name);
        assert_eq!(ja["topic"], name);
        let usage = en["usage"].as_str().unwrap();
        assert_eq!(usage, execute(&["--lang", "en", name, "-h"]).stdout);
        assert!(usage.contains(&format!("kakikake {name}")), "{name}");
        let japanese = ja["usage"].as_str().unwrap();
        assert_ne!(usage, japanese, "{name}");
        assert_eq!(flags(usage), flags(japanese), "{name}");
    }
    let nested = execute(&["--vault=sync", "watch", "logs", "--lang", "en", "-h"]);
    assert!(nested.stdout.contains("Automatic recording and sync"));
}

#[test]
fn language_selection_applies_to_errors_without_echoing_the_input() {
    let private = "private\u{1b}[31m";
    let err = json_output(&["--lang=en", "log", "--limit", private, "--json"], 2);
    assert_eq!(err["command"], "log");
    assert_eq!(err["error"]["code"], "invalid_argument");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Invalid argument")
    );
    assert!(!err.to_string().contains("private"));
    for args in [
        &["--lang", private, "--help", "--json"][..],
        &["--lang", "en", "watch", "status", "--lang=ja", "--json"],
        &["--json", "vault", "--lang=ja", "list", "--lang", "ja"],
        &["--help", "--json", "--lang="],
        &["--json", "--lang"],
    ] {
        let invalid = json_output(args, 2);
        assert_eq!(invalid["error"]["code"], "invalid_argument");
        assert!(!invalid.to_string().contains("private"));
    }
    assert!(
        execute(&["--lang", "en", "--bad"])
            .stderr
            .contains("Invalid argument")
    );
    assert!(
        execute(&["--bad", "--", "--lang=en"])
            .stderr
            .contains("引数")
    );
}

#[test]
fn help_and_errors_never_echo_supplied_paths_or_search_terms() {
    let raw = "非公開\u{1b}[31m";
    let help = json_output(&["--vault", raw, "search", raw, "--help", "--json"], 0);
    assert_eq!(help["topic"], "search");
    assert!(!help.to_string().contains("非公開"));
    for args in [
        &["log", "--limit", raw][..],
        &["status", raw, "--path", raw],
        &["show", raw, "--lines", raw, "--compare", raw],
        &["search", raw, "--unknown"],
        &["watch", "logs", "-n", raw],
        &["log", "today", "--last-active-day"],
        &["log", "--cursor", raw, "--cursor", raw],
        &["search", raw, "--cursor", "--unrecognized"],
        &[raw],
    ] {
        let mut flags = args.to_vec();
        flags.push("--json");
        let invalid = json_output(&flags, 2);
        assert_eq!(invalid["error"]["code"], "invalid_argument");
        assert!(!invalid.to_string().contains("非公開"));
        let text = execute(args);
        assert_eq!(text.code, 2);
        assert!(text.stdout.is_empty() && !text.stderr.contains("非公開"));
    }
}

#[test]
fn duplicate_global_options_always_return_one_safe_error() {
    for args in [
        &["--json", "log", "yesterday", "--json"][..],
        &["--json", "--json", "log", "yesterday"],
        &["log", "yesterday", "--json", "--json"],
        &["--vault", "a", "log", "--vault=b", "--json"],
        &["--vault=a", "watch", "--json", "logs", "--vault", "b"],
    ] {
        let err = json_output(args, 2);
        assert_eq!(err["error"]["code"], "invalid_argument");
        assert_eq!(err["items"], serde_json::json!([]));
    }
}

#[test]
fn option_terminator_also_ends_global_flag_detection_on_errors() {
    let invalid = execute(&["unknown", "--", "--json"]);
    assert_eq!(invalid.code, 2);
    assert!(invalid.stdout.is_empty() && !invalid.stderr.is_empty());
    let args = [
        "kakikake",
        "search",
        "--",
        "--json",
        "--vault=log",
        "--lang=en",
    ];
    let cli = Cli::try_parse_from(args).unwrap();
    assert!(!cli.json && cli.vault.is_none() && cli.lang.is_none());
    let Some(Command::Search { filters, .. }) = cli.command else {
        panic!("search");
    };
    assert_eq!(filters.terms, ["--json", "--vault=log", "--lang=en"]);
}
