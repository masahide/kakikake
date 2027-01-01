//! Shared setup path for the terminal wizard and unattended callers.
pub(super) mod github;
mod lifecycle;
mod tui;
use lifecycle::{discover_join, status};

use super::*;
use crate::cli::{i18n::text, live::watch};
use serde_json::Value;
use std::{env, io::IsTerminal};

#[derive(clap::Args)]
pub struct Guided {
    #[command(subcommand)]
    action: Option<Action>,
    #[arg(long, global = true)]
    non_interactive: bool,
    #[arg(long, global = true)]
    dry_run: bool,
    #[arg(long, global = true)]
    yes: bool,
}

#[derive(clap::Subcommand)]
enum Action {
    Init(Plan),
    Join(Plan),
    Status {
        folder: PathBuf,
    },
    Resume {
        folder: PathBuf,
        #[arg(long)]
        watch: bool,
        #[arg(long)]
        op_exe: Option<PathBuf>,
        #[arg(long, conflicts_with = "op_create")]
        op_document: Option<String>,
        #[arg(long)]
        op_create: bool,
    },
    Doctor {
        #[arg(long)]
        op_exe: Option<PathBuf>,
    },
    Reset {
        folder: PathBuf,
        #[arg(long)]
        vault_id: Option<String>,
    },
}

#[derive(clap::Args, Default)]
struct Plan {
    folder: PathBuf,
    /// Wizard-only. Keep the repository identity from the user's choice through confirmation.
    #[arg(skip)]
    selected: Option<github::Target>,
    #[arg(long)]
    device: Option<String>,
    #[arg(long, conflicts_with = "git")]
    github: Option<String>,
    #[arg(long)]
    git: Option<String>,
    #[arg(long, requires = "github")]
    ssh: bool,
    #[arg(long, requires = "github")]
    create_private_repo: bool,
    #[arg(long = "1password", conflicts_with = "key_file")]
    one_password: bool,
    #[arg(long, conflicts_with = "op_vault")]
    op_vault_name: Option<String>,
    #[command(flatten)]
    op: op::Options,
    #[arg(long)]
    key_file: Option<PathBuf>,
    #[arg(long)]
    include_existing: bool,
    #[arg(long)]
    watch: bool,
}

fn platform() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Mac"
    } else if env::var_os("WSL_DISTRO_NAME").is_some() {
        "WSL"
    } else {
        "Linux"
    }
}

fn executable(name: &str) -> Option<PathBuf> {
    let filename = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|dir| dir.join(&filename))
        .find(|p| p.is_file())
}

fn op_path(path: Option<PathBuf>) -> Option<PathBuf> {
    if path.is_none() && platform() == "WSL" && executable("op").is_none() {
        return executable("op.exe");
    }
    path
}

fn root_path(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(Error::Invalid);
    }
    let path = abs(path)?;
    if path.try_exists()? {
        return Ok(fs::root(&path)?);
    }
    let parent = fs::root(path.parent().ok_or(Error::Invalid)?)?;
    let leaf = fs::relative(
        path.file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::Invalid)?,
    )?;
    Ok(parent.join(leaf))
}

fn files(root: &Path) -> Result<usize> {
    if !root.try_exists()? {
        return Ok(0);
    }
    let listing = ignore::Rules::load(root)?.list(root)?;
    if listing.incomplete {
        return Err(Error::Io);
    }
    Ok(listing.paths.iter().filter(|p| scan::supported(p)).count())
}

struct Session {
    interactive: bool,
    dry: bool,
    yes: bool,
    step: &'static str,
    resume: bool,
    command: &'static str,
}

impl Guided {
    pub fn run(self, json: bool) -> Output {
        let mut session = Session {
            interactive: !json
                && !self.non_interactive
                && std::io::stdin().is_terminal()
                && std::io::stdout().is_terminal(),
            dry: self.dry_run,
            yes: self.yes,
            step: "options",
            resume: false,
            command: "setup",
        };
        match session.execute(self.action) {
            Ok(data) => {
                let message = tui::report(&data);
                success("setup", json, data, message)
            }
            Err(error) => session.failure(error, json),
        }
    }
}

impl Session {
    fn failure(&self, error: Error, json: bool) -> Output {
        let hint = tui::hint(self.step, error);
        let retryable = matches!(
            error,
            Error::Busy
                | Error::Raced
                | Error::Offline
                | Error::OpUncertain
                | Error::OpUnavailable
                | Error::Auth
        );
        let next_command = match error {
            _ if self.resume => "setup resume",
            Error::GitHubSyncExists => "setup join",
            Error::GitHubNoSync => "setup init",
            Error::GitHubChanged => "setup",
            _ => self.command,
        };
        let mut out = error.output_with("setup", json, Value::Null, String::new(), |data| {
            data["status"] = json!(if self.resume { "interrupted" } else { "blocked" });
            data["step"] = json!(self.step);
            data["error"]["retryable"] = json!(retryable);
            data["next_action"] = json!({
                "command": next_command,
                "requires_user": !retryable || matches!(error, Error::Auth | Error::OpUnavailable | Error::OpUncertain),
                "hint": hint
            });
        });
        if !json {
            if self.interactive && error == Error::Confirm {
                out.stderr = text("中止しました。\n", "Cancelled.\n").to_owned();
                return out;
            }
            out.stderr.push_str(hint);
            out.stderr.push('\n');
            if self.resume {
                out.stderr.push_str(text(
                    "再開するには kakikake setup resume <フォルダ> を実行します。\n",
                    "Run kakikake setup resume <folder> to continue.\n",
                ));
            }
        }
        out
    }

