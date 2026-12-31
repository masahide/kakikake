use super::super::list;
use super::*;
use std::{fs, os::unix::fs::symlink};
use tempfile::tempdir;

#[test]
fn truncation_with_restored_mtime_is_rechecked_without_holding_the_lock() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let path = dir.join("saving.md");
    fs::write(&path, b"old").unwrap();
    let mut writer = File::create(&path).unwrap();
    writer.set_modified(UNIX_EPOCH).unwrap();
    let observed = observe_with_wait(
        &dir,
        "saving.md",
        |_| false,
        |wait| {
            assert_eq!(wait, EMPTY_QUIET_TIME);
            writer.try_lock().unwrap();
            writer.write_all(b"finished").unwrap();
            writer.unlock().unwrap();
        },
    );
    assert_eq!(observed.err().unwrap().kind(), io::ErrorKind::InvalidData);
    assert_eq!(observe(&dir, "saving.md").unwrap().bytes, b"finished");
}

#[test]
fn a_truncated_note_is_rechecked_after_a_slow_save_but_can_stay_empty() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let path = dir.join("saving.md");
    fs::write(&path, b"original").unwrap();
    let original = read(&dir, "saving.md").unwrap();
    for finish_write in [true, false] {
        let mut writer = File::create(&path).unwrap();
        let mut waited = false;
        let observed = observe_with_wait(
            &dir,
            "saving.md",
            |id| id == original.identity,
            |wait| {
                waited = true;
                // 通常の通知待ちを超えてから本文が届く場合も確定を急がない。
                if finish_write && wait >= Duration::from_millis(115) {
                    writer.write_all(b"finished").unwrap();
                }
            },
        );
        assert!(waited);
        if finish_write {
            assert_eq!(observed.err().unwrap().kind(), io::ErrorKind::InvalidData);
        } else {
            assert!(observed.unwrap().bytes.is_empty());
        }
    }
}

#[test]
fn links_and_special_entries_do_not_cross_the_working_directory() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let notes = base.join("notes");
    let other = base.join("other");
    fs::create_dir(&notes).unwrap();
    fs::create_dir(&other).unwrap();
    let file = other.join("outside.md");
    fs::write(&file, "outside").unwrap();
    symlink(&file, notes.join("alias.md")).unwrap();
    symlink(&other, notes.join("alias")).unwrap();
    fs::hard_link(&file, notes.join("hard.md")).unwrap();
    fs::write(notes.join("ok.md"), "inside").unwrap();
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        notes.join("pipe.md"),
        Mode::RUSR | Mode::WUSR,
    )
    .unwrap();
    let result = list(&notes).unwrap();
    assert!(result.incomplete);
    assert_eq!(result.paths, ["ok.md"]);
    for name in ["alias.md", "alias/outside.md", "hard.md", "pipe.md"] {
        assert!(read(&notes, name).is_err());
        assert!(open(&notes, name).is_err());
        assert!(create(&notes, name).is_err());
    }
    assert!(create(&notes, "alias/extra.md").is_err());
    assert!(!other.join("extra.md").exists());
    assert_eq!(fs::read(file).unwrap(), b"outside");
    assert!(root(&notes.join("alias")).is_err());
}

#[test]
fn writing_stops_after_parent_or_file_is_replaced() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    for parent in [true, false] {
        let dir = base.join(if parent { "parent" } else { "leaf" });
        fs::create_dir(&dir).unwrap();
        let path = dir.join("source.md");
        fs::write(&path, b"old").unwrap();
        let mut held = open(&dir, "source.md").unwrap();
        assert!(read(&dir, "source.md").is_err());
        if parent {
            fs::rename(&dir, base.join("away")).unwrap();
            fs::create_dir(&dir).unwrap();
        } else {
            fs::rename(&path, dir.join("moved.md")).unwrap();
        }
        fs::write(&path, b"new").unwrap();
        assert!(held.write_checked(b"old", b"old-more", true).is_err());
        assert_eq!(fs::read(path).unwrap(), b"new");
        assert_eq!(
            fs::read(if parent {
                base.join("away/source.md")
            } else {
                dir.join("moved.md")
            })
            .unwrap(),
            b"old"
        );
    }
}

#[test]
fn changed_original_and_existing_output_are_never_overwritten() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut new = create(&base, "dir/.kakikake-x.tmp").unwrap();
    fs::write(base.join("dir/old.md"), b"old").unwrap();
    assert!(new.publish_new("old.md").is_err());
    assert_eq!(fs::read(base.join("dir/old.md")).unwrap(), b"old");
    new.publish_new("new.md").unwrap();
    new.write_checked(b"", b"one", false).unwrap();
    fs::write(base.join("dir/new.md"), b"two").unwrap();
    assert!(new.write_checked(b"one", b"one-plus", true).is_err());
    assert_eq!(fs::read(base.join("dir/new.md")).unwrap(), b"two");
    let scratch = base.join("empty");
    let target = base.join("existing");
    fs::create_dir(&scratch).unwrap();
    fs::create_dir(&target).unwrap();
    let previous = root_identity(&target).unwrap();
    assert!(publish_directory(&scratch, &root_identity(&scratch).unwrap(), "existing").is_err());
    assert_eq!(previous, root_identity(&target).unwrap());
}
