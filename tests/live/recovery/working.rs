use super::{Fixture, Pc, path};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

struct Output {
    dir: PathBuf,
    key: PathBuf,
    backup: bool,
    history: bool,
}

impl Output {
    fn new(tmp: &tempfile::TempDir, backup: bool) -> Self {
        Self {
            dir: tmp.path().join("取り出し先"),
            key: tmp.path().join("控え.kr"),
            backup,
            history: false,
        }
    }

    fn args(&self) -> Vec<&str> {
        let mut args = if self.backup {
            vec![
                "backup",
                "create",
                "--to",
                path(&self.dir),
                "--key-file",
                path(&self.key),
            ]
        } else {
            vec!["vault", "export", "--to", path(&self.dir)]
        };
        if self.history {
            args.push("--history");
        }
        args
    }

    fn preview(&self, pc: &Pc) -> Value {
        let mut args = self.args();
        args.push("--preview");
        let plan = pc.run(&args);
        assert!(!self.dir.exists() && !self.key.exists());
        plan
    }

    fn confirm(&self, pc: &Pc, plan: &Value, status: i32) -> Value {
        let mut args = self.args();
        args.extend(["--confirm", plan["confirmation_id"].as_str().unwrap()]);
        let result = pc.cli(&args, "", status);
        if status == 5 {
            assert_eq!(result["error"]["code"], "confirmation_required");
            assert!(!self.dir.exists() && !self.key.exists());
        }
        result
    }
}

fn check_gap(report: &Value) {
    assert_eq!(report["complete"], false);
    assert!(!report["omissions"].as_object().unwrap().is_empty());
    assert!(report["next_step"].as_str().unwrap().contains("scan"));
}

fn saved_after_preview(backup: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::local(&tmp);
    pc.local_init(&[], 0);
    let id = pc.create("作業.md", "初稿");
    let file = pc.root.join("作業.md");
    let time = fs::metadata(&file).unwrap().modified().unwrap();
    let out = Output::new(&tmp, backup);
    let mut plan = out.preview(&pc);
    assert_eq!(plan["complete"], true);
    for text in ["二稿", "三稿"] {
        fs::write(&file, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(time)
            .unwrap();
        out.confirm(&pc, &plan, 5);
        plan = out.preview(&pc);
        check_gap(&plan);
        assert_eq!(plan["omissions"]["unrecorded"], 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(pc.ids(), [id.clone()].into());
    }
    pc.run(&["scan"]);
    out.confirm(&pc, &plan, 5);
    let next = out.preview(&pc);
    assert_eq!(next["complete"], true);
    assert_ne!(next["items"][0]["ref"], id);
    assert_eq!(out.confirm(&pc, &next, 0)["complete"], true);
    let dir = if backup {
        let restored = tmp.path().join("復元");
        pc.detached(
            &[
                "restore",
                "--from",
                path(&out.dir),
                "--key-file",
                path(&out.key),
                "--to",
                path(&restored),
            ],
            0,
        );
        restored
    } else {
        out.dir
    };
    assert_eq!(fs::read_to_string(dir.join("作業.md")).unwrap(), "三稿");
}

#[test]
fn export_rechecks_unscanned_save_before_creation() {
    saved_after_preview(false);
}

#[test]
fn backup_rechecks_unscanned_save_before_creating_key() {
    saved_after_preview(true);
}

#[test]
fn changes_with_the_same_omission_count_invalidate_both_commands() {
    for backup in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        pc.create("記録.md", "残す");
        let out = Output::new(&tmp, backup);
        let original = pc.root.join("記録.md");
        let a = pc.root.join("追加.md");
        let b = pc.root.join("改名.md");
        let clean = out.preview(&pc);
        fs::write(&a, "新規").unwrap();
        out.confirm(&pc, &clean, 5);
        let added = out.preview(&pc);
        check_gap(&added);
        fs::rename(&a, &b).unwrap();
        out.confirm(&pc, &added, 5);
        let renamed = out.preview(&pc);
        assert_eq!(added["omissions"], renamed["omissions"]);
        fs::rename(&b, tmp.path().join("退避")).unwrap();
        out.confirm(&pc, &renamed, 5);
        let clean = out.preview(&pc);
        assert_eq!(clean["complete"], true);
        fs::rename(&original, tmp.path().join("元")).unwrap();
        out.confirm(&pc, &clean, 5);
        let missing = out.preview(&pc);
        check_gap(&missing);
        assert_eq!(missing["omissions"]["working_copy_missing"], 1);
        fs::write(&original, "残す").unwrap();
        out.confirm(&pc, &missing, 5);
        out.confirm(&pc, &clean, 5);
        check_gap(&out.preview(&pc));
    }
}

#[test]
fn locked_original_is_incomplete_and_unlocking_requires_another_preview() {
    for backup in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        pc.create("保存中.md", "既存");
        let out = Output::new(&tmp, backup);
        let clean = out.preview(&pc);
        let lock = super::super::support::hold_file(&pc.root.join("保存中.md"), false);
        out.confirm(&pc, &clean, 5);
        let held = out.preview(&pc);
        check_gap(&held);
        assert_eq!(held["omissions"]["working_copy_unreadable"], 1);
        drop(lock);
        out.confirm(&pc, &held, 5);
        let next = out.preview(&pc);
        assert_eq!(next["complete"], true);
        out.confirm(&pc, &next, 0);
    }
}

