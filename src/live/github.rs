//! One repository identity for setup, Git transport and portable join commands.
//! Decoding local settings never runs gh. Setup verifies the selected host.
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
    ssh_alias: Option<String>,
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
            ssh_alias: None,
        })
    }

    // Settings store the clone URL. Resolve the device's SSH alias when
    // deriving the GitHub API and web host from that URL.
    pub fn from_clone_url(value: &str) -> Result<Self> {
        let mut repo = Self::url(value)?;
        if repo.ssh() {
            repo.resolve_ssh_host();
        }
        Ok(repo)
    }

    pub fn resolve_ssh_host(&mut self) {
        if self.ssh_alias.is_some() {
            return;
        }
        if let Some(host) = ssh_hostname(&self.host).filter(|host| *host != self.host) {
            self.ssh_alias = Some(std::mem::replace(&mut self.host, host));
            if !self.ssh() {
                self.use_ssh();
            }
        }
    }

    pub fn ssh(&self) -> bool {
        self.transport != Transport::Https
    }

    pub fn use_ssh(&mut self) {
        self.transport = Transport::Scp;
    }

    pub fn web_url(&self) -> String {
        format!("https://{}/{}", self.host, self.name)
    }

    pub fn git_url(&self) -> String {
        let Self {
            host,
            name,
            transport,
            ssh_alias,
        } = self;
        let ssh_host = ssh_alias.as_ref().unwrap_or(host);
        match transport {
            Transport::Https => format!("https://{host}/{name}.git"),
            Transport::Scp => format!("git@{ssh_host}:{name}.git"),
            Transport::Ssh => format!("ssh://git@{ssh_host}/{name}.git"),
        }
    }

    pub fn protocol(&self) -> &'static str {
        if self.ssh() { "ssh" } else { "https" }
    }
}

fn ssh_hostname(host: &str) -> Option<String> {
    let path = external::executable("ssh").or_else(|| {
        // Git for Windows may supply OpenSSH without putting it on PATH.
        #[cfg(windows)]
        {
            let git = external::executable("git")?;
            let ssh = git.parent()?.parent()?.join("usr/bin/ssh.exe");
            ssh.is_file().then_some(ssh)
        }
        #[cfg(not(windows))]
        None
    })?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent()?).args([
        "-G",
        "-o",
        "CanonicalizeHostname=no",
        "-l",
        "git",
        "--",
        host,
    ]);
    let output = external::capture(cmd, None, 64 * 1024, Error::Invalid).ok()?;
    let host = std::str::from_utf8(&output)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))?;
    if !valid_host(host) {
        return None;
    }
    let host = host.to_ascii_lowercase();
    // GitHub.com's SSH endpoint for port 443 shares its web and API host.
    Some(if host == "ssh.github.com" {
        PUBLIC.to_owned()
    } else {
        host
    })
}

fn base() -> Result<Command> {
    let path = external::executable("gh").ok_or(Error::GitHubCliMissing)?;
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

// gh auth status --json can succeed even when a check failed. Return only
// host names and a null marker for unverified logins. No account or token
// fields should reach the app, even when the server returns an error.
pub(super) fn hosts(only: Option<&str>) -> Result<Vec<String>> {
    let mut cmd = base()?;
    cmd.args([
        "auth",
        "status",
        "--active",
        "--json",
        "hosts",
        "--jq",
        r#"[.hosts[][] | select(.active == true) | if .state == "success" then .host else null end]"#,
    ]);
    if let Some(host) = only {
        if !valid_host(host) {
            return Err(Error::Invalid);
        }
        cmd.args(["--hostname", host]);
    }
    let bytes = external::capture(cmd, None, 64 * 1024, Error::GitHubStatus)?;
    let entries: Vec<Option<String>> =
        serde_json::from_slice(&bytes).map_err(|_| Error::GitHubStatus)?;
    let mut names = Vec::new();
    let mut unverified = false;
    for entry in entries {
        let Some(mut host) = entry.filter(|host| valid_host(host)) else {
            unverified = true;
            continue;
        };
        if only.is_none_or(|h| host.eq_ignore_ascii_case(h)) {
            host.make_ascii_lowercase();
            names.push(host);
        }
    }
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err(if unverified {
            Error::GitHubStatus
        } else {
            Error::GitHubLogin
        });
    }
    Ok(names)
}

pub(super) fn require_login(host: &str) -> Result<()> {
    // Preserve the existing GitHub.com path for users with Git-only auth.
    if host != PUBLIC {
        hosts(Some(host))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
