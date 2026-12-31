use super::support::Pc;
use serde_json::Value;
use std::{fs, path::Path};

fn run_at(pc: &Pc, here: &Path, args: &[&str], code: i32) -> Value {
    let out = pc
        .command()
        .current_dir(here)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(code), "{:?}", data["error"]);
    data
}

#[test]
fn current_directory_selects_only_registered_ancestors_and_explicit_vault_wins() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let list = ["vault", "list"];
    let current = ["vault", "current"];
    assert!(
        pc.detached(&list, 0)["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let first = pc.local_init(&[], 0);
    assert_eq!(pc.detached(&current, 0)["vault_id"], first["vault_id"]);
    let second = tmp.path().join("作業ノート別");
    let other = pc.detached(
        &[
            "vault",
            "init",
            second.to_str().unwrap(),
            "--device",
            "別の端末",
        ],
        0,
    );
    let here = second.join("案件").join("資料");
    fs::create_dir_all(&here).unwrap();
    let items = pc.detached(&list, 0)["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .any(|item| item["vault_id"] == other["vault_id"])
    );
    assert_eq!(pc.detached(&current, 5)["error"]["code"], "needs_input");
    let sibling = tmp.path().join("作業ノート別のコピー");
    fs::create_dir(&sibling).unwrap();
    fs::write(sibling.join(".kakikakeignore"), "*.md").unwrap();
    assert_eq!(
        run_at(&pc, &sibling, &["log"], 5)["error"]["code"],
        "needs_input"
    );

    let selected = run_at(&pc, &here, &current, 0);
    assert_eq!(selected["vault_id"], other["vault_id"]);
    assert_eq!(
        run_at(&pc, &second, &["status"], 0)["vault_root"],
        selected["root"]
    );
    assert_eq!(
        run_at(&pc, &pc.root, &current, 0)["vault_id"],
        first["vault_id"]
    );
    let explicit = ["--vault", pc.root.to_str().unwrap(), "vault", "current"];
    assert_eq!(
        run_at(&pc, &here, &explicit, 0)["vault_id"],
        first["vault_id"]
    );
    assert_eq!(
        run_at(&pc, &here, &["--vault", ".", "log"], 2)["error"]["code"],
        "invalid_argument"
    );

    // 対象だけを切り替える。ファイル指定は従来どおり登録先からの相対パス。
    run_at(&pc, &here, &["add", "--new", "memo.md", "新しいメモ"], 0);
    assert!(second.join("memo.md").is_file());
    assert!(!here.join("memo.md").exists());
    assert!(!pc.root.join("memo.md").exists());
    assert!(pc.ids().is_empty());
    assert_eq!(
        run_at(&pc, &here, &["log"], 0)["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
#[cfg(unix)]
fn backslash_in_a_directory_name_cannot_select_an_unrelated_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let second = tmp.path().join("work/notes");
    fs::create_dir_all(&second).unwrap();
    pc.detached(
        &[
            "vault",
            "init",
            second.to_str().unwrap(),
            "--device",
            "Work",
        ],
        0,
    );
    let here = tmp.path().join(r"work\notes").join("child");
    fs::create_dir_all(&here).unwrap();
    let result = run_at(&pc, &here, &["add", "--new", "memo.md", "メモ"], 5);
    assert_eq!(result["error"]["code"], "needs_input");
    assert!(!second.join("memo.md").exists());
    assert!(!pc.root.join("memo.md").exists());
}

#[test]
fn unrelated_unreadable_registration_does_not_hide_a_matching_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    let registration = pc.local_init(&[], 0);
    let broken = pc.home.join("vaults-v1").join("0".repeat(64));
    fs::create_dir(&broken).unwrap();
    let list = pc.detached(&["vault", "list"], 8);
    assert_eq!(list["error"]["code"], "partial_result");
    assert_eq!(list["unreadable"], 1);
    assert_eq!(list["items"][0]["vault_id"], registration["vault_id"]);
    let current = run_at(&pc, &pc.root, &["vault", "current"], 0);
    assert_eq!(current["vault_id"], registration["vault_id"]);
    assert_eq!(pc.detached(&["status"], 5)["error"]["code"], "needs_input");
}
