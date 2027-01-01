//! Run the real setup command with only the fixture CLI on PATH.
use super::support::{Pc, mock_cli};
use serde_json::{Value, json};
use std::{fs, sync::OnceLock};

fn repository() -> Value {
    json!({
        "nameWithOwner":"owner/notes","id":"R_1","isPrivate":true,
        "visibility":"PRIVATE","isArchived":false,"isEmpty":false,
        "sync":null,"branches":{"totalCount":1},"tags":{"totalCount":0},
        "defaultBranchRef":{"target":{"tree":{"oid":"has-files"},"parents":{"totalCount":0}}}
    })
}

fn blocked(
    action: &str,
    flags: &[&str],
    replies: &[Value],
    code: i32,
    reason: &str,
    calls: &[&str],
) {
    static BINARY: OnceLock<Vec<u8>> = OnceLock::new();
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let dir = temp.path();
    let pc = Pc::local(&temp);
    for (index, repo) in replies.iter().enumerate() {
        let mut response = json!({"data":{"repositoryOwner":{"repository":repo}}});
        if repo.is_null() {
            response["errors"] =
                json!([{"type":"NOT_FOUND","path":["repositoryOwner","repository"]}]);
        }
        fs::write(dir.join(format!("{index}.json")), response.to_string()).unwrap();
    }
    let key = dir.join("unused.key");
    let mut command = pc.command();
    command
        .env("PATH", dir)
        .args(["setup", action])
        .arg(&pc.root)
        .args(["--github", "owner/notes", "--non-interactive", "--json"])
        .args(flags);
    if !flags.contains(&"--1password") {
        command.arg("--key-file").arg(&key);
    }
    let out = command.output().unwrap();
    assert!(out.stderr.is_empty());
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(code), "{reply}");
    assert_eq!(reply["step"], "github");
    assert_eq!(reply["error"]["reason"], reason);
    assert_eq!(
        fs::read_to_string(dir.join("calls"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        calls
    );
    assert!(!key.exists());
    if pc.home.exists() {
        // The final check holds the setup lock, but no folder may be registered.
        for entry in fs::read_dir(pc.home.join("vaults-v1")).unwrap() {
            assert_eq!(entry.unwrap().file_name(), "setup.lock");
        }
    }
}

#[test]
fn inspect_github_before_resolving_one_password() {
    let op = ["--1password"];
    blocked(
        "init",
        &op,
        &[repository()],
        5,
        "github_repository_not_empty",
        &["inspect"],
    );
    blocked(
        "join",
        &op,
        &[repository()],
        3,
        "github_sync_missing",
        &["inspect"],
    );
    let mut repo = repository();
    repo["sync"] = json!({"name":"kakikake-v1"});
    blocked(
        "init",
        &["--1password", "--yes"],
        &[repo],
        6,
        "github_sync_exists",
        &["inspect"],
    );
    let mut public = repository();
    public["visibility"] = json!("PUBLIC");
    public["isPrivate"] = json!(false);
    blocked(
        "init",
        &op,
        &[public],
        5,
        "github_private_required",
        &["inspect"],
    );
    blocked(
        "init",
        &op,
        &[Value::Null],
        3,
        "github_repository_missing",
        &["inspect"],
    );
}

#[test]
fn recheck_the_confirmed_target_before_writing_keys() {
    let mut replaced = repository();
    replaced["id"] = json!("R_2");
    blocked(
        "init",
        &["--yes"],
        &[repository(), replaced],
        6,
        "github_repository_changed",
        &["inspect", "inspect"],
    );
    let mut initial = repository();
    initial["defaultBranchRef"]["target"]["tree"]["oid"] =
        json!("4b825dc642cb6eb9a060e54bf8d69288fbee4904");
    blocked(
        "init",
        &[],
        &[initial, repository()],
        6,
        "github_repository_changed",
        &["inspect", "inspect"],
    );
}

#[test]
fn only_create_a_private_repo_if_still_missing_then_validate_it() {
    let create = ["--create-private-repo"];
    blocked(
        "init",
        &create,
        &[Value::Null, repository()],
        6,
        "github_repository_changed",
        &["inspect", "inspect"],
    );
    blocked(
        "init",
        &create,
        &[Value::Null, Value::Null, Value::Null, repository()],
        6,
        "github_repository_changed",
        &["inspect", "inspect", "create", "inspect"],
    );
}
