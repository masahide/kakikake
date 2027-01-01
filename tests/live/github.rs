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

static BINARY: OnceLock<Vec<u8>> = OnceLock::new();

fn blocked(
    action: &str,
    flags: &[&str],
    replies: &[Value],
    code: i32,
    reason: &str,
    calls: &[&str],
) {
    blocked_at("owner/notes", action, flags, replies, code, reason, calls);
}

fn blocked_at(
    repository: &str,
    action: &str,
    flags: &[&str],
    replies: &[Value],
    code: i32,
    reason: &str,
    calls: &[&str],
) {
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let dir = temp.path();
    let pc = Pc::local(&temp);
    if repository.contains("ghe.example.test") {
        fs::write(dir.join("host"), "ghe.example.test").unwrap();
        fs::write(
            dir.join("hosts.json"),
            r#"["github.com","ghe.example.test"]"#,
        )
        .unwrap();
    }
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
        .env("GH_HOST", "different.example.test")
        .env("GH_REPO", "other/repo")
        .args(["setup", action])
        .arg(&pc.root)
        .args(["--github", repository, "--non-interactive", "--json"])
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

#[test]
fn enterprise_uses_selected_host_for_private_creation_rechecks_and_join() {
    blocked_at(
        "https://ghe.example.test/owner/notes",
        "init",
        &["--create-private-repo"],
        &[Value::Null, Value::Null, Value::Null, repository()],
        6,
        "github_repository_changed",
        &["inspect", "inspect", "create", "inspect"],
    );
    blocked_at(
        "git@ghe.example.test:owner/notes.git",
        "join",
        &["--1password"],
        &[repository()],
        3,
        "github_sync_missing",
        &["inspect"],
    );
}

#[test]
fn require_exact_enterprise_login_before_registering_or_using_a_key() {
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let dir = temp.path();
    let pc = Pc::local(&temp);
    let url = "https://ghe.example.test/owner/notes";
    fs::write(dir.join("host"), "ghe.example.test").unwrap();
    fs::write(
        dir.join("hosts.json"),
        r#"["ghe.example.test.other","github.com"]"#,
    )
    .unwrap();
    let key = dir.join("unused.key");
    for action in ["setup", "vault"] {
        let mut command = pc.command();
        command
            .env("PATH", dir)
            .args([action, "init"])
            .arg(&pc.root)
            .arg("--key-file")
            .arg(&key)
            .arg("--json");
        if action == "setup" {
            command.args(["--github", url, "--non-interactive"]);
        } else {
            command.args(["--git", url, "--private", "--device", "Test"]);
        }
        let out = command.output().unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(7), "{reply}");
        assert_eq!(reply["error"]["reason"], "github_host_login_required");
        assert!(!key.exists());
        assert!(!dir.join("calls").exists());
    }
    assert_eq!(
        fs::read_to_string(dir.join("auth.log"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["ghe.example.test", "ghe.example.test"]
    );
}

#[test]
fn preview_is_offline_and_doctor_lists_only_valid_hosts() {
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let dir = temp.path();
    let pc = Pc::local(&temp);
    let out = pc
        .command()
        .env("PATH", dir)
        .args(["setup", "init"])
        .arg(&pc.root)
        .args([
            "--github",
            "ghe.example.test/owner/notes",
            "--ssh",
            "--dry-run",
            "--json",
            "--key-file",
        ])
        .arg(dir.join("unused.key"))
        .output()
        .unwrap();
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(plan["github_url"], "https://ghe.example.test/owner/notes");
    assert_eq!(plan["git_protocol"], "ssh");
    assert!(!dir.join("auth.log").exists());
    fs::write(
        dir.join("hosts.json"),
        r#"["github.com","GHE.example.test","not/a/host","github.com"]"#,
    )
    .unwrap();
    let out = pc
        .command()
        .env("PATH", dir)
        .args(["setup", "doctor", "--json"])
        .output()
        .unwrap();
    let doctor: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doctor["github"], true);
    assert_eq!(
        doctor["github_hosts"],
        json!(["ghe.example.test", "github.com"])
    );
}
