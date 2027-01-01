use super::support::{Fixture, Pc};
use std::fs;

fn write(pc: &Pc, path: &str, text: &str) {
    let file = pc.root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[test]
fn defaults_and_local_patterns_apply_before_initial_import() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    for path in [
        ".Git/config.md",
        "sub/.kakikake/internal.json",
        ".Spotlight-V100/index.txt",
        ".Trashes/old.txt",
        "nested/.cache/memo.txt",
        "._info.md",
        ".DS_Store",
        ".venv/x.md",
        "__MACOSX/note.md",
        "$RECYCLE.BIN/a.md",
        "System Volume Information/index.txt",
        "js/lib/Node_Modules/pkg/README.md",
        "__pycache__/memo.md",
        "~$memo.md",
        "sub/hidden/file.md",
        "report.generated.json",
        "work/other.generated.json",
        "work/tmp/1/a.md",
        "work/tmp/a.md",
        "only-root.txt",
    ] {
        write(&pc, path, "対象外");
    }
    write(
        &pc,
        ".kakikakeignore",
        "\u{feff}# 端末固有\r\n\r\nhidden/\r\n*.generated.json\r\n!keep.generated.json\r\nwork/tmp/**/a.md\r\n/only-root.txt\r\n",
    );
    // 無視対象しかない場合、--include-existing は不要。
    assert_eq!(pc.local_init(&[], 0)["recorded"], 0);
    let scope = pc.run(&["vault", "scope"]);
    assert_eq!(scope["ignore"]["rules"], 5);
    assert_eq!(scope["excluded"], serde_json::json!([]));
    write(&pc, ".gitignore", "*.md\n");
    for path in [
        "work/only-root.txt",
        "sub/keep.generated.json",
        "build/manual.md",
        "work/not-hidden/file.md",
        "target/readme.md",
        "other/node_modules-2/pkg.md",
    ] {
        write(&pc, path, "対象");
    }
    assert_eq!(pc.run(&["scan"])["recorded"], 6);
    assert_eq!(pc.ids().len(), 6);
    assert!(
        pc.run(&["search", "対象外"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn vscode_can_sync_when_each_device_enables_it() {
    const SETTINGS: &str = ".vscode/settings.json";
    const RULE: &str = "!/.vscode/\n";
    let f = Fixture::new();
    let a = f.init();
    write(&a, SETTINGS, r#"{"files.eol":"\n"}"#);
    write(&a, ".vscode/.hidden.json", "{}");
    write(&a, ".vscode/project.code-workspace", "{}");
    write(&a, "sub/.vscode/settings.json", "{}");
    assert_eq!(a.run(&["scan"])["recorded"], 0);
    write(&a, ".kakikakeignore", RULE);
    assert_eq!(a.run(&["scan"])["recorded"], 1);
    assert_eq!(a.run(&["sync"])["sent"], 1);

    let b = f.pc("事前に設定した端末");
    write(&b, ".kakikakeignore", RULE);
    b.register(&f, "join", &[], 0);
    assert_eq!(
        fs::read(a.root.join(SETTINGS)).unwrap(),
        fs::read(b.root.join(SETTINGS)).unwrap()
    );
    assert_eq!(b.ids(), a.ids());

    let c = f.join("あとから設定する端末");
    assert!(!c.root.join(SETTINGS).exists());
    assert!(!c.root.join(".kakikakeignore").exists());
    write(&c, ".kakikakeignore", RULE);
    assert_eq!(c.run(&["sync"])["applied"], 1);
    assert_eq!(c.ids(), a.ids());
}

#[test]
fn syncing_the_rules_file_is_a_per_device_choice() {
    const RULES: &str = ".kakikakeignore";
    const SETTINGS: &str = ".vscode/settings.json";
    const SHARED: &str = "!/.vscode/\n/private/\n";
    const UPDATED: &str = "!/.vscode/\n/private/\n/drafts/\n";

    let f = Fixture::new();
    let a = f.pc("共有元");
    write(&a, RULES, "!/.vscode/\n");
    write(&a, SETTINGS, "{}");
    write(&a, "private/old.md", "以前の同期対象");
    a.register(&f, "init", &["--sync-ignore", "--include-existing"], 0);
    assert_eq!(a.ids().len(), 3);
    write(&a, RULES, SHARED);
    assert_eq!(a.run(&["sync"])["sent"], 1);

    let b = f.pc("設定も受信する端末");
    b.register(&f, "join", &["--sync-ignore"], 0);
    assert_eq!(fs::read_to_string(b.root.join(RULES)).unwrap(), SHARED);
    assert!(b.root.join(SETTINGS).is_file());
    assert!(!b.root.join("private/old.md").exists());
    assert_eq!(b.ids().len(), 3);

    let c = f.join("設定は自分で管理する端末");
    assert!(!c.root.join(RULES).exists());
    assert_eq!(c.ids().len(), 1);
    assert_eq!(
        c.confirm(&["vault", "scope", "--sync-ignore"])["ignore"]["sync_file"],
        true
    );
    c.run(&["sync"]);
    assert_eq!(fs::read_to_string(c.root.join(RULES)).unwrap(), SHARED);
    assert_eq!(
        c.confirm(&["vault", "scope", "--sync-ignore=false"])["ignore"]["sync_file"],
        false
    );

    write(&a, RULES, UPDATED);
    assert_eq!(a.run(&["sync"])["sent"], 1);
    b.run(&["sync"]);
    assert_eq!(fs::read_to_string(b.root.join(RULES)).unwrap(), UPDATED);
    c.run(&["sync"]);
    assert_eq!(fs::read_to_string(c.root.join(RULES)).unwrap(), SHARED);
}

#[test]
fn later_ignore_does_not_delete_history_or_snapshot_ignored_edits() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    write(&pc, "notes/a.md", "初稿");
    write(&pc, "generated/report.md", "無視");
    write(&pc, ".kakikakeignore", "generated/\n");
    assert_eq!(
        pc.local_init(&["--include-existing", "--default", "notes/a.md"], 0)["recorded"],
        1
    );
    let first = pc.ids().pop_first().unwrap();
    write(&pc, ".kakikakeignore", "generated/\nnotes/\n");
    write(&pc, "notes/a.md", "無視中の変更");
    write(&pc, "notes/b.md", "無視中の新規メモ");
    let result = pc.run(&["scan"]);
    assert_eq!(result["recorded"], 0);
    assert_eq!(result["incomplete"], false);
    assert!(pc.run(&["status"])["holds"].as_array().unwrap().is_empty());
    assert_eq!(pc.run(&["show", &first])["items"][0]["text"], "初稿");
    assert_eq!(pc.ids().len(), 1);
    for args in [
        &["add", "追記"][..],
        &["add", "--to", &first, "追記"],
        &["add", "--new", "notes/new.md", "作成"],
        &["status", "--path", "notes/a.md"],
        &["vault", "scope", "--default", "notes/new.md", "--preview"],
    ] {
        assert_eq!(pc.cli(args, "", 2)["error"]["reason"], "ignored_path");
    }
    assert!(!pc.root.join("notes/new.md").exists());
    let dest = temp.path().join("エクスポート");
    let preview = pc.run(&[
        "vault",
        "export",
        "--to",
        dest.to_str().unwrap(),
        "--preview",
    ]);
    assert!(preview["omissions"]["unrecorded"].is_null());
    assert!(preview["omissions"]["working_copy_missing"].is_null());
    write(&pc, "notes/a.md", "再開後");
    write(&pc, ".kakikakeignore", "generated/\nnotes/b.md\n");
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    assert_eq!(pc.ids().len(), 2);
    assert!(
        pc.run(&["search", "--history", "無視中"])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn unreadable_or_invalid_rules_stop_registration_and_capture() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    let file = pc.root.join(".kakikakeignore");
    fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(
        pc.local_init(&[], 1)["error"]["reason"],
        "invalid_ignore_file"
    );
    fs::write(&file, "private/\n").unwrap();
    pc.local_init(&[], 0);
    let id = pc.create("memo.md", "前の記録");
    write(&pc, "private/a.md", "公開しない");
    let guard = super::support::hold_file(&file, false);
    assert_eq!(
        pc.cli(&["scan"], "", 1)["error"]["reason"],
        "invalid_ignore_file"
    );
    drop(guard);
    fs::write(&file, "[bad\n").unwrap();
    assert_eq!(pc.run(&["show", &id])["items"][0]["text"], "前の記録");
    assert_eq!(pc.ids(), [id.clone()].into());
    assert_eq!(
        pc.cli(&["scan"], "", 1)["error"]["reason"],
        "invalid_ignore_file"
    );
    fs::write(&file, "private/\n").unwrap();
    assert_eq!(pc.run(&["scan"])["recorded"], 0);
    assert_eq!(pc.ids(), [id].into());
}

#[test]
fn local_rules_block_upload_and_download_but_exclude_keeps_local_versions() {
    let f = Fixture::new();
    let a = f.init();
    let b = f.pc("別端末");
    let pending = a.create("pending.md", "未送信");
    write(&a, ".kakikakeignore", "pending.md\ncache/\n");
    write(&a, "cache/data.json", "{}");
    a.confirm(&["vault", "scope", "--exclude", "local"]);
    let local = a.create("local/memo.md", "手元だけ");
    let allowed = a.create("allowed.md", "同期する");
    let skipped = a.create("private/b.md", "他端末では対象外");
    a.run(&["sync"]);
    assert_eq!(
        a.ids(),
        [pending, local, allowed.clone(), skipped.clone()].into()
    );
    write(&b, ".kakikakeignore", "private/\n");
    b.register(&f, "join", &[], 0);
    assert_eq!(b.ids(), [allowed.clone()].into());
    assert!(!b.root.join("private/b.md").exists());
    assert_eq!(
        fs::read_to_string(b.root.join(".kakikakeignore")).unwrap(),
        "private/\n"
    );
    let more = b.create("more.md", "二つ目のメモ");
    let page = b.run(&["log", "--limit", "1"]);
    let cursor = page["next_cursor"].as_str().unwrap();
    fs::remove_file(b.root.join(".kakikakeignore")).unwrap();
    b.fails(
        &["log", "--limit", "1", "--cursor", cursor],
        "",
        2,
        "invalid_cursor",
    );
    b.run(&["sync"]);
    assert_eq!(b.ids(), [allowed, skipped, more].into());
    assert!(!b.root.join("pending.md").exists());
    assert!(!b.root.join("local").exists());
    assert!(!b.root.join("cache").exists());
}

#[test]
fn prunes_ignored_directories_before_reading_their_descendants() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    write(&pc, ".kakikakeignore", "build/\nignored.md\n");
    let outside = temp.path().join("external.md");
    fs::write(&outside, "対象外").unwrap();
    // 走査すれば複数リンクを検出して不完全になる。無視するディレクトリには入らない。
    for dir in ["node_modules", ".Trashes", "sub/build"] {
        fs::create_dir_all(pc.root.join(dir)).unwrap();
        fs::hard_link(&outside, pc.root.join(dir).join("linked.md")).unwrap();
    }
    fs::hard_link(&outside, pc.root.join("ignored.md")).unwrap();
    assert_eq!(pc.local_init(&[], 0)["recorded"], 0);
    write(&pc, "visible.md", "通常のメモ");
    assert_eq!(pc.run(&["scan"])["recorded"], 1);
    // 置換の直前に行う二度目の列挙でも同じ無視ルールを適用する。
    write(&pc, "save.tmp", "置換保存");
    fs::rename(pc.root.join("save.tmp"), pc.root.join("visible.md")).unwrap();
    let scan = pc.run(&["scan"]);
    assert_eq!(scan["recorded"], 1);
    assert_eq!(scan["held"], 0);
    assert_eq!(pc.ids().len(), 2);
    fs::remove_file(pc.root.join("ignored.md")).unwrap();
    fs::remove_file(pc.root.join(".kakikakeignore")).unwrap();
    assert_eq!(pc.cli(&["scan"], "", 8)["incomplete"], true);
}

#[test]
fn original_renamed_to_an_ignored_file_still_blocks_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&temp);
    write(&pc, ".kakikakeignore", "old.md\n");
    pc.local_init(&[], 0);
    let first = pc.create("note.md", "初稿");
    fs::rename(pc.root.join("note.md"), pc.root.join("old.md")).unwrap();
    write(&pc, "note.md", "別の原本");
    let scan = pc.run(&["scan"]);
    assert_eq!(scan["recorded"], 0);
    assert_eq!(scan["held"], 1);
    assert_eq!(pc.ids(), [first].into());
}
