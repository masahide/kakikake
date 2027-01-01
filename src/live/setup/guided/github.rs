//! Inspect the selected GitHub repository without creating keys or changing refs.
use super::*;
use crate::cli::live::{external, storage::SYNC_BRANCH};
use std::process::Command;

fn command(args: &[&str]) -> Result<Command> {
    let path = executable("gh").ok_or(Error::Offline)?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().ok_or(Error::Invalid)?)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_REPO")
        .args(args);
    Ok(cmd)
}

fn gh(args: &[&str]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    external::capture(command(args)?, None, 1024 * 1024, Error::Offline)
}

pub(super) fn login() -> Result<String> {
    #[derive(serde::Deserialize)]
    struct User {
        login: String,
    }
    let response = gh(&["api", "user", "--hostname", "github.com"])?;
    let user: User = serde_json::from_slice(&response).map_err(|_| Error::Auth)?;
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

pub(super) fn repositories() -> Result<Vec<String>> {
    let response = gh(&[
        "repo",
        "list",
        "--visibility",
        "private",
        "--limit",
        "100",
        "--json",
        "nameWithOwner,isPrivate,visibility,isArchived",
    ])?;
    let repos: Vec<Repository> = serde_json::from_slice(&response).map_err(|_| Error::Offline)?;
    Ok(repos
        .into_iter()
        .filter(Repository::eligible)
        .map(|r| r.name_with_owner)
        .collect())
}

pub(in super::super) fn slug(input: &str) -> Result<String> {
    let value = input
        .strip_prefix("https://github.com/")
        .or_else(|| input.strip_prefix("git@github.com:"))
        .or_else(|| input.strip_prefix("ssh://git@github.com/"))
        .unwrap_or(input);
    let name = value.strip_suffix(".git").unwrap_or(value);
    if name.contains('#') || name.ends_with(".git") {
        return Err(Error::Invalid);
    }
    Remote::Git(format!("https://github.com/{name}.git")).validate()?;
    Ok(name.to_owned())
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
    pub name: String,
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

fn decode(name: &str, ok: bool, bytes: &[u8]) -> Result<Target> {
    let response: Value = serde_json::from_slice(bytes).map_err(|_| Error::Offline)?;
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
                name: name.into(),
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
    if !info.name_with_owner.eq_ignore_ascii_case(name) {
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
        name: name.into(),
        id: Some(id.into()),
        kind,
    })
}

pub(super) fn inspect(name: &str) -> Result<Target> {
    let (owner, repo) = name.split_once('/').ok_or(Error::Invalid)?;
    let cmd = command(&[
        "api",
        "graphql",
        "--hostname",
        "github.com",
        "-f",
        &format!("query={QUERY}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={repo}"),
        "-f",
        &format!("branch={SYNC_BRANCH}"),
    ])?;
    let (ok, bytes) = external::capture_status(cmd, None, 1024 * 1024, Error::Offline)?;
    decode(name, ok, &bytes)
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
        if inspect(&self.name)? != *self {
            return Err(Error::GitHubChanged);
        }
        if self.kind == Kind::Missing {
            gh(&["repo", "create", &self.name, "--private"])?;
            if inspect(&self.name)?.kind != Kind::Empty {
                return Err(Error::GitHubChanged);
            }
        }
        Ok(())
    }
}

pub(super) fn recheck(url: &str) -> Result<()> {
    // A previous attempt may already have completed the first push.
    if inspect(&slug(url)?)?.kind == Kind::Missing {
        return Err(Error::GitHubMissing);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
