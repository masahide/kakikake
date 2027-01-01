use super::*;
use crate::cli::live::external;
use std::process::Command;

fn gh(args: &[&str]) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    let path = executable("gh").ok_or(Error::Offline)?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().ok_or(Error::Invalid)?)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_REPO")
        .args(args);
    external::capture(cmd, None, 1024 * 1024, Error::Offline)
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
    is_empty: bool,
    visibility: String,
}

const FIELDS: &str = "nameWithOwner,isPrivate,isEmpty,visibility";

impl Repository {
    fn private(&self) -> bool {
        self.is_private && self.visibility == "PRIVATE"
    }

    fn check(&self, name: &str, join: Option<bool>) -> Result<()> {
        if !self.name_with_owner.eq_ignore_ascii_case(name) || !self.private() {
            return Err(Error::Scope);
        }
        match join {
            Some(true) if self.is_empty => Err(Error::NotFound),
            Some(false) if !self.is_empty => Err(Error::Exists),
            _ => Ok(()),
        }
    }
}

pub(super) fn repositories(join: bool) -> Result<Vec<String>> {
    let response = gh(&[
        "repo",
        "list",
        "--visibility",
        "private",
        "--limit",
        "100",
        "--json",
        FIELDS,
    ])?;
    let repos: Vec<Repository> = serde_json::from_slice(&response).map_err(|_| Error::Offline)?;
    Ok(repos
        .into_iter()
        .filter(|r| r.private() && r.is_empty != join)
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

fn view(name: &str) -> Result<Repository> {
    let response = gh(&["repo", "view", name, "--json", FIELDS])?;
    serde_json::from_slice(&response).map_err(|_| Error::Offline)
}

pub(super) fn recheck(url: &str) -> Result<()> {
    let name = slug(url)?;
    // A previous attempt may already have completed the first push.
    view(&name)?.check(&name, None)
}

pub(super) fn prepare(name: &str, join: bool, create: bool) -> Result<()> {
    let repo = match view(name) {
        Ok(repo) => repo,
        Err(_) if create && !join => {
            login()?;
            // A concurrent create or a lost response is resolved by reading back the exact repo.
            let _ = gh(&["repo", "create", name, "--private"]);
            view(name)?
        }
        Err(err) => return Err(err),
    };
    repo.check(name, Some(join))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_same_private_repository_even_on_resume() {
        let name = slug("git@github.com:owner/notes.git").unwrap();
        assert_eq!(name, "owner/notes");
        assert!(slug("https://example.org/owner/notes").is_err());
        let mut repo = Repository {
            name_with_owner: "Owner/notes".into(),
            is_private: true,
            is_empty: true,
            visibility: "PRIVATE".into(),
        };
        assert_eq!(repo.check(&name, Some(false)), Ok(()));
        assert_eq!(repo.check(&name, Some(true)), Err(Error::NotFound));
        repo.is_empty = false;
        assert_eq!(repo.check(&name, Some(false)), Err(Error::Exists));
        assert_eq!(repo.check(&name, None), Ok(()));
        assert_eq!(repo.check("other/notes", None), Err(Error::Scope));
        repo.visibility = "INTERNAL".into();
        assert_eq!(repo.check(&name, None), Err(Error::Scope));
        repo.is_private = false;
        repo.visibility = "PUBLIC".into();
        assert_eq!(repo.check(&name, Some(true)), Err(Error::Scope));
    }
}
