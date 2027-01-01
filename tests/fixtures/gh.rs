//! Local responses only. Any unexpected invocation fails the test.
use std::{env, fs, io::Write, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let dir = env::current_exe().unwrap().parent().unwrap().to_owned();
    if dir.join("gh-disabled").exists() {
        fs::write(dir.join("gh-called-while-disabled"), "").unwrap();
        return ExitCode::FAILURE;
    }
    let host = fs::read_to_string(dir.join("host")).unwrap_or_else(|_| "github.com".into());
    if args.first().is_some_and(|cmd|cmd=="auth") {
        assert_eq!(&args[..6], ["auth","status","--active","--json","hosts","--jq"]);
        assert_eq!(args[6], r#"[.hosts[][] | select(.active == true) | if .state == "success" then .host else null end]"#);
        assert!(env::var_os("GH_HOST").is_none());
        let mut auth=fs::OpenOptions::new().create(true).append(true).open(dir.join("auth.log")).unwrap();
        if args.len()==7 {
            writeln!(auth,"all").unwrap();
        } else {
            assert_eq!(&args[7..], ["--hostname",host.as_str()]);
            writeln!(auth,"{host}").unwrap();
        }
        if dir.join("auth-failure").exists() {
            eprintln!("authentication diagnostic must stay private");
            return ExitCode::FAILURE;
        }
        let hosts=fs::read_to_string(dir.join("hosts.json")).unwrap_or_else(|_|r#"["github.com"]"#.into());
        println!("{hosts}");
        return ExitCode::SUCCESS;
    }
    assert_eq!(env::var("GH_HOST").unwrap(),host);
    assert!(env::var_os("GH_REPO").is_none());
    if args==["config","get","git_protocol","--host",host.as_str()] {
        println!("{}",fs::read_to_string(dir.join("protocol")).unwrap_or_else(|_| "https".into()));
        return ExitCode::SUCCESS;
    }
    if args==["api","user","--hostname",host.as_str()] {
        println!(r#"{{"login":"owner"}}"#);
        return ExitCode::SUCCESS;
    }
    if args.starts_with(&["repo".into(),"list".into()]) {
        println!(r#"[{{"nameWithOwner":"owner/notes","isPrivate":true,"visibility":"PRIVATE","isArchived":false}}]"#);
        return ExitCode::SUCCESS;
    }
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
        host,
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