    fn execute(&mut self, action: Option<Action>) -> Result<Value> {
        let action = match action {
            Some(a) => a,
            None if self.interactive => tui::wizard(self)?,
            None => return Err(Error::NeedInput),
        };
        self.command = match &action {
            Action::Doctor { .. } => "setup doctor",
            Action::Status { .. } => "setup status",
            Action::Init(_) => "setup init",
            Action::Join(_) => "setup join",
            Action::Resume { .. } => "setup resume",
            Action::Reset { .. } => "setup reset",
        };
        match action {
            Action::Doctor { op_exe } => {
                let options = op::Options {
                    op_exe: op_path(op_exe),
                    ..Default::default()
                };
                let git = executable("git").is_some();
                let github = github::login().is_ok();
                let op = options.accounts().is_ok_and(|a| !a.is_empty());
                Ok(
                    json!({"status": "diagnosed", "git":git, "github":github, "one_password":op,"device":platform()}),
                )
            }
            Action::Init(plan) => self.apply(plan, false),
            Action::Join(plan) => self.apply(plan, true),
            Action::Status { folder } => {
                self.step = "registration";
                let root = ledger::select(Some(&folder))?;
                status(&root)
            }
            Action::Resume {
                folder,
                watch,
                op_exe,
                op_document,
                op_create,
            } => {
                self.step = "registration";
                let root = ledger::select(Some(&folder))?;
                let _guard = (!self.dry).then(setup_lock).transpose()?;
                self.resume(&root, watch, op_path(op_exe), op_document, op_create)
            }
            Action::Reset { folder, vault_id } => self.reset(&folder, vault_id),
        }
    }

