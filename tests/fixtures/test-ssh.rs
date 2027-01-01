//! A fixture selected by Git's core.sshCommand. Never open a network connection.
use std::{env, fs, process::Command};

fn main() {
    let dir = env::current_exe().unwrap().parent().unwrap().to_owned();
    let args: Vec<_> = env::args().skip(1).collect();
    let [.., host, service] = args.as_slice() else {
        panic!("expected Git SSH arguments");
    };
    assert_eq!(host, "git@ghe.example.test");
    let service = match service.as_str() {
        "git-upload-pack 'owner/notes.git'" => "upload-pack",
        "git-receive-pack 'owner/notes.git'" => "receive-pack",
        _ => panic!("unexpected repository or Git command"),
    };
    if dir.join("deny").exists() {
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