#[test]
fn partial_results_only_disclose_recorded_visible_versions() {
    for backup in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let pc = Pc::local(&tmp);
        pc.local_init(&[], 0);
        let visible = pc.create("通常.md", "保存済み");
        let mut out = Output::new(&tmp, backup);
        out.history = true;
        let hidden = "TEST_WITHHOLD_HELD";
        let unsaved = "TEST_WITHHOLD_NEW";
        let edited = "TEST_WITHHOLD_EDIT";
        fs::write(pc.root.join("保留.md"), hidden).unwrap();
        pc.run(&["scan"]);
        fs::write(pc.root.join("未登録.md"), unsaved).unwrap();
        fs::write(pc.root.join("通常.md"), edited).unwrap();
        let plan = out.preview(&pc);
        let done = out.confirm(&pc, &plan, 8);
        let mut reports = vec![plan, done];
        let dest = if backup {
            let restored = tmp.path().join("復元先");
            let other = tempfile::tempdir().unwrap();
            let fresh = Pc::local(&other);
            let verify = [
                "backup",
                "verify",
                "--from",
                path(&out.dir),
                "--key-file",
                path(&out.key),
            ];
            reports.push(fresh.detached(&verify, 8));
            let restore = [
                "restore",
                "--from",
                path(&out.dir),
                "--key-file",
                path(&out.key),
                "--to",
                path(&restored),
            ];
            reports.push(fresh.detached(&restore, 8));
            assert!(!fresh.home.exists());
            restored
        } else {
            out.dir
        };
        let index = fs::read_to_string(dest.join(".history/index.json")).unwrap();
        for response in reports {
            check_gap(&response);
            assert_eq!(response["omissions"]["content_withheld"], 1);
            assert_eq!(response["omissions"]["unrecorded"], 2);
            assert_eq!(response["items"].as_array().unwrap().len(), 1);
            assert_eq!(response["items"][0]["ref"], visible);
            let text = response.to_string();
            for marker in ["保留.md", "未登録.md", hidden, unsaved, edited] {
                let digest = format!("{:x}", Sha256::digest(marker.as_bytes()));
                assert!(!text.contains(marker) && !index.contains(marker));
                assert!(!text.contains(&digest) && !index.contains(&digest));
            }
        }
        assert_eq!(
            fs::read_to_string(dest.join("通常.md")).unwrap(),
            "保存済み"
        );
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
        assert_eq!(
            fs::read_to_string(pc.root.join("未登録.md")).unwrap(),
            unsaved
        );
        assert_eq!(fs::read_to_string(pc.root.join("通常.md")).unwrap(), edited);
    }
}

#[test]
fn working_check_keeps_quarantine_out_of_both_outputs() {
    let f = Fixture::new();
    let a = f.init();
    let name = "隔離中.md";
    let original = a.create(name, "配布前");
    a.run(&["sync"]);
    let b = f.join("参加側");
    let pending = b.append(&original, "手元の保存");
    a.confirm(&["vault", "purge", "--file", &original]);
    b.run(&["sync"]);
    let text = "配布前\n手元の保存";
    let hash = format!("{:x}", Sha256::digest(text.as_bytes()));
    assert_eq!(
        b.run(&["status"])["quarantines"].as_array().unwrap().len(),
        1
    );
    for backup in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut out = Output::new(&temp, backup);
        out.history = true;
        let plan = out.preview(&b);
        let result = out.confirm(&b, &plan, 8);
        for report in [plan, result] {
            assert_eq!(report["complete"], false);
            assert_eq!(report["omissions"]["distribution_stopped"], 1);
            assert!(report["items"].as_array().unwrap().is_empty());
            for marker in [name, &original, &pending, "手元の保存", &hash] {
                assert!(!report.to_string().contains(marker));
            }
        }
        assert!(!out.dir.join(name).exists());
    }
    assert_eq!(fs::read_to_string(b.root.join(name)).unwrap(), text);
}
