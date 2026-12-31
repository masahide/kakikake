//! 出力経路を変えても管理領域、原本、同じ端末の同期先を保護する。
use super::support::Fixture;
use std::{fs, path::Path};

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn a_new_sync_key_is_never_written_inside_the_management_area() {
    let f = Fixture::new();
    let pc = f.pc("登録前");
    fs::create_dir(&pc.home).unwrap();
    let key = pc.home.join("控え.kr");
    pc.fails(
        &[
            "vault",
            "init",
            path(&pc.root),
            "--device",
            "試験",
            "--git",
            path(&f.remote),
            "--key-file",
            path(&key),
        ],
        "",
        2,
        "invalid_argument",
    );
    assert!(!key.exists());
    assert!(!pc.home.join("vaults-v1").exists());
}

#[test]
fn all_seven_destinations_block_the_full_management_area_and_registered_roots() {
    let f = Fixture::new();
    let a = f.init();
    let sent = a.create("一枚.md", "送信済み");
    a.run(&["sync"]);
    let b = f.join("B");
    let local = b.create("別.md", "別の原本");
    b.append(&sent, "手元だけ");
    let backup = b.root.with_file_name("保管");
    let key = b.root.with_file_name("保管用.kr");
    b.confirm(&[
        "backup",
        "create",
        "--to",
        path(&backup),
        "--key-file",
        path(&key),
    ]);
    let id = a.confirm(&["vault", "purge", "--file", &sent])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    b.run(&["sync"]);
    let tip = f.tip();
    let other = b.root.with_file_name("別の登録");
    b.run(&["vault", "init", path(&other), "--device", "別"]);
    let nested = b.home.join("用途別");
    fs::create_dir(&nested).unwrap();
    let alternative = b.root.with_file_name("作らない");
    for parent in [
        &b.home,
        &nested,
        &b.home.join("vaults-v1"),
        &b.root,
        &other,
        &f.remote,
    ] {
        let out = parent.join("保護先");
        let to = path(&out);
        b.fails(
            &["vault", "export", "--to", to, "--preview"],
            "",
            2,
            "invalid_argument",
        );
        b.fails(
            &[
                "backup",
                "create",
                "--to",
                to,
                "--key-file",
                path(&alternative),
                "--preview",
            ],
            "",
            2,
            "invalid_argument",
        );
        b.fails(
            &[
                "backup",
                "create",
                "--to",
                path(&alternative),
                "--key-file",
                to,
                "--preview",
            ],
            "",
            2,
            "invalid_argument",
        );
        b.fails(&["restore", &local, "--to", to], "", 2, "invalid_argument");
        for args in [
            vec![
                "restore",
                "--from",
                path(&backup),
                "--key-file",
                path(&key),
                "--to",
                to,
            ],
            vec![
                "restore",
                "--from",
                "cloud",
                "--git",
                path(&f.remote),
                "--key-file",
                path(&f.key),
                "--to",
                to,
            ],
        ] {
            assert_eq!(b.detached(&args, 2)["error"]["code"], "invalid_argument");
        }
        b.fails(
            &["sync", "resolve", &id, "--rescue", to, "--preview"],
            "",
            2,
            "invalid_argument",
        );
        assert!(!out.exists() && !alternative.exists());
    }
    assert_eq!(f.tip(), tip);
    assert_eq!(
        fs::read_to_string(b.root.join("一枚.md")).unwrap(),
        "送信済み\n手元だけ"
    );
    b.assert_text("別.md", &local, "別の原本");
    assert_eq!(b.run(&["status"])["quarantines"][0]["quarantine_id"], id);
}

#[test]
fn registering_a_destination_parent_after_preview_blocks_confirmation_and_release() {
    let f = Fixture::new();
    let a = f.init();
    let sent = a.create("一枚.md", "先頭");
    a.run(&["sync"]);
    let b = f.join("B");
    b.append(&sent, "手元だけ");
    let id = a.confirm(&["vault", "purge", "--file", &sent])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    b.run(&["sync"]);
    let dir = b.root.with_file_name("新しい作業場所");
    fs::create_dir(&dir).unwrap();
    let rescue = dir.join("手元に救出");
    let copy = dir.join("控え");
    b.confirm(&["sync", "resolve", &id, "--rescue", path(&rescue)]);
    let release = b.run(&[
        "sync",
        "resolve",
        &id,
        "--release",
        path(&rescue),
        "--preview",
    ]);
    let token = b.run(&["vault", "export", "--to", path(&copy), "--preview"]);
    b.run(&[
        "vault",
        "init",
        path(&dir),
        "--device",
        "別",
        "--include-existing",
    ]);
    b.fails(
        &[
            "vault",
            "export",
            "--to",
            path(&copy),
            "--confirm",
            token["confirmation_id"].as_str().unwrap(),
        ],
        "",
        2,
        "invalid_argument",
    );
    b.fails(
        &[
            "sync",
            "resolve",
            &id,
            "--release",
            path(&rescue),
            "--confirm",
            release["confirmation_id"].as_str().unwrap(),
        ],
        "",
        2,
        "invalid_argument",
    );
    assert!(!copy.exists());
    assert_eq!(b.run(&["status"])["quarantines"][0]["quarantine_id"], id);
}
