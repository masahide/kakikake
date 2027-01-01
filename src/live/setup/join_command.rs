use super::{Error, Output, Remote, Result, Vault, ledger, op, success, valid_device};
use std::{fmt::Write, path::Path};

// The same literal line is valid in PowerShell, bash and zsh. Only the
// destination shell expands HOME. Never interpolate a source path or a URL.
pub(super) fn document_note(remote: Option<&Remote>, ids: &op::Options) -> Option<String> {
    let remote = remote?;
    let Remote::Git(url) = remote else {
        return None;
    };
    if Path::new(url).is_absolute() {
        return None;
    }
    remote.validate().ok()?;
    let name = super::guided::github::slug(url).ok()?;
    let transport = if url.starts_with("https://") {
        ""
    } else {
        " --ssh"
    };
    ids.validate_read().ok()?;
    Some(format!(
        r#"kakikake setup join "$HOME/notes" --github {name}{transport} --1password --op-account {} --op-vault {} --op-document {}"#,
        ids.op_account.as_deref()?,
        ids.op_vault.as_deref()?,
        ids.op_document.as_deref()?,
    ))
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Shell {
    Sh,
    Powershell,
}

#[derive(clap::Args)]
pub(super) struct JoinCommand {
    folder: String,
    #[arg(long)]
    device: String,
    #[arg(long, value_enum)]
    shell: Option<Shell>,
    #[arg(long, conflicts_with_all = ["op_account", "op_vault", "op_document", "op_exe"])]
    key_file: Option<String>,
    #[command(flatten)]
    op: op::Options,
}

pub(super) fn run(selected: Option<&Path>, args: JoinCommand, json: bool) -> Result<Output> {
    let vault = Vault::open_history(&ledger::select(selected)?)?;
    if vault.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    let remote = vault.state.settings.remote.as_ref();
    if let Some(shell) = args.shell {
        let command = args.render(remote, shell)?;
        return Ok(success(
            "vault",
            json,
            serde_json::json!({ "join_command": command }),
            format!("{command}\n"),
        ));
    }
    let windows = args.render(remote, Shell::Powershell)?;
    let mac_linux = args.render(remote, Shell::Sh)?;
    Ok(success(
        "vault",
        json,
        serde_json::json!({ "join_commands": { "windows": windows, "mac_linux": mac_linux } }),
        format!("Windows (PowerShell 7)\n{windows}\n\nMac / Linux (bash / zsh)\n{mac_linux}\n"),
    ))
}

impl JoinCommand {
    fn render(&self, remote: Option<&Remote>, shell: Shell) -> Result<String> {
        if !valid_device(&self.device) {
            return Err(Error::Invalid);
        }
        let remote = remote.ok_or(Error::JoinCommandRemote)?;
        let mut command = String::from("kakikake vault join");
        shell.option(&mut command, "device", &self.device)?;
        match remote {
            Remote::Git(url) if !Path::new(url).is_absolute() => {
                remote.validate()?;
                shell.option(&mut command, "git", url)?;
                command.push_str(" --private");
            }
            Remote::Gcs {
                url,
                emulator: None,
            } => {
                remote.validate()?;
                shell.option(&mut command, "gcs", url)?;
            }
            _ => return Err(Error::JoinCommandRemote),
        }
        if let Some(path) = &self.key_file {
            shell.option(&mut command, "key-file", path)?;
        } else {
            // This path is interpreted on the destination machine, which may run a different OS.
            let mut ids = self.op.clone();
            ids.op_exe = None;
            ids.validate_read()?;
            for (flag, value) in [
                ("op-account", self.op.op_account.as_deref()),
                ("op-vault", self.op.op_vault.as_deref()),
                ("op-document", self.op.op_document.as_deref()),
            ] {
                shell.option(&mut command, flag, value.ok_or(Error::NeedInput)?)?;
            }
            if let Some(path) = &self.op.op_exe {
                shell.option(&mut command, "op-exe", path.to_str().ok_or(Error::Invalid)?)?;
            }
        }
        write!(command, " -- {}", shell.quote(&self.folder)?).unwrap();
        Ok(command)
    }
}

impl Shell {
    fn option(self, command: &mut String, name: &str, value: &str) -> Result<()> {
        write!(command, " --{name}={}", self.quote(value)?).unwrap();
        Ok(())
    }

    fn quote(self, value: &str) -> Result<String> {
        if value.is_empty() || value != super::safe(value) {
            return Err(Error::Invalid);
        }
        let escaped = match self {
            Self::Sh => value.replace('\'', "'\\''"),
            Self::Powershell => {
                let mut escaped = String::new();
                for c in value.chars() {
                    escaped.push(c);
                    if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
                        escaped.push(c);
                    }
                }
                escaped
            }
        };
        Ok(format!("'{escaped}'"))
    }
}
