use super::*;
use std::io::ErrorKind;

#[test]
fn only_safe_windows_relative_names_are_accepted() {
    assert_eq!(
        relative(r"資料\案内/.見本.md").unwrap(),
        "資料/案内/.見本.md"
    );
    for good in [".gitignore", ".kakikake.md", "COM10", "a..b", "数/ .資料"] {
        assert_eq!(relative(good).unwrap(), good);
    }
    for bad in [
        "",
        ".",
        "..",
        "../a",
        r"a\..\b",
        "a/./b",
        "/a",
        "a//b",
        "a/",
        r"\a",
        "C:a",
        r"C:\a",
        r"\\server\share\x",
        r"\\?\C:\a",
        r"\\.\NUL",
        "a:b",
        "a::$DATA",
        "a.",
        "a /b",
        "a\u{0}b",
        "\n",
        "a|b",
        "x?",
        "a*",
        "<x>",
        "a\"b",
        "nul.txt",
        "Aux",
        "COM1",
        "lpt².ext",
        "Con .txt",
        "PRN",
        "CONOUT$.txt",
        "conin$",
        ".git",
        ".GiT/HEAD",
        "a/.kakikake",
        "a/.KAKIKAKE/b",
        &"字".repeat(256),
        &"📝".repeat(128),
    ] {
        assert_eq!(
            relative(bad).err().map(|e| e.kind()),
            Some(ErrorKind::InvalidInput),
            "{bad:?}"
        );
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{fs, os::windows::fs::OpenOptionsExt, path::Path};

    struct Scratch(tempfile::TempDir);

    impl Scratch {
        fn new() -> Self {
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
            let base = if manifest.ends_with("target/eng-fs") {
                manifest.to_owned()
            } else {
                manifest.join("target/eng-fs")
            };
            fs::create_dir_all(&base).unwrap();
            Self(tempfile::tempdir_in(base.canonicalize().unwrap()).unwrap())
        }
    }

    // シンボリックリンク作成特権に依存せず一時領域内に NTFS ジャンクションを作る。
    fn junction(target: &Path, link: &Path) {
        use std::{os::windows::io::AsRawHandle, ptr::null_mut};
        use windows_sys::Win32::{
            Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT},
            System::IO::DeviceIoControl,
        };
        const FSCTL_SET_REPARSE_POINT: u32 = 0x900a4;
        const MOUNT_POINT: u32 = 0xa0000003;
        let target = target.to_str().unwrap().strip_prefix(r"\\?\").unwrap();
        let name: Vec<_> = format!(r"\??\{target}").encode_utf16().collect();
        let bytes = u16::try_from(name.len() * 2).unwrap();
        // REPARSE_DATA_BUFFER のヘッダー、名前2組のオフセットとバイト数、代替名と空の表示名。
        let mut data = vec![
            MOUNT_POINT as u16,
            (MOUNT_POINT >> 16) as u16,
            bytes + 12,
            0,
            0,
            bytes,
            bytes + 2,
            0,
        ];
        data.extend(name);
        data.extend([0, 0]);
        fs::create_dir(link).unwrap();
        let dir = fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(link)
            .unwrap();
        let mut returned = 0;
        // SAFETY: 同期ハンドル、入力バイト数、出力なし。ハンドルとバッファは呼び出し中有効。
        let ok = unsafe {
            DeviceIoControl(
                dir.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                data.as_ptr().cast(),
                size_of_val(data.as_slice()) as u32,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        assert_eq!(
            link.canonicalize().unwrap(),
            Path::new(&format!(r"\\?\{target}"))
        );
    }

    fn error<T>(result: io::Result<T>) -> ErrorKind {
        result.err().expect("処理を止める入力").kind()
    }

    #[test]
    fn publishing_an_empty_stage_keeps_its_identity_and_never_replaces_a_file() {
        let scratch = Scratch::new();
        let base = root(scratch.0.path()).unwrap();
        let staged = "作業/.kakikake-fresh.tmp";
        let dest = base.join("作業/資料.md");
        let mut guard = create(&base, staged).unwrap();
        let original = guard.snapshot().unwrap();
        guard.publish_new("資料.md").unwrap();
        assert_eq!(guard.snapshot().unwrap().identity, original.identity);
        guard.write_checked(b"", b"original", false).unwrap();
        drop(guard);
        assert!(!base.join(staged).exists());
        let mut other = create(&base, staged).unwrap();
        assert!(other.publish_new("資料.md").is_err());
        other.discard_stage();
        drop(other);
        assert!(!base.join(staged).exists());
        assert_eq!(fs::read(dest).unwrap(), b"original");
    }

    #[test]
    fn same_name_after_removal_is_a_new_file_even_if_the_creation_time_is_restored() {
        let scratch = Scratch::new();
        let base = root(scratch.0.path()).unwrap();
        let path = base.join("再作成.md");
        fs::write(&path, b"old").unwrap();
        let previous = read(&base, "再作成.md").unwrap().identity;
        fs::remove_file(path).unwrap();
        let mut guard = create(&base, ".kakikake-new.tmp").unwrap();
        let stage = guard.snapshot().unwrap().identity;
        guard.publish_new("再作成.md").unwrap();
        let final_id = guard.snapshot().unwrap().identity;
        assert_ne!(previous, final_id);
        assert_eq!(
            stage.rsplit_once(':').unwrap().0,
            final_id.rsplit_once(':').unwrap().0
        );
        guard.write_checked(b"", b"new", false).unwrap();
    }

    #[test]
    fn guarded_edits_compare_the_whole_input_and_verify_the_result() {
        let scratch = Scratch::new();
        let base = root(scratch.0.path()).unwrap();
        assert!(base.is_absolute() && !base.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(error(open(&base, "sub/a.md")), ErrorKind::NotFound);
        let mut file = create(&base, "sub/原稿.md").unwrap();
        let original = file.snapshot().unwrap();
        assert!(original.bytes.is_empty());
        let first = b"\xef\xbb\xbfABC\r\n";
        file.write_checked(b"", first, true).unwrap();
        assert_eq!(file.snapshot().unwrap().bytes, first);
        assert_eq!(
            error(file.write_checked(b"\xef\xbb\xbfXYZ\r\n", b"xx", false)),
            ErrorKind::InvalidData
        );
        assert_eq!(
            error(file.write_checked(first, b"abc", true)),
            ErrorKind::InvalidInput
        );
        assert_eq!(file.snapshot().unwrap().bytes, first);
        file.write_checked(first, b"\xef\xbb\xbfABC\r\nD\n", true)
            .unwrap();
        file.flush().unwrap();
        drop(file);
        let mut file = open(&base, r"sub\原稿.md").unwrap();
        file.write_checked(b"\xef\xbb\xbfABC\r\nD\n", b"Z", false)
            .unwrap();
        drop(file);
        assert_eq!(
            error(create(&base, "sub/原稿.md")),
            ErrorKind::AlreadyExists
        );
        let saved = read(&base, "sub/原稿.md").unwrap();
        assert_eq!(saved.bytes, b"Z");
        assert_eq!(saved.identity, original.identity);
        fs::rename(base.join("sub/原稿.md"), base.join("移動.md")).unwrap();
        assert_eq!(read(&base, "移動.md").unwrap().identity, saved.identity);
        let mut fresh = create(&base, "sub/原稿.md").unwrap();
        assert_ne!(fresh.snapshot().unwrap().identity, saved.identity);
    }

    #[test]
    fn exclusive_file_and_ancestors_remain_pinned_until_drop() {
        let scratch = Scratch::new();
        let base = scratch.0.path().join("Vault");
        fs::create_dir(&base).unwrap();
        let file = create(&base, "one/two/a.md").unwrap();
        let path = base.join("one/two/a.md");
        assert!(fs::File::open(&path).is_err());
        assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
        assert!(fs::remove_file(&path).is_err());
        for p in [&path, &base.join("one/two"), &base.join("one"), &base] {
            assert!(fs::rename(p, p.with_file_name("moved")).is_err());
        }
        drop(file);
        fs::rename(base.join("one"), base.join("moved")).unwrap();
        let writer = fs::OpenOptions::new()
            .write(true)
            .share_mode(7)
            .open(base.join("moved/two/a.md"))
            .unwrap();
        assert!(read(&base, "moved/two/a.md").is_err());
        assert!(open(&base, "moved/two/a.md").is_err());
        drop(writer);
        assert!(read(&base, "moved/two/a.md").is_ok());
    }

    #[test]
    fn listing_covers_multiple_pages_and_retains_sibling_and_unicode_names() {
        let scratch = Scratch::new();
        let base = scratch.0.path();
        fs::create_dir_all(base.join("深い/枝")).unwrap();
        let mut names: Vec<_> = (0..400).map(|i| format!("深い/記録📝-{i:03}.md")).collect();
        names.extend(["深い/枝/続き.txt".to_string(), "対照.md".to_string()]);
        names.sort();
        for name in &names {
            fs::write(base.join(name), b"ok").unwrap();
        }
        let found = list(base).unwrap();
        assert!(!found.incomplete);
        assert_eq!(found.paths, names);
    }

    #[test]
    fn listing_omits_internal_names_and_rejects_linked_files() {
        let scratch = Scratch::new();
        let base = scratch.0.path();
        for dir in [".Git", "sub/.Kakikake", "sub/.notes"] {
            fs::create_dir_all(base.join(dir)).unwrap();
            fs::write(base.join(dir).join("a.md"), b"ok").unwrap();
        }
        fs::write(base.join(".gitignore"), b"ok").unwrap();
        let names = list(base).unwrap();
        assert_eq!(names.paths, [".gitignore", "sub/.notes/a.md"]);
        assert!(!names.incomplete);
        let path = base.join("a.md");
        fs::write(&path, b"secret").unwrap();
        fs::hard_link(&path, base.join("other.md")).unwrap();
        for alias in ["a.md", "other.md"] {
            assert_eq!(error(open(base, alias)), ErrorKind::PermissionDenied);
            assert_eq!(error(read(base, alias)), ErrorKind::PermissionDenied);
            assert_eq!(error(observe(base, alias)), ErrorKind::PermissionDenied);
        }
        let partial = list(base).unwrap();
        assert!(partial.incomplete);
        assert_eq!(partial.paths, names.paths);
        assert_eq!(fs::read(path).unwrap(), b"secret");
    }

    #[test]
    fn invalid_paths_do_not_create_parents_and_case_aliases_are_refused() {
        let scratch = Scratch::new();
        let base = scratch.0.path();
        for rel in [
            "new/../file",
            "new/CON",
            "new/a:other",
            "new/.git/HEAD",
            "new/./a",
        ] {
            assert_eq!(error(create(base, rel)), ErrorKind::InvalidInput);
        }
        assert!(!base.join("new").exists());
        fs::create_dir(base.join("Note")).unwrap();
        fs::write(base.join("Note/A.md"), b"one").unwrap();
        assert!(read(base, "note/A.md").is_err());
        assert!(open(base, "Note/a.md").is_err());
        assert!(create(base, "note/b.md").is_err());
        assert!(!base.join("Note/b.md").exists());
        assert!(read(base, "Note").is_err());
        assert_eq!(error(root(&base.join("missing"))), ErrorKind::NotFound);
        assert!(root(&base.join("Note/A.md")).is_err());
    }

    #[test]
    fn limit_applies_before_any_change_and_includes_the_boundary() {
        let scratch = Scratch::new();
        let base = scratch.0.path();
        let mut file = create(base, "exact.bin").unwrap();
        let large = vec![42; MAX_BYTES + 1];
        assert_eq!(
            error(file.write_checked(b"", &large, false)),
            ErrorKind::InvalidInput
        );
        assert!(file.snapshot().unwrap().bytes.is_empty());
        file.write_checked(b"", &large[..MAX_BYTES], false).unwrap();
        drop(file);
        assert_eq!(read(base, "exact.bin").unwrap().bytes.len(), MAX_BYTES);
        fs::OpenOptions::new()
            .write(true)
            .open(base.join("exact.bin"))
            .unwrap()
            .set_len(MAX_BYTES as u64 + 1)
            .unwrap();
        assert_eq!(error(read(base, "exact.bin")), ErrorKind::InvalidData);
        assert_eq!(error(open(base, "exact.bin")), ErrorKind::InvalidData);
    }

    #[test]
    fn reparse_points_are_not_followed_even_in_root_ancestors() {
        let scratch = Scratch::new();
        let base = scratch.0.path().join("vault");
        let other = scratch.0.path().join("other");
        fs::create_dir(&base).unwrap();
        fs::create_dir_all(other.join("sub")).unwrap();
        fs::write(other.join("sub/original"), b"unchanged").unwrap();
        fs::write(base.join("keep.md"), b"ok").unwrap();
        junction(&other, &base.join("link"));
        assert!(root_identity(&base.join("link")).is_err());
        assert!(root(&base.join("link/sub")).is_err());
        assert!(list(&base.join("link")).is_err());
        assert!(read(&base, "link/sub/original").is_err());
        assert!(observe(&base, "link/sub/original").is_err());
        assert!(observe(&base.join("link"), "sub/original").is_err());
        assert!(open(&base, "link/sub/original").is_err());
        assert!(create(&base, "link/sub/new/file").is_err());
        assert!(!other.join("sub/new").exists());
        assert_eq!(fs::read(other.join("sub/original")).unwrap(), b"unchanged");
        let entries = list(&base).unwrap();
        assert!(entries.incomplete);
        assert_eq!(entries.paths, ["keep.md"]);
    }

    #[test]
    fn root_identity_tracks_the_directory_not_the_name() {
        let scratch = Scratch::new();
        let original = scratch.0.path().join("vault");
        let moved = scratch.0.path().join("moved");
        fs::create_dir(&original).unwrap();
        let id = root_identity(&original).unwrap();
        fs::write(original.join("a.md"), b"one").unwrap();
        assert_eq!(root_identity(&original).unwrap(), id);
        fs::rename(&original, &moved).unwrap();
        assert_eq!(error(root_identity(&original)), ErrorKind::NotFound);
        assert_eq!(root_identity(&moved).unwrap(), id);
        fs::create_dir(&original).unwrap();
        assert_ne!(root_identity(&original).unwrap(), id);
    }

    #[test]
    fn creation_time_is_part_of_the_identity() {
        use std::os::windows::fs::FileTimesExt;
        let scratch = Scratch::new();
        let base = scratch.0.path();
        fs::write(base.join("one"), b"data").unwrap();
        let before = read(base, "one").unwrap();
        let file = fs::OpenOptions::new()
            .write(true)
            .open(base.join("one"))
            .unwrap();
        file.set_times(fs::FileTimes::new().set_created(std::time::SystemTime::UNIX_EPOCH))
            .unwrap();
        drop(file);
        assert_ne!(read(base, "one").unwrap().identity, before.identity);
    }

    #[test]
    fn a_guard_can_be_rechecked_against_the_root_before_writing() {
        let scratch = Scratch::new();
        let base = scratch.0.path();
        let registered = root_identity(base).unwrap();
        let mut guard = create(base, "nested/name.md").unwrap();
        assert_eq!(root_identity(base).unwrap(), registered);
        assert_eq!(list(base).unwrap().paths, ["nested/name.md"]);
        assert!(create(base, "nested/name.md").is_err());
        guard.write_checked(b"", b"zero", true).unwrap();
        assert_eq!(
            error(guard.write_checked(b"ZERO", b"ZERO more", true)),
            ErrorKind::InvalidData
        );
        assert_eq!(guard.snapshot().unwrap().bytes, b"zero");
        guard.write_checked(b"zero", b"", false).unwrap();
        drop(guard);
        assert!(read(base, "nested/name.md").unwrap().bytes.is_empty());
    }
}
