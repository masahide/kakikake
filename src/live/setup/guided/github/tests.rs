use super::*;
use crate::cli::i18n::Language;

fn target_repo() -> hosts::Repository {
    hosts::Repository::input("owner/notes", hosts::PUBLIC).unwrap()
}

fn repository() -> Value {
    json!({
        "nameWithOwner":"Owner/notes", "id":"R_1", "isPrivate":true,
        "visibility":"PRIVATE", "isArchived":false, "isEmpty":false,
        "sync":null, "branches":{"totalCount":1}, "tags":{"totalCount":0},
        "defaultBranchRef":{"target":{"tree":{"oid":EMPTY_TREE},"parents":{"totalCount":0}}}
    })
}

fn inspect_fixture(repo: &Value) -> Result<Target> {
    let response = json!({"data":{"repositoryOwner":{"repository":repo}}});
    decode(&target_repo(), true, response.to_string().as_bytes())
}

#[test]
fn distinguish_empty_repo_empty_root_commit_and_existing_history() {
    let mut repo = repository();
    let initial = inspect_fixture(&repo).unwrap();
    assert_eq!(initial.kind, Kind::EmptyCommit);
    assert_eq!(initial.check_operation(false, false), Ok(()));
    assert_eq!(
        initial.check_operation(true, false),
        Err(Error::GitHubNoSync)
    );

    for (path, value) in [
        ("/defaultBranchRef/target/tree/oid", json!("nonempty")),
        ("/defaultBranchRef/target/parents/totalCount", json!(1)),
        ("/branches/totalCount", json!(2)),
        ("/tags/totalCount", json!(1)),
        ("/defaultBranchRef", Value::Null),
    ] {
        let mut history = repository();
        *history.pointer_mut(path).unwrap() = value;
        assert_eq!(
            inspect_fixture(&history).unwrap().kind,
            Kind::WithContent,
            "{path}"
        );
    }

    repo["isEmpty"] = json!(true);
    repo["branches"]["totalCount"] = json!(0);
    repo["defaultBranchRef"] = Value::Null;
    assert_eq!(inspect_fixture(&repo).unwrap().kind, Kind::Empty);
}

#[test]
fn sync_branch_takes_priority_and_cannot_be_reinitialized() {
    let mut repo = repository();
    repo["sync"] = json!({"name":"kakikake-v1"});
    let target = inspect_fixture(&repo).unwrap();
    assert!(target.join());
    assert_eq!(target.check_operation(true, false), Ok(()));
    for create in [false, true] {
        assert_eq!(
            target.check_operation(false, create),
            Err(Error::GitHubSyncExists)
        );
    }
    repo["sync"]["name"] = json!("main");
    assert_eq!(inspect_fixture(&repo), Err(Error::Offline));
    repo.as_object_mut().unwrap().remove("sync");
    assert_eq!(inspect_fixture(&repo), Err(Error::Offline));
}

#[test]
fn require_matching_private_unarchived_repository() {
    let mut repo = repository();
    repo["nameWithOwner"] = json!("other/notes");
    assert_eq!(inspect_fixture(&repo), Err(Error::GitHubChanged));
    for (field, value) in [
        ("visibility", json!("PUBLIC")),
        ("visibility", json!("INTERNAL")),
        ("isPrivate", json!(false)),
        ("isArchived", json!(true)),
    ] {
        let mut repo = repository();
        repo[field] = value;
        assert_eq!(inspect_fixture(&repo), Err(Error::GitHubPrivate));
    }
}

#[test]
fn creation_requires_explicit_repository_not_found_and_opt_in() {
    let mut response = json!({"data":{"repositoryOwner":{"repository":null}},
        "errors":[{"type":"NOT_FOUND","path":["repositoryOwner","repository"]}]});
    let parse = |response: &Value| decode(&target_repo(), false, response.to_string().as_bytes());
    let missing = parse(&response).unwrap();
    assert_eq!(missing.kind, Kind::Missing);
    assert_eq!(missing.check_operation(false, true), Ok(()));
    assert_eq!(
        missing.check_operation(false, false),
        Err(Error::GitHubMissing)
    );
    assert_eq!(
        missing.check_operation(true, true),
        Err(Error::GitHubMissing)
    );
    response["errors"][0]["type"] = json!("FORBIDDEN");
    assert_eq!(parse(&response), Err(Error::Offline));
    response["errors"][0] = json!({"type":"NOT_FOUND","path":["repositoryOwner"]});
    assert_eq!(parse(&response), Err(Error::Offline));
    assert_eq!(decode(&target_repo(), false, b""), Err(Error::Offline));
    assert_eq!(decode(&target_repo(), true, b"{}"), Err(Error::Offline));
}

#[test]
fn actionable_hints_agree_in_json_and_both_languages() {
    let session = Session {
        interactive: false,
        dry: false,
        yes: false,
        step: "github",
        resume: false,
        command: "setup init",
        repository: None,
    };
    for lang in [Language::Ja, Language::En] {
        lang.scope(|| {
            for (err, code, reason, command, hint) in [
                (
                    Error::GitHubCliMissing,
                    7,
                    "github_cli_missing",
                    "setup init",
                    "gh --version",
                ),
                (
                    Error::GitHubLogin,
                    7,
                    "github_host_login_required",
                    "setup init",
                    "gh auth login --hostname github.com",
                ),
                (
                    Error::GitHubRepositoryNotEmpty,
                    5,
                    "github_repository_not_empty",
                    "setup init",
                    "--yes",
                ),
                (
                    Error::GitHubSyncExists,
                    6,
                    "github_sync_exists",
                    "setup join",
                    "kakikake setup join",
                ),
                (
                    Error::GitHubNoSync,
                    3,
                    "github_sync_missing",
                    "setup init",
                    "kakikake setup init",
                ),
            ] {
                let text = session.failure(err, false);
                assert_eq!(text.code, code);
                assert!(text.stderr.contains(hint));
                assert!(!text.stderr.contains("gh auth status"));
                let reply: Value =
                    serde_json::from_str(&session.failure(err, true).stdout).unwrap();
                assert_eq!(reply["step"], "github");
                assert_eq!(reply["error"]["reason"], reason);
                assert_eq!(reply["next_action"]["command"], command);
                assert_eq!(reply["next_action"]["requires_user"], true);
                assert!(
                    text.stderr
                        .contains(reply["next_action"]["hint"].as_str().unwrap())
                );
            }
            assert!(
                session
                    .failure(Error::Auth, false)
                    .stderr
                    .contains("gh auth status")
            );
        });
    }
}
