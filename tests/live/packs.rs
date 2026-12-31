//! 同じ物理オブジェクトに入ったバージョンも履歴・整理・配布停止は個別に扱う。
use super::support::Fixture;
use serde_json::json;
use std::{collections::BTreeSet, fs};

fn bodies(f: &Fixture) -> BTreeSet<String> {
    f.paths().into_iter().filter(|p| p != "head").collect()
}

#[test]
fn unchanged_packs_survive_edits_and_only_selected_versions_leave_the_current_tree() {
    let f = Fixture::new();
    let a = f.init();
    let single = a.create("単独.md", "単独保存");
    a.run(&["sync"]);
    let singles = bodies(&f);
    let stop = a.create("停止.md", "公開済み");
    let old = a.create("メモ.md", "元の本文");
    let current = a.append(&old, "追記");
    let keep = a.create("残す.md", "残す原本");
    assert_eq!(a.run(&["sync"])["sent"], 4);
    let first = bodies(&f);
    assert_eq!(first.len(), 2);
    let pack = first.difference(&singles).next().unwrap();
    let original = f.tip();
    let second = a.create("別紙.md", "次のパック");
    let third = a.create("予定.md", "変更なし");
    assert_eq!(a.run(&["sync"])["sent"], 2);
    let all = bodies(&f);
    assert!(first.is_subset(&all));
    assert_eq!(all.len(), 3);
    let stable = all.difference(&first).next().unwrap();
    let before = f.tip();
    assert_eq!(a.run(&["sync"])["sent"], 0);
    assert_eq!(f.tip(), before);

    let b = f.join("端末B");
    assert_eq!(a.ids(), b.ids());
    b.assert_text("メモ.md", &current, "元の本文\n追記");
    assert_eq!(
        b.run(&["show", &current])["items"][0]["previous_refs"],
        json!([old])
    );
    let one = b.root.with_file_name("一版.md");
    b.run(&["restore", &old, "--to", one.to_str().unwrap()]);
    assert_eq!(fs::read_to_string(one).unwrap(), "元の本文");
    a.run(&["sync"]);
    a.assert_peer(&current, &b, "received");
    let prune = ["vault", "prune", "--shared", "--text-days", "0"];
    assert_eq!(a.confirm(&prune)["pruned"], 1);
    let pruned = bodies(&f);
    assert!(!pruned.contains(pack));
    assert!(singles.is_subset(&pruned) && pruned.contains(stable));
    assert_eq!(pruned.len(), 3);
    let replacement = pruned.difference(&all).next().unwrap();

    b.run(&["sync", "pause"]);
    b.append(&stop, "オフラインの保存");
    a.confirm(&["vault", "purge", "--file", &stop]);
    let after = bodies(&f);
    assert_eq!(after.len(), 3);
    assert!(!after.contains(pack) && !after.contains(replacement));
    assert!(singles.is_subset(&after) && after.contains(stable));
    assert!(
        !f.git(&["cat-file", "blob", &format!("{original}:{pack}")])
            .is_empty()
    );
    assert_eq!(b.run(&["sync", "resume"])["sent"], 0);
    assert_eq!(
        b.run(&["status"])["quarantines"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        fs::read_to_string(b.root.join("停止.md")).unwrap(),
        "公開済み\nオフラインの保存"
    );
    assert_eq!(bodies(&f), after);
    let c = f.join("端末C");
    assert!(!c.root.join("停止.md").exists());
    c.fails(&["show", &old], "", 3, "history_pruned");
    c.assert_text("単独.md", &single, "単独保存");
    c.assert_text("メモ.md", &current, "元の本文\n追記");
    c.assert_text("残す.md", &keep, "残す原本");
    c.assert_text("別紙.md", &second, "次のパック");
    c.assert_text("予定.md", &third, "変更なし");
    let tip = f.tip();
    let out = a.root.with_file_name("クラウド復元");
    let restored = f.pc("未登録").detached(
        &[
            "restore",
            "--from",
            "cloud",
            "--key-file",
            f.key.to_str().unwrap(),
            "--git",
            f.remote.to_str().unwrap(),
            "--to",
            out.to_str().unwrap(),
            "--history",
        ],
        8,
    );
    assert_eq!(restored["omissions"]["history_pruned"], 1);
    assert_eq!(restored["items"].as_array().unwrap().len(), 5);
    assert_eq!(
        fs::read_to_string(out.join("メモ.md")).unwrap(),
        "元の本文\n追記"
    );
    assert!(!out.join("停止.md").exists());
    assert_eq!(tip, f.tip());
}

#[test]
fn automatic_replacements_share_a_pack_while_manual_review_stays_local() {
    let f = Fixture::new();
    let a = f.init();
    let names = ["a.md", "b.md", "hold.md"];
    let originals = names.map(|path| a.create(path, "初稿"));
    assert_eq!(a.run(&["sync"])["sent"], 3);
    let first = bodies(&f);
    assert_eq!(first.len(), 1);
    a.confirm(&["replacement", "hold", "--path", "hold.md"]);
    let paths = names.map(|name| a.root.join(name));
    for path in &paths {
        fs::write(path.with_extension("tmp"), "変更後").unwrap();
    }
    for path in paths {
        fs::rename(path.with_extension("tmp"), path).unwrap();
    }
    let report = a.run(&["sync"]);
    assert_eq!(report["sent"], 2);
    assert_eq!(report["unsent"]["identity_unknown"], 1);
    let published = bodies(&f);
    assert!(first.is_subset(&published));
    assert_eq!(published.len(), 2);
    let b = f.join("端末B");
    for i in 0..2 {
        let status = b.run(&["status", "--path", names[i]]);
        let child = status["ref"].as_str().unwrap();
        b.assert_text(names[i], child, "変更後");
        assert_eq!(
            b.run(&["show", child])["items"][0]["previous_refs"],
            json!([originals[i]])
        );
    }
    b.assert_text(names[2], &originals[2], "初稿");
    assert_eq!(b.ids().len(), 5);
    assert_eq!(a.run(&["sync"])["sent"], 0);
}

#[test]
fn mixed_pack_large_object_and_withheld_or_excluded_edits() {
    let f = Fixture::new();
    let a = f.init();
    a.confirm(&["vault", "scope", "--exclude", "対象外.md"]);
    let first = a.create("共有.md", "SYNTHETIC_PRIVATE_LABEL");
    let next = a.append(&first, "新版");
    fs::write(a.root.join("対象外.md"), "自分だけ").unwrap();
    fs::write(a.root.join("検知.md"), "TEST_WITHHOLD").unwrap();
    let large = vec![b'x'; 512 * 1024 + 1];
    fs::write(a.root.join("大.md"), &large).unwrap();
    a.run(&["scan"]);
    let report = a.run(&["sync"]);
    assert_eq!(report["sent"], 3);
    assert_eq!(bodies(&f).len(), 2);
    for name in bodies(&f) {
        assert_eq!(name.len(), 35);
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit() || b == b'/'));
    }
    let all = f.git(&["cat-file", "--batch-all-objects", "--batch"]);
    for needle in [
        "共有.md",
        &first,
        &next,
        "SYNTHETIC_PRIVATE_LABEL",
        "自分だけ",
        "TEST_WITHHOLD",
    ] {
        assert!(
            !all.windows(needle.len())
                .any(|window| window == needle.as_bytes())
        );
    }
    let b = f.join("端末B");
    assert!(!b.root.join("対象外.md").exists());
    assert!(!b.root.join("検知.md").exists());
    b.assert_text("共有.md", &next, "SYNTHETIC_PRIVATE_LABEL\n新版");
    assert_eq!(fs::read(b.root.join("大.md")).unwrap(), large);
    assert_eq!(b.ids().len(), 3);
}
