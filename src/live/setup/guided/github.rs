//! Inspect the selected GitHub repository without creating keys or changing refs.
use super::*;
use crate::cli::live::{external, storage::SYNC_BRANCH};

fn gh(host: &str, args: &[&str]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    external::capture(
        hosts::command(host, args)?,
        None,
        1024 * 1024,
        Error::Offline,
    )
}

pub(super) fn git_destination(value: &str, host: &str, ssh: bool) -> Result<hosts::Repository> {
    let mut repo = hosts::Repository::input(value, host)?;
    let host_shorthand = !value.contains("://") && value.matches('/').count() == 2;
    if ssh && !repo.ssh() {
        repo.use_ssh();
    }
    if repo.ssh() || host_shorthand {
        repo.resolve_ssh_host();
    }
    Ok(repo)
}

// For a name or page URL, use the same host preference as gh repo clone.
pub(super) fn destination(value: &str, host: &str, ssh: bool) -> Result<hosts::Repository> {
    let mut repo = git_destination(value, host, ssh)?;
    if repo.ssh() || (value.starts_with("https://") && value.ends_with(".git")) {
        return Ok(repo);
    }
    let host = &repo.host;
    if gh(host, &["config", "get", "git_protocol", "--host", host])
        .is_ok_and(|s| s.trim_ascii() == b"ssh")
    {
        repo.use_ssh();
    }
    Ok(repo)
}

pub(super) fn login(host: &str) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct User {
        login: String,
    }
    let response = gh(host, &["api", "user", "--hostname", host])?;
    let user: User = serde_json::from_slice(&response).map_err(|_| Error::Auth)?;
    hosts::Repository::input(&format!("{}/notes", user.login), host)?;
    Ok(user.login)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    name_with_owner: String,
    is_private: bool,
    visibility: String,
    is_archived: bool,
}

impl Repository {
    fn eligible(&self) -> bool {
        self.is_private && self.visibility == "PRIVATE" && !self.is_archived
    }
}

