//! Exercise setup with a local GitHub CLI fixture and no network access.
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
static SSH: OnceLock<Vec<u8>> = OnceLock::new();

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
fn diagnose_gh_on_the_joining_device_before_contacting_the_repo_or_one_password() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    let dir = temp.path();
    let join = |code: &str, reason: &str, hint: &str| {
        let out = pc
            .command()
            .env("PATH", dir)
            .args(["setup", "join"])
            .arg(&pc.root)
            .args([
                "--github",
                "https://github.com/owner/notes",
                "--1password",
                "--non-interactive",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(7));
        assert!(out.stderr.is_empty());
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["step"], "github");
        assert_eq!(reply["status"], "blocked");
        assert_eq!(reply["error"]["code"], code);
        assert_eq!(reply["error"]["reason"], reason);
        assert_eq!(reply["next_action"]["command"], "setup join");
        assert!(
            reply["next_action"]["hint"]
                .as_str()
                .unwrap()
                .contains(hint),
            "{reply}"
        );
        if code != "sync_unavailable" {
            assert_eq!(reply["next_action"]["requires_user"], true);
            assert_eq!(reply["error"]["retryable"], false);
        }
        assert!(!reply.to_string().contains("diagnostic must stay private"));
        assert!(!reply.to_string().contains("接続回復後に再試行"));
        assert!(!dir.join("calls").exists());
        assert!(!pc.home.exists());
    };
    let doctor = |installed, hint: &str| {
        let out = pc
            .command()
            .env("PATH", dir)
            .args(["setup", "doctor", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["github_cli"], Value::Bool(installed));
        assert_eq!(data["github"], false);
        assert_eq!(data["github_hosts"], json!([]));
        assert!(data["github_hint"].as_str().unwrap().contains(hint));
    };
    join("gh_unavailable", "github_cli_missing", "gh --version");
    doctor(false, "gh --version");
    mock_cli(&temp, "gh", &BINARY);
    fs::write(dir.join("hosts.json"), "[]").unwrap();
    let login = "gh auth login --hostname github.com";
    join("auth_expired", "github_host_login_required", login);
    doctor(true, login);
    for lang in ["en", "ja"] {
        let out = pc
            .command()
            .env("PATH", dir)
            .env("KAKIKAKE_LANG", lang)
            .args(["setup", "init"])
            .arg(&pc.root)
            .args([
                "--github",
                "owner/notes",
                "--create-private-repo",
                "--key-file",
            ])
            .arg(dir.join("unused.key"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(7));
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.lines().any(|line| line == login), "{message}");
        assert!(!message.contains("sync_unavailable"));
        assert!(!dir.join("unused.key").exists());
        assert!(!dir.join("calls").exists());
    }
    // An unverified login, malformed JSON and CLI failure are inconclusive.
    let status = "gh auth status --hostname github.com";
    for response in ["[null]", "not-json", r#"["not/a/host"]"#] {
        fs::write(dir.join("hosts.json"), response).unwrap();
        join("sync_unavailable", "github_auth_status_unavailable", status);
    }
    fs::write(dir.join("auth-failure"), "").unwrap();
    join("sync_unavailable", "github_auth_status_unavailable", status);
}

#[test]
fn repository_access_failure_after_sign_in_does_not_mean_signed_out() {
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let pc = Pc::local(&temp);
    let dir = temp.path();
    for (index, (status, reason)) in [
        (403, "github_repository_unavailable"),
        (401, "github_host_login_required"),
    ]
    .into_iter()
    .enumerate()
    {
        let response =
            json!({"errors":[{"message":"server diagnostic must stay private"}],"status":status});
        fs::write(dir.join(format!("{index}.json")), response.to_string()).unwrap();
        let out = pc
            .command()
            .env("PATH", dir)
            .env("KAKIKAKE_LANG", "en")
            .args(["setup", "join"])
            .arg(&pc.root)
            .args(["--github", "owner/notes", "--1password", "--json"])
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(7));
        assert_eq!(reply["error"]["reason"], reason);
        let text = reply.to_string();
        assert_eq!(text.contains("gh auth login"), status == 401);
        assert!(!text.contains("Sync will retry"));
        assert!(!text.contains("diagnostic must stay private"));
        assert!(!pc.home.exists());
    }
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
        if action == "setup" {
            assert!(
                reply["next_action"]["hint"]
                    .as_str()
                    .unwrap()
                    .contains("gh auth login --hostname ghe.example.test")
            );
        }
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
        r#"["github.com",null,"GHE.example.test","not/a/host","github.com"]"#,
    )
    .unwrap();
    let out = pc
        .command()
        .env("PATH", dir)
        .args(["setup", "doctor", "--json"])
        .output()
        .unwrap();
    let doctor: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doctor["github_cli"], true);
    assert!(doctor["github_hint"].is_null());
    assert_eq!(doctor["github"], true);
    assert_eq!(
        doctor["github_hosts"],
        json!(["ghe.example.test", "github.com"])
    );
}

