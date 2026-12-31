//! 置換保存の承認と解除。
use super::support::Pc;
use serde_json::json;
use std::fs;

fn replace(pc: &Pc, path: &str, text: &str) {
    let path = pc.root.join(path);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text).unwrap();
    fs::rename(tmp, path).unwrap();
}

const NOTE: &str = "note.md";

#[test]
fn remember_is_a_separate_decision_and_never_resolves_an_old_hold_implicitly() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "初稿");
    replace(&pc, NOTE, "次稿");
    pc.run(&["scan"]);
    let status = pc.run(&["status"]);
    let file = status["holds"][0]["hold_id"].as_str().unwrap();
    pc.fails(
        &["replacement", "allow", "--path", NOTE, "--preview"],
        "",
        6,
        "conflict",
    );
    let once = pc.run(&["sync", "resolve", file, "--same", "--preview"]);
    pc.fails(
        &[
            "sync",
            "resolve",
            file,
            "--same",
            "--remember",
            "--confirm",
            once["confirmation_id"].as_str().unwrap(),
        ],
        "",
        5,
        "confirmation_required",
    );
    pc.confirm(&["sync", "resolve", file, "--same"]);
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    replace(&pc, NOTE, "三稿");
    assert_eq!(pc.run(&["scan"])["held"], 1);
    let future = ["sync", "resolve", file, "--same", "--remember"];
    let preview = pc.run(&["sync", "resolve", file, "--same", "--remember", "--preview"]);
    assert!(preview["warning"].as_str().unwrap().contains("別文書"));
    replace(&pc, NOTE, "四稿");
    pc.fails(
        &[
            "sync",
            "resolve",
            file,
            "--same",
            "--remember",
            "--confirm",
            preview["confirmation_id"].as_str().unwrap(),
        ],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    pc.run(&["scan"]);
    pc.confirm(&future);
    assert_eq!(
        pc.run(&["replacement", "list"])["rules"][0]["file_id"],
        file
    );
    replace(&pc, NOTE, "五稿");
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(
        pc.run(&["log", "--file", &first])["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!(pc.run(&["status"])["holds"], json!([]));
}

#[test]
fn a_folder_approval_is_local_to_its_immediate_text_files_and_revocable() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let path = "notes/one.md";
    let nested = "notes/sub/two.md";
    pc.create(path, "初稿");
    pc.create(nested, "別の文書");
    let rule = ["replacement", "allow", "--folder", "notes"];
    pc.confirm(&rule);
    let later = "notes/later.txt";
    pc.create(later, "後から作成");
    // 別の文書の inode 再利用と混同しないよう、置換用の実体を先に揃える。
    let paths = [path, nested, later].map(|name| pc.root.join(name));
    for name in &paths {
        fs::write(name.with_extension("tmp"), "追記した版").unwrap();
    }
    for name in paths {
        fs::rename(name.with_extension("tmp"), name).unwrap();
    }
    let scan = pc.run(&["scan"]);
    assert_eq!(scan["held"], 1);
    assert_eq!(scan["recorded"], 2);
    assert_eq!(
        pc.cli(&["status", "--path", nested], "", 1)["working_copy"]["reason"],
        "identity_unknown"
    );
    fs::write(pc.root.join(path), "上書き").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    pc.confirm(&["replacement", "revoke", "--folder", "notes"]);
    replace(&pc, path, "承認を取り消した後");
    assert_eq!(pc.run(&["scan"])["held"], 1);
    assert_eq!(pc.run(&["status"])["holds"].as_array().unwrap().len(), 2);
}

#[test]
fn allowing_a_document_requires_the_same_file_and_base_on_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    pc.create(NOTE, "初稿");
    let offer = pc.run(&["replacement", "allow", "--path", NOTE, "--preview"]);
    replace(&pc, NOTE, "初稿");
    pc.fails(
        &[
            "replacement",
            "allow",
            "--path",
            NOTE,
            "--confirm",
            offer["confirmation_id"].as_str().unwrap(),
        ],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    assert_eq!(pc.run(&["scan"])["held"], 1);
}

#[cfg(target_os = "linux")]
#[test]
fn a_reused_inode_at_another_name_cannot_publish_either_file() {
    use std::os::unix::fs::MetadataExt;
    let fixture = super::support::Fixture::new();
    let pc = fixture.init();
    let first = pc.create(NOTE, "初稿");
    pc.run(&["sync"]);
    pc.confirm(&["replacement", "allow", "--path", NOTE]);
    let path = pc.root.join(NOTE);
    let number = fs::metadata(&path).unwrap().ino();
    replace(&pc, NOTE, "置換");
    let alias = pc.root.join("a.md");
    fs::write(&alias, "無関係な別の文書").unwrap();
    if fs::metadata(&alias).unwrap().ino() != number {
        // ファイルシステムが番号を再利用しないときは、独立した文書。
        assert_eq!(pc.run(&["scan"])["recorded"], 2);
        return;
    }
    eprintln!("置換で解放された inode の再利用を確認");
    assert_eq!(pc.run(&["sync"])["sent"], 0);
    assert_eq!(pc.run(&["sync"])["sent"], 0);
    assert_eq!(pc.ids(), [first.clone()].into());
    let peer = fixture.join("相手");
    assert!(!peer.root.join("a.md").exists());
    peer.assert_text(NOTE, &first, "初稿");
}
