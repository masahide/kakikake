//! One repository identity for setup, Git transport and portable join commands.
//! Decoding local settings never runs gh. Check the host again before network I/O.
use super::{Error, Result, external};
use std::process::Command;

pub(super) const PUBLIC: &str = "github.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    Https,
    Scp,
    Ssh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Repository {
    pub host: String,
    pub name: String,
    transport: Transport,
}

fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Repository {
    // The short form always means the explicitly selected server. Scripts
    // default to github.com regardless of GH_HOST or the current directory.
    pub fn input(value: &str, default_host: &str) -> Result<Self> {
        if value.contains("://") || value.starts_with("git@") {
            return Self::url(value);
        }
        match value.matches('/').count() {
            1 => Self::url(&format!("https://{default_host}/{value}")),
            2 => Self::url(&format!("https://{value}")),
            _ => Err(Error::Invalid),
        }
    }

    pub fn url(value: &str) -> Result<Self> {
        let (transport, rest, separator) = if let Some(rest) = value.strip_prefix("https://") {
            (Transport::Https, rest, '/')
        } else if let Some(rest) = value.strip_prefix("git@") {
            (Transport::Scp, rest, ':')
        } else if let Some(rest) = value.strip_prefix("ssh://git@") {
            (Transport::Ssh, rest, '/')
        } else {
            return Err(Error::Invalid);
        };
        let (host, path) = rest.split_once(separator).ok_or(Error::Invalid)?;
        let (owner, repo) = path.split_once('/').ok_or(Error::Invalid)?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        if !valid_host(host)
            || !(1..=39).contains(&owner.len())
            || owner.starts_with('-')
            || owner.ends_with('-')
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || repo.trim_matches('.').is_empty()
            || repo.ends_with(".git")
            || repo.len() > 100
            || !repo
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            host: host.to_ascii_lowercase(),
            name: format!("{owner}/{repo}"),
            transport,
        })
    }

    pub fn ssh(&self) -> bool {
        self.transport != Transport::Https
    }

    pub fn set_ssh(&mut self, ssh: bool) {
        self.transport = if ssh {
            Transport::Scp
        } else {
            Transport::Https
        };
    }

    pub fn web_url(&self) -> String {
        format!("https://{}/{}", self.host, self.name)
    }

    pub fn git_url(&self) -> String {
        let Self {
            host,
            name,
            transport,
        } = self;
        match transport {
            Transport::Https => format!("https://{host}/{name}.git"),
            Transport::Scp => format!("git@{host}:{name}.git"),
            Transport::Ssh => format!("ssh://git@{host}/{name}.git"),
        }
    }

    pub fn protocol(&self) -> &'static str {
        if self.ssh() { "ssh" } else { "https" }
    }
}

fn base() -> Result<Command> {
    let path = external::executable("gh").ok_or(Error::Offline)?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().ok_or(Error::Invalid)?)
        .env_remove("GH_HOST")
        .env_remove("GH_REPO")
        .env_remove("GH_ENTERPRISE_TOKEN")
        .env_remove("GITHUB_ENTERPRISE_TOKEN")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    Ok(cmd)
}

pub(super) fn command(host: &str, args: &[&str]) -> Result<Command> {
    if !valid_host(host) {
        return Err(Error::Invalid);
    }
    let mut cmd = base()?;
    cmd.env("GH_HOST", host).args(args);
    Ok(cmd)
}

// gh auth status --json may exit successfully even for expired logins. Have
// gh select just the host names so no account or token fields enter the app.
pub(super) fn hosts(only: Option<&str>) -> Result<Vec<String>> {
    let mut cmd = base()?;
    cmd.args([
        "auth",
        "status",
        "--active",
        "--json",
        "hosts",
        "--jq",
        r#"[.hosts[][] | select(.active == true and .state == "success") | .host]"#,
    ]);
    if let Some(host) = only {
        if !valid_host(host) {
            return Err(Error::Invalid);
        }
        cmd.args(["--hostname", host]);
    }
    let bytes = external::capture(cmd, None, 64 * 1024, Error::GitHubLogin)?;
    let mut names: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| Error::GitHubLogin)?;
    names.retain(|host| valid_host(host) && only.is_none_or(|h| host.eq_ignore_ascii_case(h)));
    for host in &mut names {
        host.make_ascii_lowercase();
    }
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err(Error::GitHubLogin);
    }
    Ok(names)
}

pub(super) fn require_login(host: &str) -> Result<()> {
    // Preserve the existing GitHub.com path for users with Git-only auth.
    if host != PUBLIC {
        hosts(Some(host)).map_err(|_| Error::GitHubLogin)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