    fn apply(&mut self, mut plan: Plan, join: bool) -> Result<Value> {
        let root = root_path(&plan.folder)?;
        let device = plan.device.take().unwrap_or_else(|| platform().into());
        if !valid_device(&device)
            || (join && plan.create_private_repo)
            || (!join && plan.op.op_document.is_some())
        {
            return Err(Error::Invalid);
        }
        let github = plan.github.as_deref().map(github::slug).transpose()?;
        let git = if let Some(name) = &github {
            let ssh = plan.ssh
                || plan
                    .github
                    .as_deref()
                    .is_some_and(|v| v.starts_with("git@") || v.starts_with("ssh://"));
            Some(if ssh {
                format!("git@github.com:{name}.git")
            } else {
                format!("https://github.com/{name}.git")
            })
        } else {
            if plan
                .git
                .as_ref()
                .is_some_and(|p| !Path::new(p).is_absolute())
            {
                return Err(Error::Invalid);
            }
            plan.git.take()
        };
        let remote = git.clone().map(Remote::Git);
        if let Some(r) = &remote {
            r.validate()?;
        }
        let use_op = plan.one_password || plan.op.is_set() || plan.op_vault_name.is_some();
        if (use_op && plan.key_file.is_some())
            || (join && remote.is_none())
            || remote.is_some() != (use_op || plan.key_file.is_some())
        {
            return Err(Error::NeedInput);
        }
        let key_file = plan.key_file.as_deref().map(abs).transpose()?;
        let request = digest(&serde_json::to_vec(&(
            join,
            &device,
            &git,
            &key_file,
            use_op,
            &plan.op.op_account,
            &plan.op.op_vault,
            &plan.op_vault_name,
            &plan.op.op_document,
        ))?);
        self.step = "registration";
        let dir = ledger::directory(&root)?;
        if dir.is_dir() {
            let _guard = (!self.dry).then(setup_lock).transpose()?;
            let state = ledger::registered_state(&dir)?;
            if !state.setup.is_some_and(|intent| intent.request == request) {
                return Err(Error::Exists);
            }
            return self.resume(&root, plan.watch, op_path(plan.op.op_exe), None, false);
        }
        let mut locations = Vec::new();
        if let Some(path) = &key_file {
            if !join && path.try_exists()? {
                return Err(Error::Exists);
            }
            if join && !path.is_file() {
                return Err(Error::Path);
            }
            ledger::ensure_separate(ledger::home()?.parent().ok_or(Error::Invalid)?, path)?;
            locations.push(path.as_path());
        }
        if github.is_none()
            && let Some(path) = &git
        {
            locations.push(Path::new(path));
        }
        ledger::validate_layout(&root, &locations)?;
        #[cfg(windows)]
        check_management_path(&root, remote.as_ref())?;
        self.step = "include_existing";
        let count = files(&root)?;
        if count > 0 && !plan.include_existing {
            if !self.interactive || !tui::include(count)? {
                return Err(Error::Scope);
            }
            plan.include_existing = true;
        }
        // Explicit dry runs are local previews. The wizard has already inspected
        // its selection before asking how the sync key should be stored.
        let target = if let Some(name) = &github {
            self.step = "github";
            if let Some(selected) = plan.selected.take() {
                if selected.name != *name || selected.join() != join {
                    return Err(Error::GitHubChanged);
                }
                Some(selected)
            } else if self.dry {
                None
            } else {
                let target = github::inspect(name)?;
                target.check_operation(join, plan.create_private_repo)?;
                if target.kind == github::Kind::WithContent && !self.yes {
                    if !self.interactive {
                        return Err(Error::GitHubRepositoryNotEmpty);
                    }
                    if !tui::accept_target(&target, false)? {
                        return Err(Error::Confirm);
                    }
                }
                Some(target)
            }
        } else {
            None
        };
        if let Some(target) = &target {
            plan.create_private_repo = target.kind == github::Kind::Missing;
        }
        if use_op {
            if self.interactive {
                eprintln!(
                    "{}",
                    text("1Password の保管庫を確認中…", "Checking 1Password vaults…")
                );
            }
            plan.op.op_exe = op_path(plan.op.op_exe);
            self.resolve_op(&mut plan.op, plan.op_vault_name.as_deref())?;
        }
        let summary = json!({"status":"planned", "vault_root":safe(root.to_str().ok_or(Error::Invalid)?),
            "operation":if join {"join"} else {"init"}, "device":device, "github":github,
            "github_state":target.as_ref().map(|target|target.kind),
            "create_private_repo":plan.create_private_repo, "existing_files":count,
            "one_password":use_op, "op_account":plan.op.op_account, "op_vault":plan.op.op_vault,
            "key_file":key_file.as_ref().map(|p| safe(&p.to_string_lossy())), "watch":plan.watch});
        if self.dry {
            return Ok(summary);
        }
        if self.interactive && !self.yes && !tui::confirm(&summary)? {
            return Err(Error::Confirm);
        }
        if self.interactive {
            eprintln!(
                "{}",
                text(
                    "設定中です。本人確認が表示されたら承認してください。",
                    "Setting up. Approve any authentication prompts."
                )
            );
        }
        let _guard = setup_lock()?;
        ledger::validate_layout(&root, &locations)?;
        if let Some(target) = &target {
            self.step = "github";
            target.prepare()?;
        }
        if join && use_op && plan.op.op_document.is_none() {
            self.step = "find_document";
            discover_join(&mut plan.op, remote.as_ref().ok_or(Error::Invalid)?)?;
        }
        self.step = "register";
        let watch = plan.watch;
        let intent = SetupIntent {
            join,
            watch,
            request,
        };
        let args = Register {
            root: root.clone(),
            device,
            git,
            gcs: None,
            gcs_emulator: None,
            private: github.is_some(),
            key_file,
            op: plan.op,
            default: None,
            include_existing: plan.include_existing,
            exclude: vec![],
        };
        let result = register(args, join, true, Some(intent));
        if let Err(err) = result {
            self.step = match err {
                Error::OpUnavailable | Error::OpUncertain => "verify_1password",
                Error::Offline | Error::Auth | Error::Raced => "initial_sync",
                _ => "register",
            };
        }
        self.resume = dir.is_dir();
        self.finish(&root, result?, watch)
    }

    fn resolve_op(&mut self, options: &mut op::Options, name: Option<&str>) -> Result<()> {
        self.step = "op_account";
        options.check_executable()?;
        if options.op_account.is_none() {
            let accounts = options.accounts()?;
            options.op_account = Some(self.choose(&accounts, text("アカウント", "Account"))?);
        }
        self.step = "op_vault";
        if options.op_vault.is_none() {
            let mut vaults = options.vaults()?;
            if let Some(name) = name {
                vaults.retain(|(_, n)| n == name);
            } else if !self.interactive {
                vaults.retain(|(_, n)| n == "Private");
            } else {
                vaults.sort_by_key(|(_, n)| n != "Private");
            }
            options.op_vault =
                Some(self.choose(&vaults, text("同期キーの保管庫", "Vault for the sync key"))?);
        }
        options.registration()?;
        Ok(())
    }

    fn choose(&self, rows: &[(String, String)], title: &str) -> Result<String> {
        match rows {
            [] => Err(Error::NeedInput),
            [(id, _)] if !self.interactive || self.step == "op_account" => Ok(id.clone()),
            _ if self.interactive => {
                let names: Vec<_> = rows
                    .iter()
                    .map(|(id, n)| format!("{}  ({})", safe(n), id))
                    .collect();
                Ok(rows[tui::choose(title, &names)?].0.clone())
            }
            _ => Err(Error::NeedInput),
        }
    }
}

fn setup_lock() -> Result<std::fs::File> {
    let home = ledger::home()?;
    ledger::private_tree(&home)?;
    ledger::lease(&home, "setup.lock", Duration::ZERO)
}
