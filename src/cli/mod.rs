mod i18n;
#[path = "../live/mod.rs"]
mod live;
mod output;
#[cfg(test)]
mod tests;

use clap::{Args, Parser, Subcommand, error::ErrorKind};
use i18n::Language;
use std::ffi::OsString;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
}

#[derive(Parser)]
#[command(name = "kakikake", disable_help_subcommand = true)]
struct Cli {
    #[arg(long, short = 'V')]
    version: bool,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true, value_enum)]
    lang: Option<Language>,
    #[arg(long, global = true)]
    vault: Option<std::path::PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    Uninstall {
        #[arg(long)]
        force: bool,
    },
    #[command(hide = true)]
    SelfInstall {
        #[arg(long)]
        sha256: String,
    },
    Setup(Box<live::Guided>),
    Vault(live::Setup),
    Restore(live::Restore),
    Backup(live::Backup),
    Scan,
    Replacement(live::Replacement),
    Watch(live::Watch),
    Add(live::Add),
    Sync(live::Sync),
    Log {
        #[command(flatten)]
        filters: LogFilters,
        #[arg(long, num_args = 0..=1, default_missing_value = "")]
        cursor: Option<String>,
    },
    Search {
        #[command(flatten)]
        filters: SearchFilters,
        #[arg(long, num_args = 0..=1, default_missing_value = "")]
        cursor: Option<String>,
    },
    Show {
        #[arg(required = true)]
        refs: Vec<String>,
        #[arg(long, conflicts_with = "compare")]
        lines: Option<String>,
        #[arg(long)]
        compare: Option<String>,
    },
    Status {
        #[arg(conflicts_with = "path")]
        reference: Option<String>,
        #[arg(long)]
        path: Option<String>,
    },
}

#[derive(Args, serde::Serialize)]
struct SearchFilters {
    #[arg(required = true)]
    terms: Vec<String>,
    #[arg(long)]
    history: bool,
    #[arg(long)]
    deleted: bool,
    #[arg(long)]
    path: Option<String>,
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

#[derive(Args, serde::Serialize)]
struct LogFilters {
    #[arg(conflicts_with = "last_active_day")]
    day: Option<String>,
    #[arg(long)]
    last_active_day: bool,
    #[arg(long)]
    before: Option<String>,
    #[arg(long)]
    file: Option<String>,
    #[arg(long)]
    device: Option<String>,
    #[arg(long)]
    path: Option<String>,
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

pub fn run(args: Vec<OsString>) -> Output {
    dispatch(args, None, Language::detect())
}

fn dispatch(args: Vec<OsString>, served: Option<live::Served<'_>>, default: Language) -> Output {
    // clapがサブコマンド前後のグローバル引数を統合する前に重複を拒否する。
    let options = args.iter().take_while(|arg| *arg != "--");
    let json_count = options.clone().filter(|arg| *arg == "--json").count();
    let vault_count = options
        .clone()
        .filter(|arg| *arg == "--vault" || arg.as_encoded_bytes().starts_with(b"--vault="))
        .count();
    let json = json_count != 0;
    let name = command_name(args.iter().map(|a| a.as_os_str()));
    // clap は --help で解析を打ち切るため、ヘルプや引数エラーの言語も先に決める。
    let Ok(lang) = Language::option(options) else {
        return default.scope(|| live::Error::InvalidLanguage.output(name, json));
    };
    lang.unwrap_or(default).scope(|| {
        if json_count > 1 || vault_count > 1 {
            return live::Error::Invalid.output(name, json);
        }
        let parsed = Cli::try_parse_from(
            std::iter::once(OsString::from("kakikake")).chain(args.iter().cloned()),
        );
        let cli = match parsed {
            Ok(cli) => cli,
            Err(e) if e.kind() == ErrorKind::DisplayHelp => return live::help(name, json),
            // clap の診断には入力した検索語やパスが含まれるので、固定文で返す。
            Err(_) => return live::Error::Invalid.output(name, json),
        };
        if cli.version {
            if cli.command.is_some() || cli.vault.is_some() || served.is_some() {
                return live::Error::Invalid.output(name, json);
            }
            return live::lifecycle::version(json);
        }
        let Some(command) = cli.command else {
            return live::help(name, cli.json);
        };
        if json != cli.json || lang != cli.lang {
            return live::Error::Invalid.output(name, json);
        }
        live::run(cli.vault, command, &args, served, cli.json)
            .unwrap_or_else(|e| e.output(name, json))
    })
}

// ヘルプとエラーには既知のコマンド名だけを使い、グローバル引数の値を誤認しない。
fn command_name<'a>(mut args: impl Iterator<Item = &'a std::ffi::OsStr>) -> &'static str {
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--vault" | "--lang") => {
                args.next();
            }
            Some("--json") => (),
            Some(value) if value.starts_with("--vault=") || value.starts_with("--lang=") => (),
            Some("log") => return "log",
            Some("search") => return "search",
            Some("show") => return "show",
            Some("status") => return "status",
            Some("vault") => return "vault",
            Some("setup") => return "setup",
            Some("uninstall") => return "uninstall",
            Some("self-install") => return "self-install",
            Some("restore") => return "restore",
            Some("backup") => return "backup",
            Some("watch") => return "watch",
            Some("add") => return "add",
            Some("sync") => return "sync",
            Some("scan") => return "scan",
            Some("replacement") => return "replacement",
            _ => break,
        }
    }
    "unknown"
}
