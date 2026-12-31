#[path = "../live/mod.rs"]
mod live;
mod output;
mod pages;
#[cfg(test)]
mod tests;

use crate::demo::{self, Scenario};
use clap::{Args, Parser, Subcommand, error::ErrorKind};
use kakikake::query::{Compare, Day, LogQuery, QueryError, Show};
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
    #[arg(long, global = true, num_args = 0..=1, require_equals = true,
          default_missing_value = "standard", value_parser = scenario)]
    demo: Option<Scenario>,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    vault: Option<std::path::PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

fn scenario(s: &str) -> Result<Scenario, &'static str> {
    match s {
        "standard" => Ok(Scenario::Standard),
        "missing" => Ok(Scenario::Missing),
        "history" => Ok(Scenario::History),
        "withheld" => Ok(Scenario::Withheld),
        "pending" => Ok(Scenario::Pending),
        "partial" => Ok(Scenario::Partial),
        "unverified" => Ok(Scenario::Unverified),
        "locked" => Ok(Scenario::Locked),
        "conflict" => Ok(Scenario::Conflict),
        "unrecorded" => Ok(Scenario::Unrecorded),
        "recorded" => Ok(Scenario::Recorded),
        "quota" => Ok(Scenario::Quota),
        "practice" => Ok(Scenario::Practice),
        _ => Err("未対応のデモです"),
    }
}

