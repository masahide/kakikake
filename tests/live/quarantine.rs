//! 配布を停止した編集の選択・救出・解除を別の操作として確認する。
use super::support::{Fixture, Pc};
use std::fs;

fn quarantine(pc: &Pc, id: &str) -> bool {
    pc.run(&["status"])["quarantines"]
        .as_array()
        .unwrap()
        .iter()
        .any(|q| q["quarantine_id"] == id)
}

#[test]
fn later_saves_require_new_confirmation_and_only_new_material_is_reopened() {
    let f = Fixture::new();
    let a = f.init();
    let initial = a.create("一枚.md", "初版");
    a.run(&["sync"]);
    let b = f.join("試験B");
    b.append(&initial, "追記");
    let preview = a.run(&["vault", "purge", "--file", &initial, "--preview"]);
    assert_eq!(preview["may_require_updated_reader"], true);
    assert_eq!(preview["erasure"]["erased"], false);
    assert!(
        preview["erasure"]["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| reason == "device_erasure_unverified")
    );
    let id = a.confirm(&["vault", "purge", "--file", &initial])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    b.run(&["sync"]);
    let root = b.root.join("一枚.md");
    let old = b.root.with_file_name("救出1");
    let old = old.to_str().unwrap();
    let new = b.root.with_file_name("救出2");
    let dir = new.to_str().unwrap();
    let resolve = ["sync", "resolve", &id];
    b.confirm(&["sync", "resolve", &id, "--rescue", old]);
    let release = b.run(&["sync", "resolve", &id, "--release", old, "--preview"]);
    let discard = b.run(&["sync", "resolve", &id, "--discard", "--preview"]);
    let save = b.run(&["sync", "resolve", &id, "--rescue", dir, "--preview"]);
    fs::write(&root, "次の保存").unwrap();
    b.fails(
        &[
            "sync",
            "resolve",
            &id,
            "--discard",
            "--confirm",
            discard["confirmation_id"].as_str().unwrap(),
        ],
        "",
        5,
        "confirmation_required",
    );
    assert!(quarantine(&b, &id));
    b.run(&["scan"]);
    assert_eq!(b.run(&["sync"])["sent"], 0);
    for (action, preview) in [
        (vec!["--release", old], release),
        (vec!["--discard"], discard),
        (vec!["--rescue", dir], save),
    ] {
        b.fails(
            &[
                &resolve[..],
                &action,
                &["--confirm", preview["confirmation_id"].as_str().unwrap()],
            ]
            .concat(),
            "",
            5,
            "confirmation_required",
        );
    }
    assert!(!new.exists());
    assert!(quarantine(&b, &id));
    let saved = b.confirm(&["sync", "resolve", &id, "--rescue", dir]);
    assert_eq!(saved["rescued"], 2);
    for (i, text) in ["初版\n追記", "次の保存"].iter().enumerate() {
        assert_eq!(
            &fs::read_to_string(new.join(saved["items"][i]["output"].as_str().unwrap())).unwrap(),
            text
        );
    }
    assert_eq!(
        b.confirm(&["sync", "resolve", &id, "--release", dir])["resolved"],
        true
    );
    b.run(&["scan"]);
    assert!(!quarantine(&b, &id));
    let renamed = b.root.join("編集再開.md");
    fs::rename(&root, &renamed).unwrap();
    b.run(&["scan"]);
    assert!(!quarantine(&b, &id));
    let replacement = b.root.with_file_name("置換用");
    fs::write(&replacement, "別の追記").unwrap();
    fs::rename(&replacement, &renamed).unwrap();
    assert_eq!(b.run(&["sync"])["sent"], 0);
    assert!(quarantine(&b, &id));
    let latest = b.root.with_file_name("救出3");
    let data = b.confirm(&["sync", "resolve", &id, "--rescue", latest.to_str().unwrap()]);
    assert_eq!(data["rescued"], 1);
    assert_eq!(
        fs::read_to_string(latest.join(data["items"][0]["output"].as_str().unwrap())).unwrap(),
        "別の追記"
    );
    b.confirm(&["sync", "resolve", &id, "--discard"]);
    b.run(&["scan"]);
    assert!(!quarantine(&b, &id));
    fs::write(&renamed, "破棄後の追加").unwrap();
    assert_eq!(b.run(&["sync"])["sent"], 0);
    assert!(quarantine(&b, &id));
    assert!(f.join("試験C").ids().is_empty());
    assert_eq!(fs::read_to_string(renamed).unwrap(), "破棄後の追加");
}

#[test]
fn offline_edits_survive_a_stopped_distribution_and_are_rescued_but_not_resent() {
    let f = Fixture::new();
    let a = f.init();
    let first = a.create("朝.md", "初版");
    let other = a.create("昼.md", "二つ目");
    a.run(&["sync"]);
    let b = f.join("試験用B");
    b.run(&["sync", "pause"]);
    let edit = b.append(&first, "未送信");
    let q1 = a.confirm(&["vault", "purge", "--file", &first])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let q2 = a.confirm(&["vault", "purge", "--file", &other])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    fs::write(b.root.join("昼.md"), "未記録の保存").unwrap();
    assert_eq!(b.run(&["sync", "resume"])["sent"], 0);
    assert!(quarantine(&b, &q1) && quarantine(&b, &q2));
    assert_eq!(
        b.run(&["sync", "resolve", &q1, "--defer"])["resolved"],
        false
    );
    let preview = b.run(&["sync", "resolve", &q1, "--preview"]);
    assert!(!preview.to_string().contains("朝.md"));
    assert!(!preview.to_string().contains(&edit));
    let inside = b.root.join("救出");
    b.fails(
        &[
            "sync",
            "resolve",
            &q1,
            "--rescue",
            inside.to_str().unwrap(),
            "--preview",
        ],
        "",
        2,
        "invalid_argument",
    );
    for path in [b.home.join("救出"), f.remote.join("救出")] {
        b.fails(
            &[
                "sync",
                "resolve",
                &q1,
                "--rescue",
                path.to_str().unwrap(),
                "--preview",
            ],
            "",
            2,
            "invalid_argument",
        );
        assert!(!path.exists());
    }
    let dest = b.root.with_file_name("隔離した記録");
    let dir = dest.to_str().unwrap();
    let extract = ["sync", "resolve", &q1, "--rescue", dir];
    let ticket = b.run(&[&extract[..], &["--preview"]].concat());
    let token = ticket["confirmation_id"].as_str().unwrap();
    b.fails(
        &["sync", "resolve", &q1, "--discard", "--confirm", token],
        "",
        5,
        "confirmation_required",
    );
    b.fails(
        &["sync", "resolve", &q2, "--rescue", dir, "--confirm", token],
        "",
        5,
        "confirmation_required",
    );
    assert!(!dest.exists());
    let saved = b.confirm(&extract);
    assert_eq!(saved["resolved"], false);
    assert_eq!(saved["rescued"], 1);
    assert!(quarantine(&b, &q1));
    b.fails(
        &[&extract[..], &["--preview"]].concat(),
        "",
        6,
        "already_exists",
    );
    let copy = dest.join(saved["items"][0]["output"].as_str().unwrap());
    let bytes = fs::read(&copy).unwrap();
    assert_eq!(bytes, "初版\n未送信".as_bytes());
    let release = ["sync", "resolve", &q1, "--release", dir];
    let preview = b.run(&[&release[..], &["--preview"]].concat());
    assert_eq!(preview["requires_updated_reader"], true);
    let notice = dest.join(".Kakikake-出力未完了.txt");
    fs::write(&notice, "試験用の未完了表示").unwrap();
    b.fails(
        &[
            &release[..],
            &["--confirm", preview["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        1,
        "io_error",
    );
    assert!(quarantine(&b, &q1));
    fs::remove_file(&notice).unwrap();
    fs::write(&copy, "変更").unwrap();
    b.fails(
        &[
            &release[..],
            &["--confirm", preview["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        6,
        "stale_ref",
    );
    assert!(quarantine(&b, &q1));
    fs::write(&copy, bytes).unwrap();
    assert_eq!(b.confirm(&release)["resolved"], true);
    assert_eq!(b.run(&["status"])["management_format"], 2);
    assert!(!quarantine(&b, &q1) && quarantine(&b, &q2));
    assert_eq!(
        b.confirm(&["sync", "resolve", &q2, "--discard"])["erased"],
        false
    );
    assert!(!quarantine(&b, &q2));
    b.fails(
        &["sync", "resolve", &q2, "--discard", "--preview"],
        "",
        3,
        "ref_not_found",
    );
    assert_eq!(
        fs::read_to_string(b.root.join("昼.md")).unwrap(),
        "未記録の保存"
    );
    assert_eq!(
        fs::read_to_string(b.root.join("朝.md")).unwrap(),
        "初版\n未送信"
    );
    fs::rename(b.root.join("朝.md"), b.root.join("夜.md")).unwrap();
    assert_eq!(b.run(&["sync"])["sent"], 0);
    assert!(b.ids().is_empty());
    assert!(f.join("試験用C").ids().is_empty());
    assert_eq!(f.paths(), ["head"]);
}

#[test]
fn ordinary_outputs_and_explicit_rescue_exclude_withheld_content() {
    let f = Fixture::new();
    let a = f.init();
    let original = a.create("元.md", "以前");
    a.run(&["sync"]);
    let b = f.join("B");
    b.append(&original, "救出対象");
    fs::write(b.root.join("元.md"), "TEST_WITHHOLD").unwrap();
    let id = a.confirm(&["vault", "purge", "--file", &original])["file_id"]
        .as_str()
        .unwrap()
        .to_owned();
    b.run(&["sync"]);
    let out = b.root.with_file_name("通常の出力");
    let args = [
        "vault",
        "export",
        "--history",
        "--deleted",
        "--to",
        out.to_str().unwrap(),
    ];
    let plan = b.run(&[&args[..], &["--preview"]].concat());
    assert_eq!(plan["items"].as_array().unwrap().len(), 0);
    assert_eq!(plan["omissions"]["distribution_stopped"], 1);
    let dir = b.root.with_file_name("救出");
    let args = ["sync", "resolve", &id, "--rescue", dir.to_str().unwrap()];
    let plan = b.run(&[&args[..], &["--preview"]].concat());
    assert_eq!(plan["withheld"], 1);
    let data = b.cli(
        &[
            &args[..],
            &["--confirm", plan["confirmation_id"].as_str().unwrap()],
        ]
        .concat(),
        "",
        8,
    );
    for marker in ["元.md", "TEST_WITHHOLD", "救出対象"] {
        assert!(!plan.to_string().contains(marker));
        assert!(!data.to_string().contains(marker));
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    b.fails(
        &[
            "sync",
            "resolve",
            &id,
            "--release",
            dir.to_str().unwrap(),
            "--preview",
        ],
        "",
        4,
        "content_withheld",
    );
    assert!(quarantine(&b, &id));
    b.confirm(&["sync", "resolve", &id, "--discard"]);
    assert_eq!(
        fs::read_to_string(b.root.join("元.md")).unwrap(),
        "TEST_WITHHOLD"
    );
    assert_eq!(b.run(&["sync"])["sent"], 0);
}