#[test]
fn choose_clone_url_from_host_config_unless_explicit() {
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    let dir = temp.path();
    let pc = Pc::local(&temp);
    fs::write(dir.join("host"), "ghe.example.test").unwrap();
    for (preference, value, expected) in [
        ("ssh", "ghe.example.test/owner/notes", "ssh"),
        ("ssh", "https://ghe.example.test/owner/notes", "ssh"),
        ("ssh", "https://ghe.example.test/owner/notes.git", "https"),
        ("https", "git@ghe.example.test:owner/notes.git", "ssh"),
        ("https", "ssh://git@ghe.example.test/owner/notes.git", "ssh"),
        ("https", "ghe.example.test/owner/notes", "https"),
        ("invalid", "ghe.example.test/owner/notes", "https"),
    ] {
        fs::write(dir.join("protocol"), preference).unwrap();
        let out = pc
            .command()
            .env("PATH", dir)
            .args(["setup", "init"])
            .arg(&pc.root)
            .args(["--github", value, "--dry-run", "--json", "--key-file"])
            .arg(dir.join("unused.key"))
            .output()
            .unwrap();
        let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(plan["github_url"], "https://ghe.example.test/owner/notes");
        assert_eq!(plan["git_protocol"], expected, "{value} ({preference})");
    }
    assert!(!dir.join("calls").exists());
    assert!(!dir.join("auth.log").exists());
}

