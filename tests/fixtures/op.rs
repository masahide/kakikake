//! テスト専用。実際の op や保管庫は使用せず、試験プロセスのメモリとだけ通信する。
use std::{
    env, fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpStream},
    process,
};

fn option(args: &mut Vec<String>, flag: &str) -> String {
    let index = args.iter().position(|a| a == flag).expect("missing option");
    args.remove(index);
    args.remove(index)
}

fn main() {
    // 外部 CLI の診断が、成功・失敗のいずれでも出力やログに転記されないことを試す。
    eprintln!("private-mock-op-diagnostic");
    let mut args: Vec<_> = env::args()
        .skip(1)
        .filter(|a| !matches!(a.as_str(), "--cache=false" | "--no-color"))
        .collect();
    assert!(env::vars().all(|(_, v)| !v.contains("KKR1")));
    assert!(args.iter().all(|a| !a.contains("KKR1")));
    if args[0] == "account" {
        assert_eq!(args, ["account", "list", "--format", "json"]);
        println!(r#"[{{"account_uuid":"aaaaaaaaaaaaaaaaaaaaaaaaaa"}}]"#);
        return;
    }
    assert!(option(&mut args, "--account") == "a".repeat(26));
    if args[0] == "vault" {
        assert_eq!(args, ["vault", "list", "--format", "json"]);
        println!(r#"[{{"name":"家族共有","id":"cccccccccccccccccccccccccc"}},{{"name":"Private","id":"bbbbbbbbbbbbbbbbbbbbbbbbbb"}}]"#);
        return;
    }
    assert!(option(&mut args, "--vault") == "b".repeat(26));
    assert!(args.len() >= 3 && (args[0] == "document" || (args[0] == "item" && args[1] == "edit")));

    // テストごとのポートと識別子。復元キーをファイルや環境変数に書き出さない。
    let info = fs::read(env::current_exe().unwrap().with_file_name("endpoint")).unwrap();
    let port = u16::from_be_bytes([info[0], info[1]]);
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    socket.write_all(&info[2..]).unwrap();
    match args[1].as_str() {
        "edit" => {
            assert_eq!(args[0], "item");
            assert_eq!(option(&mut args, "--format"), "json");
            assert!(args.len() == 4 && args[2].len() == 26);
            let line = args[3].strip_prefix("notesPlain=").unwrap();
            socket.write_all(b"note").unwrap();
            socket.write_all(args[2].as_bytes()).unwrap();
            socket.write_all(line.as_bytes()).unwrap();
        }
        "list" => {
            assert_eq!(args, ["document", "list", "--format", "json"]);
            socket.write_all(b"list").unwrap();
        }
        "create" => {
            let filename = option(&mut args, "--file-name");
            let title = option(&mut args, "--title");
            assert!(option(&mut args, "--format") == "json");
            assert!(args.len() == 3 && args[2] == "-");
            let mut body = Vec::new();
            io::stdin().take(101).read_to_end(&mut body).unwrap();
            assert!(body.len() == 100 && body.starts_with(b"KKR1"));
            let id = std::str::from_utf8(&body[4..36]).unwrap();
            assert!(title.ends_with(id) && filename.ends_with(&format!("{id}.recovery")));
            socket.write_all(&body).unwrap();
        }
        "get" => {
            assert!(args.len() == 3 && args[2].len() == 26);
            socket.write_all(args[2].as_bytes()).unwrap();
        }
        _ => panic!("unexpected operation"),
    }
    socket.shutdown(Shutdown::Write).unwrap();
    let mut reply = Vec::new();
    socket.read_to_end(&mut reply).unwrap();
    if reply.is_empty() {
        print!("private-mock-op-error");
        process::exit(1);
    }
    io::stdout().write_all(&reply).unwrap();
}
