//! Local responses only. Any unexpected invocation fails the test.
use std::{env, fs, io::Write, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let dir = env::current_exe().unwrap().parent().unwrap().to_owned();
    let calls = dir.join("calls");
    let index = fs::read_to_string(&calls)
        .unwrap_or_default()
        .lines()
        .count();
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(calls)
        .unwrap();
    if args == ["repo", "create", "owner/notes", "--private"] {
        writeln!(log, "create").unwrap();
        return ExitCode::SUCCESS;
    }
    if !args.starts_with(&[
        "api".into(),
        "graphql".into(),
        "--hostname".into(),
        "github.com".into(),
    ]) || !["owner=owner", "name=notes", "branch=refs/heads/kakikake-v1"]
        .iter()
        .all(|s| args.iter().any(|arg| arg == s))
        || !args
            .iter()
            .any(|arg| arg.starts_with("query=query") && arg.contains("ref(qualifiedName:$branch)"))
    {
        writeln!(log, "unexpected").unwrap();
        return ExitCode::FAILURE;
    }
    writeln!(log, "inspect").unwrap();
    let reply = fs::read_to_string(dir.join(format!("{index}.json"))).unwrap();
    print!("{reply}");
    if reply.contains("\"errors\"") {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
