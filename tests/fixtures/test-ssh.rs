//! A fixture selected by Git's core.sshCommand. Never open a network connection.
use std::{env, fs, process::Command};

fn main() {
    let dir = env::current_exe().unwrap().parent().unwrap().to_owned();
    let args: Vec<_> = env::args().skip(1).collect();
    let alias = fs::read_to_string(dir.join("ssh-alias")).ok();
    if let [option, .., host] = args.as_slice()
        && option == "-G"
    {
        assert_eq!(&args[..args.len() - 1], ["-G", "-o", "CanonicalizeHostname=no", "-l", "git", "--"]);
        let hostname = if alias.as_ref() == Some(host) {
            "github.com"
        } else {
            host
        };
        println!("hostname {hostname}");
        return;
    }
    let [.., host, service] = args.as_slice() else {
        panic!("expected Git SSH arguments");
    };
    let expected = alias.as_deref().unwrap_or("ghe.example.test");
    assert_eq!(host, &format!("git@{expected}"));
    let service = match service.as_str() {
        "git-upload-pack 'owner/notes.git'" => "upload-pack",
        "git-receive-pack 'owner/notes.git'" => "receive-pack",
        _ => panic!("unexpected repository or Git command"),
    };
    if dir.join("deny").exists()
        || (service == "receive-pack" && dir.join("deny-push").exists())
    {
        eprintln!("Permission denied (publickey).");
        std::process::exit(1);
    }
    let bare = fs::read_to_string(dir.join("bare")).unwrap();
    let status = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .arg(service)
        .arg(bare)
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
