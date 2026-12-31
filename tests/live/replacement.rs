//! 置換保存は既定で同じ文書の続き。個別に確認を求める場所を指定できる。
use super::support::Pc;
use serde_json::json;
use std::fs;

fn replace(pc: &Pc, path: &str, bytes: impl AsRef<[u8]>) {
    let path = pc.root.join(path);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).unwrap();
    fs::rename(tmp, path).unwrap();
}

const NOTE: &str = "note.md";

#[test]
fn resuming_automatic_replacements_requires_confirmation_for_the_selected_path() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let other = "other.md";
    for path in [NOTE, other] {
        pc.create(path, "初稿");
        pc.confirm(&["replacement", "hold", "--path", path]);
    }
    let offer = pc.run(&["replacement", "auto", "--path", NOTE, "--preview"]);
    pc.fails(
        &[
            "replacement",
            "auto",
            "--path",
            other,
            "--confirm",
            offer["confirmation_id"].as_str().unwrap(),
        ],
        "",
        5,
        "confirmation_required",
    );
    assert_eq!(
        pc.run(&["replacement", "list"])["rules"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    replace(&pc, other, "確認待ち");
    assert_eq!(pc.run(&["scan"])["held"], 1);
    assert_eq!(pc.ids().len(), 2);
}

#[test]
fn auto_keeps_an_unscanned_replacement_made_during_confirmation_on_hold() {
    let f = super::support::Fixture::new();
    let pc = f.init();
    let first = pc.create(NOTE, "初稿");
    pc.run(&["sync"]);
    pc.confirm(&["replacement", "hold", "--path", NOTE]);
    let offer = pc.run(&["replacement", "auto", "--path", NOTE, "--preview"]);
    replace(&pc, NOTE, "設定中の保存");
    pc.run(&[
        "replacement",
        "auto",
        "--path",
        NOTE,
        "--confirm",
        offer["confirmation_id"].as_str().unwrap(),
    ]);
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    assert_eq!(pc.run(&["sync"])["sent"], 0);
    assert_eq!(
        pc.run(&["status"])["holds"][0]["reason"],
        "identity_unknown"
    );
    f.join("受信側").assert_text(NOTE, &first, "初稿");
}

#[test]
fn path_hold_survives_one_resolution_and_auto_never_resolves_old_candidates() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let first = pc.create(NOTE, "初稿");
    pc.confirm(&["replacement", "hold", "--path", NOTE]);
    assert_eq!(pc.run(&["replacement", "list"])["rules"][0]["path"], NOTE);
    replace(&pc, NOTE, "次稿");
    assert_eq!(pc.run(&["scan"])["held"], 1);
    let status = pc.run(&["status"]);
    assert_eq!(status["holds"][0]["reason"], "identity_unknown");
    let file = status["holds"][0]["hold_id"].as_str().unwrap();
    let once = ["sync", "resolve", file, "--same"];
    pc.confirm(&once);
    replace(&pc, NOTE, "三稿");
    assert_eq!(pc.run(&["scan"])["held"], 1);
    pc.confirm(&["replacement", "auto", "--path", NOTE]);
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.run(&["status"])["holds"][0]["hold_id"], file);
    let preview = pc.run(&["sync", "resolve", file, "--same", "--preview"]);
    replace(&pc, NOTE, "四稿");
    pc.fails(
        &[
            "sync",
            "resolve",
            file,
            "--same",
            "--confirm",
            preview["confirmation_id"].as_str().unwrap(),
        ],
        "",
        6,
        "stale_ref",
    );
    assert_eq!(pc.run(&["scan"])["held"], 1);
    assert_eq!(pc.ids().len(), 2);
    pc.confirm(&once);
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
fn folder_hold_covers_future_files_but_not_nested_folders() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let path = "notes/one.md";
    let nested = "notes/sub/two.md";
    pc.create(path, "初稿");
    let base = pc.create(nested, "別の文書");
    let rule = ["replacement", "hold", "--folder", "notes"];
    pc.confirm(&rule);
    let later = "notes/later.txt";
    pc.create(later, "後から作成");
    // 別の文書の inode 再利用と混同しないよう、置換用の実体を先に揃える。
    let paths = [path, nested, later].map(|name| pc.root.join(name));
    for name in &paths {
        fs::write(name.with_extension("tmp"), "追記した内容").unwrap();
    }
    for name in paths {
        fs::rename(name.with_extension("tmp"), name).unwrap();
    }
    let scan = pc.run(&["scan"]);
    assert_eq!(scan["held"], 2);
    assert_eq!(scan["recorded"], 1);
    for held in [path, later] {
        assert_eq!(
            pc.cli(&["status", "--path", held], "", 1)["working_copy"]["reason"],
            "identity_unknown"
        );
    }
    let current = pc.run(&["status", "--path", nested]);
    let child = current["ref"].as_str().unwrap();
    assert_eq!(
        pc.run(&["show", child])["items"][0]["previous_refs"],
        json!([base])
    );
    fs::write(pc.root.join(nested), "上書き").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    pc.confirm(&["replacement", "auto", "--folder", "notes"]);
    assert_eq!(pc.run(&["replacement", "list"])["rules"], json!([]));
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.run(&["status"])["holds"].as_array().unwrap().len(), 2);
}

#[test]
fn replacing_an_image_in_a_subfolder_tracks_the_same_document_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::local(&dir);
    pc.local_init(&[], 0);
    let path = "notes/photo.gif";
    fs::create_dir(pc.root.join("notes")).unwrap();
    let mut image =
        *b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
    fs::write(pc.root.join(path), image).unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    let first = pc.ids().pop_first().unwrap();
    replace(&pc, path, image);
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.run(&["status", "--path", path])["ref"], first);
    image[13] = 0xff; // 1画素の GIF のパレットを変更する。
    replace(&pc, path, image);
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    let current = pc.run(&["status", "--path", path]);
    let child = current["ref"].as_str().unwrap();
    let shown = pc.run(&["show", child]);
    assert_eq!(shown["items"][0]["kind"], "image");
    assert_eq!(shown["items"][0]["previous_refs"], json!([first]));
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.ids().len(), 2);
}

#[cfg(target_os = "linux")]
#[test]
fn a_reused_inode_at_another_name_cannot_publish_either_file() {
    use std::os::unix::fs::MetadataExt;
    let fixture = super::support::Fixture::new();
    let pc = fixture.init();
    let first = pc.create(NOTE, "初稿");
    pc.run(&["sync"]);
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