pub(super) fn repositories(host: &str) -> Result<Vec<String>> {
    let response = gh(
        host,
        &[
            "repo",
            "list",
            "--visibility",
            "private",
            "--limit",
            "100",
            "--json",
            "nameWithOwner,isPrivate,visibility,isArchived",
        ],
    )?;
    let repos: Vec<Repository> = serde_json::from_slice(&response).map_err(|_| Error::Offline)?;
    Ok(repos
        .into_iter()
        .filter(Repository::eligible)
        .filter_map(|r| hosts::Repository::input(&r.name_with_owner, host).ok())
        .filter(|r| r.host == host)
        .map(|r| r.web_url())
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Missing,
    Empty,
    EmptyCommit,
    WithContent,
    SyncBranch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub repository: hosts::Repository,
    id: Option<String>,
    pub kind: Kind,
}

// Ask only for metadata. No filenames, contents, or commit messages are needed.
const QUERY: &str = "query($owner:String!, $name:String!, $branch:String!) {
  repositoryOwner(login:$owner) {
    repository(name:$name) {
      id nameWithOwner visibility isPrivate isArchived isEmpty
      sync:ref(qualifiedName:$branch) { name }
      branches:refs(refPrefix:\"refs/heads/\") { totalCount }
      tags:refs(refPrefix:\"refs/tags/\") { totalCount }
      defaultBranchRef { target { ... on Commit { tree { oid } parents { totalCount } } } }
    }
  }
}";

// Git's canonical empty tree. Any other format or history requires confirmation.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn decode(expected: &hosts::Repository, ok: bool, bytes: &[u8]) -> Result<Target> {
    let response: Value = serde_json::from_slice(bytes).map_err(|_| Error::Offline)?;
    if !ok && (response["status"] == "401" || response["status"] == 401) {
        return Err(Error::GitHubLogin);
    }
    let repo = response
        .pointer("/data/repositoryOwner/repository")
        .ok_or(Error::Offline)?;
    // An inaccessible owner, missing field, partial query, or network failure
    // must never be treated as permission to create a new repository.
    if let Some(errors) = response.get("errors") {
        if !ok
            && repo.is_null()
            && errors.as_array().is_some_and(|e| e.len() == 1)
            && errors[0]["type"] == "NOT_FOUND"
            && errors[0]["path"] == json!(["repositoryOwner", "repository"])
        {
            return Ok(Target {
                repository: expected.clone(),
                id: None,
                kind: Kind::Missing,
            });
        }
        return Err(Error::Offline);
    }
    if !ok {
        return Err(Error::Offline);
    }
    let info: Repository = serde_json::from_value(repo.clone()).map_err(|_| Error::Offline)?;
    if !info.name_with_owner.eq_ignore_ascii_case(&expected.name) {
        return Err(Error::GitHubChanged);
    }
    if !info.eligible() {
        return Err(Error::GitHubPrivate);
    }
    let id = repo["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Offline)?;
    let empty = repo["isEmpty"].as_bool().ok_or(Error::Offline)?;
    let branches = repo["branches"]["totalCount"]
        .as_u64()
        .ok_or(Error::Offline)?;
    let tags = repo["tags"]["totalCount"].as_u64().ok_or(Error::Offline)?;
    let sync = repo.get("sync").ok_or(Error::Offline)?;
    let head = repo.get("defaultBranchRef").ok_or(Error::Offline)?;
    let kind = if !sync.is_null() {
        if empty || branches == 0 || sync["name"] != SYNC_BRANCH.trim_start_matches("refs/heads/") {
            return Err(Error::Offline);
        }
        Kind::SyncBranch
    } else if empty && branches == 0 && tags == 0 && head.is_null() {
        Kind::Empty
    } else if !empty
        && branches == 1
        && tags == 0
        && head["target"]["parents"]["totalCount"] == 0
        && head["target"]["tree"]["oid"] == EMPTY_TREE
    {
        Kind::EmptyCommit
    } else {
        Kind::WithContent
    };
    Ok(Target {
        repository: expected.clone(),
        id: Some(id.into()),
        kind,
    })
}

pub(super) fn inspect(repo: &hosts::Repository) -> Result<Target> {
    // Both GitHub.com and Enterprise setup use gh to verify privacy.
    // A working Git transport alone cannot perform this metadata check.
    hosts::hosts(Some(&repo.host))?;
    inspect_signed_in(repo)
}

pub(super) fn inspect_signed_in(repo: &hosts::Repository) -> Result<Target> {
    let (owner, name) = repo.name.split_once('/').ok_or(Error::Invalid)?;
    let cmd = hosts::command(
        &repo.host,
        &[
            "api",
            "graphql",
            "--hostname",
            &repo.host,
            "-f",
            &format!("query={QUERY}"),
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
            "-f",
            &format!("branch={SYNC_BRANCH}"),
        ],
    )?;
    let (ok, bytes) = external::capture_status(cmd, None, 1024 * 1024, Error::Offline)?;
    decode(repo, ok, &bytes)
}

impl Target {
    pub fn join(&self) -> bool {
        self.kind == Kind::SyncBranch
    }

    pub fn check_operation(&self, join: bool, create: bool) -> Result<()> {
        match self.kind {
            Kind::Missing if !create || join => Err(Error::GitHubMissing),
            Kind::SyncBranch if !join => Err(Error::GitHubSyncExists),
            _ if join && !self.join() => Err(Error::GitHubNoSync),
            _ => Ok(()),
        }
    }

    // Revalidate the exact choice under the setup lock after the operator's
    // confirmation. A different repository at the same name is a different target.
    pub fn prepare(&self) -> Result<()> {
        if inspect_signed_in(&self.repository)? != *self {
            return Err(Error::GitHubChanged);
        }
        if self.kind == Kind::Missing {
            gh(
                &self.repository.host,
                &["repo", "create", &self.repository.name, "--private"],
            )?;
            if inspect_signed_in(&self.repository)?.kind != Kind::Empty {
                return Err(Error::GitHubChanged);
            }
        }
        Ok(())
    }
}

pub(super) fn recheck(repo: &hosts::Repository) -> Result<()> {
    // A previous attempt may already have completed the first push.
    if inspect(repo)?.kind == Kind::Missing {
        return Err(Error::GitHubMissing);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