#[test]
fn join_through_an_ssh_alias_with_and_without_github_cli() {
    use super::support::Fixture;
    use std::env;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    mock_cli(&temp, "gh", &BINARY);
    let ssh = mock_cli(&temp, "test-ssh", &SSH);
    fs::copy(ssh, dir.join(format!("ssh{}", env::consts::EXE_SUFFIX))).unwrap();
    let alias = "work.github.com";
    fs::write(dir.join("ssh-alias"), alias).unwrap();
    let path = env::join_paths(
        std::iter::once(dir.to_owned()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();

    let f = Fixture::new();
    let (a, b, c) = (f.pc("A"), f.pc("B"), f.pc("C"));
    fs::write(dir.join("bare"), f.remote.to_str().unwrap()).unwrap();
    let config = dir.join("gitconfig");
    fs::write(
        &config,
        "[core]\n sshCommand = test-ssh\n[ssh]\n variant = ssh\n",
    )
    .unwrap();
    for index in 0..4 {
        let mut info = repository();
        if index >= 2 {
            info["sync"] = json!({"name":"kakikake-v1"});
        }
        let response = json!({"data":{"repositoryOwner":{"repository":info}}});
        fs::write(dir.join(format!("{index}.json")), response.to_string()).unwrap();
    }
    let run = |pc: &Pc, action: &str, flags: &[&str], expected| {
        let out = pc
            .command()
            .env("PATH", &path)
            .env("GIT_CONFIG_GLOBAL", &config)
            .args(["setup", action])
            .arg(&pc.root)
            .args(["--non-interactive", "--json", "--yes"])
            .args(flags)
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(expected), "{reply}");
        if expected == 0 {
            assert_eq!(reply["git_protocol"], "ssh");
            assert_eq!(reply["github_url"], "https://github.com/owner/notes");
        }
        reply
    };
    let key = f.key.to_str().unwrap();
    fs::write(a.root.join("example.md"), "synced through SSH").unwrap();
    let initialized = run(
        &a,
        "init",
        &[
            "--github",
            "git@work.github.com:owner/notes.git",
            "--include-existing",
            "--key-file",
            key,
        ],
        0,
    );
    run(
        &b,
        "join",
        &[
            "--github",
            "ssh://git@work.github.com/owner/notes.git",
            "--dry-run",
            "--key-file",
            key,
        ],
        0,
    );
    let joined = run(
        &b,
        "join",
        &["--github", "work.github.com/owner/notes", "--key-file", key],
        0,
    );
    assert_eq!(joined["vault_id"], initialized["vault_id"]);
    assert_eq!(
        fs::read_to_string(b.root.join("example.md")).unwrap(),
        "synced through SSH"
    );
    assert_eq!(
        fs::read_to_string(dir.join("auth.log")).unwrap(),
        "github.com\ngithub.com\n"
    );

    fs::write(dir.join("gh-disabled"), "").unwrap();
    fs::write(dir.join("deny-push"), "").unwrap();
    fs::write(c.root.join("reply.md"), "another device").unwrap();
    let interrupted = run(
        &c,
        "join",
        &[
            "--github",
            "git@work.github.com:owner/notes.git",
            "--git-only",
            "--private",
            "--include-existing",
            "--key-file",
            key,
        ],
        7,
    );
    assert_eq!(interrupted["step"], "initial_sync");
    assert_eq!(interrupted["next_action"]["command"], "setup resume");
    fs::remove_file(dir.join("deny-push")).unwrap();
    let resumed = run(&c, "resume", &[], 0);
    assert_eq!(resumed["git_only"], true);
    assert_eq!(resumed["vault_id"], initialized["vault_id"]);
    assert_eq!(
        fs::read_to_string(c.root.join("example.md")).unwrap(),
        "synced through SSH"
    );
    assert!(!dir.join("gh-called-while-disabled").exists());
}

#[test]
fn git_config_drives_initial_sync_resume_and_join_on_another_device() {
    use super::support::Fixture;
    use std::env;
    let temp = tempfile::tempdir().unwrap();
    mock_cli(&temp, "gh", &BINARY);
    mock_cli(&temp, "test-ssh", &SSH);
    let dir = temp.path();
    let f = Fixture::new();
    let (a, b) = (f.pc("A"), f.pc("B"));
    let path = env::join_paths(
        std::iter::once(dir.to_owned()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let config = dir.join("gitconfig");
    let settings = "[core]\n sshCommand = test-ssh\n[ssh]\n variant = ssh\n";
    let web = "https://ghe.example.test/owner/notes";
    fs::write(dir.join("bare"), f.remote.to_str().unwrap()).unwrap();
    fs::write(dir.join("host"), "ghe.example.test").unwrap();
    fs::write(dir.join("hosts.json"), r#"["ghe.example.test"]"#).unwrap();
    fs::write(dir.join("protocol"), "ssh").unwrap();
    fs::write(&config, settings).unwrap();
    for index in 0..5 {
        let mut info = repository();
        if index >= 3 {
            info["sync"] = json!({"name":"kakikake-v1"});
        }
        let response = json!({"data":{"repositoryOwner":{"repository":info}}});
        fs::write(dir.join(format!("{index}.json")), response.to_string()).unwrap();
    }
    let run = |pc: &Pc, action: &str, expected| {
        let mut cmd = pc.command();
        cmd.env("PATH", &path)
            .env("GIT_CONFIG_GLOBAL", &config)
            .args(["setup", action])
            .arg(&pc.root)
            .args(["--non-interactive", "--json", "--yes"]);
        if action != "resume" {
            cmd.args(["--github", web, "--include-existing", "--key-file"])
                .arg(&f.key);
        }
        let out = cmd.output().unwrap();
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(expected), "{reply}");
        reply
    };
    fs::write(a.root.join("example.md"), "test document").unwrap();
    fs::write(dir.join("deny"), "").unwrap();
    let interrupted = run(&a, "init", 7);
    assert_eq!(interrupted["step"], "initial_sync");
    assert_eq!(interrupted["next_action"]["command"], "setup resume");
    assert!(
        interrupted["next_action"]["hint"]
            .as_str()
            .unwrap()
            .contains("git ls-remote git@ghe.example.test:owner/notes.git HEAD")
    );
    fs::remove_file(dir.join("deny")).unwrap();
    fs::write(dir.join("hosts.json"), "[]").unwrap();
    let signed_out = run(&a, "resume", 7);
    assert_eq!(signed_out["step"], "github");
    assert_eq!(signed_out["next_action"]["command"], "setup resume");
    assert!(
        signed_out["next_action"]["hint"]
            .as_str()
            .unwrap()
            .contains("gh auth login --hostname ghe.example.test")
    );
    fs::write(dir.join("hosts.json"), r#"["ghe.example.test"]"#).unwrap();
    fs::write(dir.join("protocol"), "https").unwrap();
    let resumed = run(&a, "resume", 0);
    assert_eq!(resumed["git_protocol"], "ssh");
    assert_eq!(resumed["status"], "ready");
    // B uses an HTTPS clone URL. Git itself rewrites it to the local SSH fixture.
    fs::write(
        &config,
        format!(
            "{settings}[url \"git@ghe.example.test:\"]\n insteadOf = https://ghe.example.test/\n"
        ),
    )
    .unwrap();
    let joined = run(&b, "join", 0);
    assert_eq!(joined["git_protocol"], "https");
    assert_eq!(joined["vault_id"], resumed["vault_id"]);
    assert_eq!(
        fs::read_to_string(b.root.join("example.md")).unwrap(),
        "test document"
    );

    // A registered device needs only Git for transfers. In particular, the
    // helper selected by Git can work independently of gh's API session.
    fs::write(dir.join("hosts.json"), "[]").unwrap();
    let sync = |pc: &Pc, expected| {
        let out = pc
            .command()
            .env("PATH", &path)
            .env("GIT_CONFIG_GLOBAL", &config)
            .arg("--vault")
            .arg(&pc.root)
            .args(["sync", "--json"])
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(expected), "{result}");
        result
    };
    b.create("reply.md", "sending from B");
    assert_eq!(sync(&b, 0)["sent"], 1);
    assert_eq!(sync(&a, 0)["applied"], 1);
    assert_eq!(
        fs::read_to_string(a.root.join("reply.md")).unwrap(),
        "sending from B"
    );

    // Verify both directions before contacting a rewritten destination.
    for (key, base) in [
        ("insteadOf", "git@other.example.test:"),
        ("pushInsteadOf", "git@ghe.example.test:other/"),
        ("insteadOf", "file:///unexpected/"),
    ] {
        fs::write(
            &config,
            format!("{settings}[url \"{base}\"]\n {key} = https://ghe.example.test/\n"),
        )
        .unwrap();
        let failure = sync(&b, 2);
        assert_eq!(failure["error"]["code"], "invalid_argument");
        assert!(!failure.to_string().contains(base));
    }
}