#[derive(Subcommand)]
enum Command {
    Vault(live::Setup),
    Restore(live::Restore),
    Backup(live::Backup),
    Scan,
    Watch(live::Watch),
    Add(live::Add),
    Sync(live::Sync),
    Log {
        #[command(flatten)]
        filters: LogFilters,
        #[arg(long, num_args = 0..=1, default_missing_value = "", allow_hyphen_values = true)]
        cursor: Option<String>,
    },
    Search {
        #[command(flatten)]
        filters: SearchFilters,
        #[arg(long, num_args = 0..=1, default_missing_value = "", allow_hyphen_values = true)]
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

#[derive(Args, Hash, serde::Serialize)]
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

#[derive(Args, Hash, serde::Serialize)]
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

impl LogFilters {
    fn query(&self) -> Result<LogQuery, QueryError> {
        let day = match self.day.as_deref() {
            None if self.last_active_day => Day::LastActiveDay,
            None => Day::Recent,
            Some("today") => Day::Today,
            Some("yesterday") => Day::Yesterday,
            Some(date) if date.len() == 10 => {
                Day::Date(date.parse().map_err(|_| QueryError::InvalidArgument)?)
            }
            _ => return Err(QueryError::InvalidArgument),
        };
        if self.limit == 0 || self.path.as_deref() == Some("") || self.device.as_deref() == Some("")
        {
            return Err(QueryError::InvalidArgument);
        }
        Ok(LogQuery {
            day,
            limit: self.limit,
            before: self.before.as_deref().map(demo::lookup),
            file: self.file.as_deref().map(demo::lookup),
            device: self.device.clone(),
            path: self.path.clone(),
        })
    }
}

pub fn run(args: Vec<OsString>) -> Output {
    dispatch(args, None)
}
fn dispatch(args: Vec<OsString>, served: Option<(&std::path::Path, Option<&str>)>) -> Output {
    // clapがサブコマンド前後のグローバル引数を統合する前に重複を拒否する。
    let mut options = args.iter().take_while(|arg| *arg != "--");
    let demo_count = options
        .clone()
        .filter(|arg| *arg == "--demo" || arg.as_encoded_bytes().starts_with(b"--demo="))
        .count();
    let json_count = options.clone().filter(|arg| *arg == "--json").count();
    let vault_count = options
        .clone()
        .filter(|arg| *arg == "--vault" || arg.as_encoded_bytes().starts_with(b"--vault="))
        .count();
    let (demo, json) = (demo_count != 0, json_count != 0);
    // clapの診断には原入力が含まれる。失敗時も許可した名前と固定文だけを返す。
    let name = options
        .find_map(|arg| match arg.to_str() {
            Some("log") => Some("log"),
            Some("search") => Some("search"),
            Some("show") => Some("show"),
            Some("status") => Some("status"),
            Some("vault") => Some("vault"),
            Some("restore") => Some("restore"),
            Some("backup") => Some("backup"),
            Some("watch") => Some("watch"),
            Some("add") => Some("add"),
            Some("sync") => Some("sync"),
            Some("scan") => Some("scan"),
            _ => None,
        })
        .unwrap_or("unknown");
    if demo_count > 1 || json_count > 1 || vault_count > 1 || (demo && vault_count > 0) {
        return output::failure(name, demo, json, QueryError::InvalidArgument);
    }
    let parsed = Cli::try_parse_from(
        std::iter::once(OsString::from("kakikake")).chain(args.iter().cloned()),
    );
    let cli = match parsed {
        Ok(cli) => cli,
        Err(e) if e.kind() == ErrorKind::DisplayHelp && !demo => return live::help(name, json),
        Err(e) if e.kind() == ErrorKind::DisplayHelp => return output::help(demo, json),
        Err(_) if !demo => return live::Error::Invalid.output(name, json),
        Err(_) => return output::failure(name, demo, json, QueryError::InvalidArgument),
    };
    let Some(command) = cli.command else {
        return if demo {
            output::help(true, cli.json)
        } else {
            live::help(name, cli.json)
        };
    };
    let Some(scenario) = cli.demo else {
        if json != cli.json {
            return live::Error::Invalid.output(name, json);
        }
        return live::run(cli.vault, command, &args, served, cli.json)
            .unwrap_or_else(|e| e.output(name, json));
    };
    command
        .execute(scenario, cli.json)
        // 値の欠けた --cursor が --json を取り込んだ場合もJSONで診断する。
        .unwrap_or_else(|error| output::failure(name, true, json, error))
}

impl Command {
    fn execute(self, scenario: Scenario, json: bool) -> Result<Output, QueryError> {
        match self {
            Command::Vault(_)
            | Command::Restore(_)
            | Command::Backup(_)
            | Command::Watch(_)
            | Command::Scan
            | Command::Sync(_)
            | Command::Add(_) => Err(QueryError::InvalidArgument),
            Command::Status { reference, path } => {
                let fixture = demo::fixture(scenario, path.as_deref());
                Ok(match (reference, path) {
                    (None, None) => output::status::overview(fixture.reader.status(), json),
                    (Some(name), None) if !name.is_empty() => output::status::version(
                        fixture.reader.status_version(demo::lookup(&name)),
                        json,
                    ),
                    (None, Some(_)) => output::status::path(fixture.check(), json),
                    _ => return Err(QueryError::InvalidArgument),
                })
            }
            Command::Log { filters, cursor } => {
                pages::log(scenario, &filters, cursor.as_deref(), json)
            }
            Command::Search { filters, cursor } => {
                pages::search(scenario, &filters, cursor.as_deref(), json)
            }
            Command::Show {
                refs,
                lines,
                compare,
            } => {
                let ids: Vec<_> = refs.iter().map(|s| demo::lookup(s)).collect();
                let query = match (ids.as_slice(), lines, compare.as_deref()) {
                    ([id], Some(range), None) => {
                        let (start, end) =
                            range.split_once('-').ok_or(QueryError::InvalidArgument)?;
                        let line =
                            |s: &str| s.parse::<usize>().map_err(|_| QueryError::InvalidArgument);
                        Show::Lines(*id, line(start)?..=line(end)?)
                    }
                    ([id], None, Some(other)) => {
                        let target = if other == "current" {
                            Compare::Current
                        } else {
                            Compare::Version(demo::lookup(other))
                        };
                        Show::Compare(*id, target)
                    }
                    (_, None, None) => Show::Many(&ids),
                    _ => return Err(QueryError::InvalidArgument),
                };
                let reader = demo::reader(scenario);
                Ok(output::show(reader.show(query), compare.is_some(), json))
            }
        }
    }
}
