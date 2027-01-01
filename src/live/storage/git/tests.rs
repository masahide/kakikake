use super::*;
use std::fs;
use tempfile::TempDir;

const BODY: &str = "0a/00112233445566778899aabbccddeeff";
const SECOND: &str = "0a/ffeeddccbbaa99887766554433221100";
const OTHER: &str = "e2/00112233445566778899aabbccddeeff";
const TRIAL_A: &str = "00112233445566778899aabbccddeeff";
const TRIAL_B: &str = "ffeeddccbbaa99887766554433221100";

struct Fixture {
    tmp: TempDir,
    server: Repo,
    remote: String,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("kakikake Git 試験 ")
            .tempdir()
            .unwrap();
        let remote = tmp.path().join("remote.git");
        let server = Repo::fixture(&remote).unwrap();
        Self {
            tmp,
            server,
            remote: remote.to_str().unwrap().to_owned(),
        }
    }

    fn peer(&self, label: &str) -> Git {
        Git::open(&self.tmp.path().join(label), &self.remote).unwrap()
    }

    fn trial_remote(&self, id: &str) -> Remote {
        let url = format!("https://github.com/example/test.git#trial-{id}");
        Remote::parse(&url)
            .unwrap()
            .on_local_bare(&self.remote)
            .unwrap()
    }

    fn trial(&self, label: &str, id: &str) -> Git {
        Git::connect(&self.tmp.path().join(label), self.trial_remote(id)).unwrap()
    }

    fn server_git(&self, args: &[&str]) -> Vec<u8> {
        self.server.git(args, &[], 8192).unwrap()
    }
}

#[test]
#[cfg(windows)]
fn long_paths_are_enabled_only_for_the_git_process() {
    let f = Fixture::new();
    assert_eq!(
        f.server_git(&["config", "--bool", "--get", "core.longpaths"]),
        b"true\n"
    );
    assert!(
        f.server
            .optional(&["config", "--local", "--get", "core.longpaths"], 1)
            .unwrap()
            .is_none()
    );
}

#[test]
fn trial_selector_is_strict_and_not_part_of_the_transport_url() {
    for prefix in [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ] {
        for tail in ["OWNER/my_vault", "OWNER/my_vault.git"] {
            let address = format!("{prefix}{tail}");
            let selected = Remote::parse(&format!("{address}#trial-{TRIAL_A}")).unwrap();
            assert_eq!(selected.url, format!("{prefix}OWNER/my_vault.git"));
            assert_eq!(
                selected.branch(),
                format!("refs/heads/kakikake-trial-{TRIAL_A}")
            );
            assert_eq!(Remote::parse(&address).unwrap().branch(), BRANCH);
            for suffix in [
                "#".to_owned(),
                "#main".to_owned(),
                "#trial-".to_owned(),
                format!("#trial-{}", &TRIAL_A[1..]),
                format!("#trial-{TRIAL_A}0"),
                format!("#trial-{}", TRIAL_A.to_uppercase()),
                format!("#trial-{}g", &TRIAL_A[1..]),
                format!("#trial-{}０", &TRIAL_A[3..]),
                format!("#trial-{TRIAL_A}#trial-{TRIAL_B}"),
                format!("#trial-{TRIAL_A}.git"),
                format!("#trial-{TRIAL_A}/next"),
                format!("#trial-{TRIAL_A}:refs/heads/main"),
                format!("#trial-{TRIAL_A}?other"),
                format!("#trial-{TRIAL_A}\n"),
                format!("#trial-{TRIAL_A} "),
                format!("?flag#trial-{TRIAL_A}"),
                format!("%23trial-{TRIAL_A}"),
                format!("#refs/heads/kakikake-trial-{TRIAL_A}"),
            ] {
                assert_eq!(validate(&format!("{address}{suffix}")), Err(Fault::Invalid));
            }
        }
    }
}

#[test]
fn local_hash_is_always_part_of_the_directory_name() {
    let temp = TempDir::new().unwrap();
    for tail in ["#data".to_owned(), format!("#trial-{TRIAL_A}")] {
        let path = temp.path().join(format!("local.git{tail}"));
        let bare = Repo::fixture(&path).unwrap();
        let mut git = Git::open(
            &temp.path().join(format!("peer{tail}")),
            path.to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(git.repo.remote.branch(), BRANCH);
        assert!(git.head().unwrap().is_none());
        let id = git.publish(None, b"local", &Objects::new()).unwrap();
        assert_eq!(
            bare.git(
                &["for-each-ref", "--format=%(objectname) %(refname)"],
                &[],
                1024
            )
            .unwrap(),
            format!("{id} {BRANCH}\n").as_bytes()
        );
    }
    assert!(!temp.path().join("local.git").exists());
}

#[test]
fn trial_branches_separate_objects_pins_and_refetches_in_one_bare() {
    let f = Fixture::new();
    let mut original = f.peer("shared");
    assert!(original.head().unwrap().is_none());
    let old_objects = Objects::from([(BODY.into(), original.put(BODY, b"original").unwrap())]);
    let old = original.publish(None, b"default", &old_objects).unwrap();
    let branch_a = format!("refs/heads/kakikake-trial-{TRIAL_A}");
    let branch_b = format!("refs/heads/kakikake-trial-{TRIAL_B}");
    let similar = format!("{branch_a}-extra");
    for name in ["refs/heads/main", "refs/tags/keep", &similar] {
        f.server_git(&["update-ref", name, &old]);
    }
    let mut a = f.trial("shared", TRIAL_A);
    let mut b = f.trial("shared", TRIAL_B);
    for peer in [&mut a, &mut b] {
        assert!(peer.pinned.is_none());
        assert!(peer.repo.ls_remote().unwrap().is_none());
        assert!(peer.head().unwrap().is_none());
        assert!(peer.repo.git(&["cat-file", "-e", &old], &[], 64).is_err());
        assert_eq!(
            peer.publish(None, b"reuse", &old_objects),
            Err(Fault::Corrupt)
        );
    }
    let objects_a = Objects::from([(BODY.into(), a.put(BODY, b"trial a").unwrap())]);
    let first = a.publish(None, b"a1", &objects_a).unwrap();
    assert!(b.repo.git(&["cat-file", "-e", &first], &[], 64).is_err());
    let objects_b = Objects::from([(BODY.into(), b.put(BODY, b"trial b").unwrap())]);
    let other = b.publish(None, b"b1", &objects_b).unwrap();
    f.server_git(&["pack-refs", "--all"]);
    let mut second = f.trial("fresh", TRIAL_A);
    assert_eq!(
        second.repo.ls_remote().unwrap().unwrap(),
        format!("{first}\t{branch_a}\n").as_bytes()
    );
    let head = second.head().unwrap().unwrap();
    assert_eq!(head.data, b"a1");
    assert_eq!(second.parent(), None);
    for unrelated in [&old, &other] {
        assert!(
            second
                .repo
                .git(&["cat-file", "-e", unrelated], &[], 64)
                .is_err()
        );
    }
    assert_eq!(second.read(BODY, &objects_a[BODY]), Err(Fault::Corrupt));
    second.verify(&first, &objects_a).unwrap();
    assert_eq!(second.read(BODY, &objects_a[BODY]).unwrap(), b"trial a");
    let next = second.publish(Some(&first), b"a2", &objects_a).unwrap();
    assert_eq!(a.head().unwrap().unwrap().revision, next);
    assert_eq!(a.parent(), Some(first.as_str()));
    a.verify(&next, &objects_a).unwrap();
    let mut reopened = f.trial("shared", TRIAL_A);
    assert_eq!(reopened.pinned.as_ref(), Some(&next));
    assert_eq!(reopened.head().unwrap().unwrap().data, b"a2");
    assert_eq!(f.trial("shared", TRIAL_B).pinned.as_ref(), Some(&other));
    assert_eq!(f.peer("shared").pinned.as_ref(), Some(&old));
    assert_eq!(b.read(BODY, &objects_b[BODY]).unwrap(), b"trial b");
    assert_eq!(
        original.read(BODY, &old_objects[BODY]).unwrap(),
        b"original"
    );
    let refs = f.server_git(&["for-each-ref", "--format=%(refname) %(objectname)"]);
    let actual: BTreeMap<_, _> = text(&refs)
        .unwrap()
        .lines()
        .map(|line| line.split_once(' ').unwrap())
        .collect();
    assert_eq!(
        actual,
        BTreeMap::from([
            (BRANCH, old.as_str()),
            ("refs/heads/main", &old),
            ("refs/tags/keep", &old),
            (similar.as_str(), &old),
            (branch_a.as_str(), &next),
            (branch_b.as_str(), &other),
        ])
    );
    for (branch, bytes) in [
        (BRANCH, "original"),
        (&branch_a, "trial a"),
        (&branch_b, "trial b"),
    ] {
        assert_eq!(
            f.server_git(&["cat-file", "blob", &format!("{branch}:{BODY}")]),
            bytes.as_bytes()
        );
    }
}

#[test]
fn trial_creation_update_and_deletion_require_the_observed_tip() {
    let f = Fixture::new();
    let mut left = f.trial("a", TRIAL_A);
    let mut right = f.trial("b", TRIAL_A);
    let mut same = f.trial("c", TRIAL_A);
    let empty = Objects::new();
    for git in [&mut left, &mut right, &mut same] {
        assert!(git.head().unwrap().is_none());
    }
    let first = left.publish(None, b"initial", &empty).unwrap();
    // 同じ秒に同一内容を送った場合の候補を、時計に依存せず再使用する。
    let creation = left.repo.snapshot(first.clone()).unwrap();
    assert_eq!(left.push_candidate(&creation), Err(Fault::Stale));
    assert_eq!(same.publish(None, b"initial", &empty), Err(Fault::Stale));
    assert_eq!(right.publish(None, b"competing", &empty), Err(Fault::Stale));
    assert_eq!(right.head().unwrap().unwrap().revision, first);
    assert_eq!(
        right.publish(Some(&first), b"unverified", &empty),
        Err(Fault::Stale)
    );
    right.verify(&first, &empty).unwrap();
    assert_eq!(right.publish(None, b"restart", &empty), Err(Fault::Stale));
    let next = left.publish(Some(&first), b"update", &empty).unwrap();
    let update = left.repo.snapshot(next.clone()).unwrap();
    assert_eq!(left.push_candidate(&update), Err(Fault::Stale));
    assert_eq!(
        right.publish(Some(&first), b"conflict", &empty),
        Err(Fault::Stale)
    );
    assert_eq!(right.head().unwrap().unwrap().revision, next);
    assert_eq!(right.parent(), Some(first.as_str()));
    right.verify(&next, &empty).unwrap();
    f.server_git(&["update-ref", BRANCH, &first]);
    f.server_git(&["update-ref", "-d", left.repo.remote.branch(), &next]);
    assert_eq!(
        right.publish(Some(&next), b"removed", &empty),
        Err(Fault::Stale)
    );
    let mut after = f.trial("b", TRIAL_A);
    assert_eq!(after.head().err(), Some(Fault::Missing));
    assert_eq!(after.publish(None, b"recreate", &empty), Err(Fault::Stale));
    assert!(after.tip().unwrap().is_none());
    assert_eq!(f.peer("b").tip().unwrap(), Some(first));
}

#[test]
fn trial_does_not_follow_an_alias() {
    let f = Fixture::new();
    let mut trial = f.trial("trial", TRIAL_A);
    assert!(trial.head().unwrap().is_none());
    let root = Path::new(&f.remote);
    fs::write(
        root.join(trial.repo.remote.branch()),
        "ref: refs/heads/main\n",
    )
    .unwrap();
    assert_eq!(
        trial.publish(None, b"alias", &Objects::new()),
        Err(Fault::Unavailable)
    );
    assert!(!root.join("refs/heads/main").exists());
}

#[test]
fn trial_does_not_reuse_a_different_or_unbound_cache() {
    let f = Fixture::new();
    let cache = f.tmp.path().join("trial");
    let mut other = f.trial("trial", TRIAL_B);
    assert!(other.head().unwrap().is_none());
    let first = other.publish(None, b"bound", &Objects::new()).unwrap();
    let (dir, _) = other.repo.remote.cache(&cache).unwrap();
    assert!(matches!(Git::open(&dir, &f.remote), Err(Fault::Invalid)));
    let marker = dir.join("kakikake-trial");
    let original = fs::read(&marker).unwrap();
    fs::write(&marker, vec![b'x'; original.len()]).unwrap();
    assert_eq!(other.head().err(), Some(Fault::Invalid));
    let reopen = || Git::connect(&cache, f.trial_remote(TRIAL_B));
    assert!(matches!(reopen(), Err(Fault::Invalid)));
    fs::remove_file(&marker).unwrap();
    assert!(matches!(reopen(), Err(Fault::Invalid)));
    fs::write(&marker, original).unwrap();
    let mut restored = reopen().unwrap();
    assert_eq!(restored.pinned.as_ref(), Some(&first));
    assert_eq!(restored.head().unwrap().unwrap().revision, first);
}

#[cfg(windows)]
#[test]
fn trial_cache_can_use_the_existing_management_path_limit() {
    use std::os::windows::ffi::OsStrExt;
    let f = Fixture::new();
    let base = f.tmp.path().join("長").join("cache.git");
    let n = 251usize.saturating_sub(base.as_os_str().encode_wide().count());
    let label = format!("長{}/cache.git", "長".repeat(n));
    let mut a = f.trial(&label, TRIAL_A);
    assert!(a.head().unwrap().is_none());
    let id = a.publish(None, b"long", &Objects::new()).unwrap();
    let mut b = f.trial("short", TRIAL_A);
    assert_eq!(b.head().unwrap().unwrap().revision, id);
    b.verify(&id, &Objects::new()).unwrap();
    let next = b.publish(Some(&id), b"longer", &Objects::new()).unwrap();
    assert_eq!(a.head().unwrap().unwrap().revision, next);
}

#[test]
fn accepts_only_github_urls_or_explicit_local_bare_paths() {
    for prefix in [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
        "https://ghe.example.test/",
        "git@ghe.example.test:",
        "ssh://git@ghe.example.test/",
    ] {
        for tail in ["OWNER/my_vault", "OWNER/my_vault.git"] {
            let remote = Remote::parse(&format!("{prefix}{tail}")).unwrap();
            assert_eq!(remote.url, format!("{prefix}OWNER/my_vault.git"));
        }
    }
    for bad in [
        "https://account:token@github.com/u/r",
        "https://github.com/u/r?token=value",
        "https://github.com/u/..",
        "https://github.com/u/repo/tree/main",
        "git@other..example:u/r",
        "https://github.com/u/r\n",
        "--mirror",
        "http://github.com/u/r",
        "file:///path",
        "ssh://github.com/u/r",
        "ssh://git@github.com/u/$HOME",
        "ext::git",
        ".git",
        "../bare",
        "git@github.com:org/repo;id",
        "https://github.com/@u/r",
        "https://github.com/u/%2e",
    ] {
        assert_eq!(validate(bad), Err(Fault::Invalid));
        assert_eq!(
            validate(&format!("{bad}#trial-{TRIAL_A}")),
            Err(Fault::Invalid)
        );
    }
    let f = Fixture::new();
    assert_eq!(validate(&f.remote), Ok(()));
    assert_eq!(
        validate(f.tmp.path().to_str().unwrap()),
        Err(Fault::Invalid)
    );
}

#[test]
fn two_peers_exchange_verified_ciphertext_and_reuse_blobs() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    let mut b = f.peer("b");
    assert!(a.head().unwrap().is_none());
    let mut objects = Objects::new();
    for (name, content) in [(BODY, b"\0a\n"), (SECOND, b"\r\nb"), (OTHER, b"\xFF\0c")] {
        objects.insert(name.to_owned(), a.put(name, content).unwrap());
    }
    let first = a.publish(None, b"catalog\x00", &objects).unwrap();
    let incoming = b.head().unwrap().unwrap();
    assert_eq!(incoming.revision, first);
    assert_eq!(incoming.data, b"catalog\x00");
    assert_eq!(b.parent(), None);
    assert_eq!(b.read(BODY, &objects[BODY]), Err(Fault::Corrupt));
    b.verify(&first, &objects).unwrap();
    assert_eq!(b.read(BODY, &objects[BODY]).unwrap(), b"\0a\n");
    assert_eq!(b.read(BODY, &objects[SECOND]), Err(Fault::Corrupt));
    assert_eq!(b.put(BODY, b"\0a\n").unwrap(), objects[BODY]);
    assert_eq!(b.put(BODY, b"changed"), Err(Fault::Corrupt));
    let second = b.publish(Some(&first), b"next", &objects).unwrap();
    assert_eq!(a.head().unwrap().unwrap().revision, second);
    assert_eq!(a.parent(), Some(first.as_str()));
    a.verify(&second, &objects).unwrap();
    assert_eq!(a.read(OTHER, &objects[OTHER]).unwrap(), b"\xFF\0c");
    let raw = f.server_git(&["cat-file", "commit", &second]);
    let commit = text(&raw).unwrap();
    assert_eq!(
        commit.matches("Kakikake <sync@kakikake.invalid>").count(),
        2
    );
    assert!(commit.ends_with("\n\nKakikake sync\n"));
    assert_eq!(
        f.server_git(&["for-each-ref", "--format=%(refname)"]),
        format!("{BRANCH}\n").as_bytes()
    );
}

#[test]
fn explicit_leases_cover_creation_concurrent_edits_and_deletion() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    let mut b = f.peer("b");
    let empty = Objects::new();
    assert_eq!(
        a.publish(None, b"no observation", &empty),
        Err(Fault::Stale)
    );
    assert!(a.head().unwrap().is_none());
    assert!(b.head().unwrap().is_none());
    let first = a.publish(None, b"first", &empty).unwrap();
    f.server_git(&["update-ref", "refs/heads/main", &first]);
    assert_eq!(b.publish(None, b"race", &empty), Err(Fault::Stale));
    assert_eq!(b.head().unwrap().unwrap().revision, first);
    b.verify(&first, &empty).unwrap();
    let next = a.publish(Some(&first), b"second", &empty).unwrap();
    assert_eq!(b.publish(Some(&first), b"other", &empty), Err(Fault::Stale));
    assert_eq!(b.head().unwrap().unwrap().revision, next);
    b.verify(&next, &empty).unwrap();
    f.server_git(&["update-ref", "-d", BRANCH, &next]);
    assert_eq!(
        b.publish(Some(&next), b"lost branch", &empty),
        Err(Fault::Stale)
    );
    let mut restarted = f.peer("b");
    assert_eq!(restarted.head().err(), Some(Fault::Missing));
    assert_eq!(
        restarted.publish(None, b"recreate", &empty),
        Err(Fault::Stale)
    );
    assert!(restarted.tip().unwrap().is_none());
    let main = single_oid(&f.server_git(&["rev-parse", "refs/heads/main"])).unwrap();
    assert_eq!(main, first);
}

#[test]
fn verification_is_exact_and_old_cache_entries_cannot_be_republished() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    let mut b = f.peer("b");
    assert!(a.head().unwrap().is_none());
    let id = a.put(BODY, b"frozen").unwrap();
    let first_map = Objects::from([(BODY.into(), id.clone())]);
    let empty = Objects::new();
    let first = a.publish(None, b"first", &first_map).unwrap();
    assert_eq!(b.head().unwrap().unwrap().revision, first);
    assert_eq!(b.verify(&first, &empty), Err(Fault::Corrupt));
    assert!(f.peer("b").pinned.is_none());
    assert_eq!(b.read(BODY, &id), Err(Fault::Corrupt));
    assert_eq!(
        b.publish(Some(&first), b"unverified", &empty),
        Err(Fault::Stale)
    );
    let head = b.head().unwrap().unwrap();
    b.verify(&head.revision, &first_map).unwrap();
    let second = b.publish(Some(&first), b"removed", &empty).unwrap();
    assert_eq!(b.read(BODY, &id), Err(Fault::Corrupt));
    assert_eq!(
        b.publish(Some(&second), b"replay", &first_map),
        Err(Fault::Corrupt)
    );
    assert_eq!(b.tip().unwrap(), Some(second));
    // 過去のコミットに残る暗号文は Git 側で消去済みとは扱えない。
    assert_eq!(f.server_git(&["cat-file", "blob", &id]), b"frozen");
}

#[test]
fn rejects_malformed_inputs_and_cumulative_oversize() {
    let f = Fixture::new();
    let mut git = f.peer("cache");
    assert!(git.head().unwrap().is_none());
    for name in [
        "head",
        "../config",
        "00/..",
        "00/00112233445566778899aabbccddeeff/child",
        "0a/00112233445566778899aabbccddeefF",
        "0f/00112233445566778899aabbccddee",
        "00/00112233445566778899aabbccddeeff\0",
    ] {
        assert_eq!(git.put(name, b"bad"), Err(Fault::Invalid));
    }
    assert_eq!(git.put(BODY, &[]), Err(Fault::Invalid));
    assert_eq!(git.put(BODY, &vec![0; MAX_BODY + 1]), Err(Fault::Quota));
    assert_eq!(
        git.publish(None, &vec![0; MAX_HEAD + 1], &Objects::new()),
        Err(Fault::Quota)
    );
    let fake = "a".repeat(40);
    git.staged.insert(BODY.into(), (fake.clone(), MAX_PUSH - 1));
    let objects = Objects::from([(BODY.into(), fake)]);
    assert_eq!(git.publish(None, b"x", &objects), Err(Fault::Quota));
    assert!(git.tip().unwrap().is_none());
}

#[test]
fn unexpected_tree_entries_and_multiple_parents_are_rejected_before_pinning() {
    let f = Fixture::new();
    let mut b = f.peer("cache");
    let blob = f.server.store_blob(b"data").unwrap();
    let empty = single_oid(&f.server_git(&["mktree"])).unwrap();
    for extra in [
        format!("100644 blob {blob}\textra"),
        format!("120000 blob {blob}\tlink"),
        format!("100755 blob {blob}\texecutable"),
        format!("040000 tree {empty}\tef"),
    ] {
        let input = format!("100644 blob {blob}\thead\n{extra}\n");
        let root = single_oid(&f.server.git(&["mktree"], input.as_bytes(), 64).unwrap()).unwrap();
        let commit = single_oid(&f.server_git(&["commit-tree", &root])).unwrap();
        f.server_git(&["update-ref", BRANCH, &commit]);
        assert_eq!(b.head().err(), Some(Fault::Corrupt));
        assert!(b.pinned.is_none());
    }
    let left = f
        .server
        .commit(None, b"left", &Objects::new())
        .unwrap()
        .revision;
    let right = f
        .server
        .commit(None, b"right", &Objects::new())
        .unwrap()
        .revision;
    let root = single_oid(&f.server_git(&["rev-parse", &format!("{left}^{{tree}}")])).unwrap();
    let merge =
        single_oid(&f.server_git(&["commit-tree", &root, "-p", &left, "-p", &right])).unwrap();
    f.server_git(&["update-ref", BRANCH, &merge]);
    assert_eq!(b.head().err(), Some(Fault::Corrupt));
    assert!(b.pinned.is_none());
}

#[test]
fn rejects_url_rewrites_and_never_adopts_a_working_tree() {
    let f = Fixture::new();
    assert!(matches!(
        Git::open(Path::new(&f.remote), &f.remote),
        Err(Fault::Invalid)
    ));
    let cache = f.tmp.path().join("cache");
    let mut active = f.peer("cache");
    let config = cache.join("config");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("[url \"file:///unexpected\"]\n\tinsteadOf = https://github.com/\n");
    fs::write(config, text).unwrap();
    assert_eq!(active.head().err(), Some(Fault::Invalid));
    assert!(matches!(Git::open(&cache, &f.remote), Err(Fault::Invalid)));
    let work = f.tmp.path().join("existing");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("sample"), b"keep").unwrap();
    assert!(matches!(Git::open(&work, &f.remote), Err(Fault::Invalid)));
    assert!(!work.join("objects").exists());
    assert_eq!(fs::read(work.join("sample")).unwrap(), b"keep");
}

#[test]
fn one_branch_update_carries_1026_binary_blobs_in_bounded_batches() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    let mut b = f.peer("b");
    assert!(a.head().unwrap().is_none());
    let blobs: Vec<_> = (0..1026)
        .map(|n: u32| {
            let name = format!("{:02x}/{n:032x}", n % 256);
            // fast-import が命令に使う文字列や NUL も暗号文の一部として扱う。
            let mut bytes = b"\xff\0\ndone\nreset refs/heads/main\n".to_vec();
            bytes.extend_from_slice(&n.to_be_bytes());
            (name, bytes)
        })
        .collect();
    assert_eq!(a.put_many(&blobs[..257]), Err(Fault::Quota));
    let mut objects = Objects::new();
    for chunk in blobs.chunks(256) {
        objects.extend(a.put_many(chunk).unwrap());
    }
    assert_eq!(objects.len(), 1026);
    let id = a.publish(None, b"catalog", &objects).unwrap();
    assert_eq!(b.head().unwrap().unwrap().revision, id);
    assert_eq!(b.read_many(&objects), Err(Fault::Quota));
    b.verify(&id, &objects).unwrap();
    for chunk in blobs.chunks(256) {
        let requested = chunk
            .iter()
            .map(|(name, _)| (name.clone(), objects[name].clone()))
            .collect();
        let actual = b.read_many(&requested).unwrap();
        assert_eq!(actual, chunk.iter().cloned().collect());
    }
    let mut swapped = Objects::new();
    for (name, _) in &blobs[..2] {
        swapped.insert(name.clone(), objects[&blobs[0].0].clone());
    }
    assert_eq!(b.read_many(&swapped), Err(Fault::Corrupt));
    assert_eq!(
        f.server_git(&["for-each-ref", "--format=%(refname)"]),
        format!("{BRANCH}\n").as_bytes()
    );
    assert_eq!(f.server_git(&["rev-list", "--count", BRANCH]), b"1\n");
}

#[test]
fn batch_retries_check_existing_bytes_and_stage_only_validated_new_items() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    assert!(a.head().unwrap().is_none());
    let old = (BODY.to_owned(), b"a".to_vec());
    let new = (OTHER.to_owned(), b"b".to_vec());
    let objects = a.put_many(std::slice::from_ref(&old)).unwrap();
    let first = a.publish(None, b"initial", &objects).unwrap();
    assert_eq!(a.put_many(&[new.clone(), new.clone()]), Err(Fault::Invalid));
    let changed = (BODY.to_owned(), b"changed".to_vec());
    assert_eq!(a.put_many(&[changed, new.clone()]), Err(Fault::Corrupt));
    assert!(a.staged.is_empty());
    let both = a.put_many(&[old, new]).unwrap();
    assert_eq!(both[BODY], objects[BODY]);
    assert_eq!(a.staged.len(), 1);
    a.publish(Some(&first), b"next", &both).unwrap();
    assert_eq!(a.read_many(&both).unwrap()[OTHER], b"b");
}

#[test]
fn branch_alias_and_unreachable_remote_do_not_mean_empty() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    let symbolic = Path::new(&f.remote).join(BRANCH);
    fs::write(symbolic, "ref: refs/heads/main\n").unwrap();
    assert_eq!(validate(&f.remote), Err(Fault::Invalid));
    assert_eq!(a.head().err(), Some(Fault::Unavailable));
    assert_eq!(a.publish(None, b"test", &Objects::new()), Err(Fault::Stale));
    assert!(!Path::new(&f.remote).join("refs/heads/main").exists());
}

#[test]
fn local_tip_checks_packed_refs_and_the_exact_branch_name() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    assert_eq!(a.tip().unwrap(), None);
    assert!(a.head().unwrap().is_none());
    let id = a.publish(None, b"catalog", &Objects::new()).unwrap();
    assert_eq!(a.tip().unwrap().as_ref(), Some(&id));
    f.server_git(&["pack-refs", "--all"]);
    assert!(!Path::new(&f.remote).join(BRANCH).exists());
    assert_eq!(f.peer("b").tip().unwrap().as_ref(), Some(&id));
    f.server_git(&["update-ref", "-d", BRANCH, &id]);
    f.server_git(&["update-ref", &format!("{BRANCH}/other"), &id]);
    assert!(a.tip().is_err());
    assert!(a.head().is_err());
}

#[test]
fn local_listing_with_a_warning_never_confirms_an_empty_remote() {
    let f = Fixture::new();
    let mut cmd = f.server.command();
    cmd.args([
        "--git-dir=.",
        "for-each-ref",
        "--format=%(refname)",
        "--",
        BRANCH,
    ]);
    fs::write(Path::new(&f.remote).join(BRANCH), "broken\n").unwrap();
    assert_eq!(
        process::run(
            &mut cmd,
            &[],
            1024,
            Some(process::Missing::EmptyListing),
            std::time::Duration::from_secs(10)
        ),
        Err(Fault::Unavailable)
    );
}

#[test]
fn local_hooks_are_disabled_and_no_other_refs_are_written() {
    let f = Fixture::new();
    let mut a = f.peer("a");
    for name in ["pre-push", "reference-transaction"] {
        let hooks = f.tmp.path().join("a/hooks");
        fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join(name);
        fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    assert!(a.head().unwrap().is_none());
    let id = a.publish(None, b"catalog", &Objects::new()).unwrap();
    assert_eq!(a.tip().unwrap(), Some(id));
    let refs = a
        .repo
        .git(&["for-each-ref", "--format=%(refname)"], &[], 1024)
        .unwrap();
    assert_eq!(refs, format!("{VERIFIED}\n").as_bytes());
}

#[test]
fn local_server_hooks_are_rejected_even_when_added_after_open() {
    let f = Fixture::new();
    let hooks = Path::new(&f.remote).join("hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("pre-receive.sample"), b"sample").unwrap();
    let mut a = f.peer("a");
    assert!(a.head().unwrap().is_none());
    fs::write(hooks.join("pre-receive"), b"active hook").unwrap();
    assert_eq!(validate(&f.remote), Err(Fault::Invalid));
    assert_eq!(
        a.publish(None, b"catalog", &Objects::new()),
        Err(Fault::Unavailable)
    );
    assert!(f.server_git(&["for-each-ref"]).is_empty());
}

#[test]
fn git_output_and_elapsed_time_are_bounded() {
    let f = Fixture::new();
    assert_eq!(
        f.server.git(&["rev-parse", "--git-dir"], &[], 0),
        Err(Fault::Quota)
    );
    let mut cmd = f.server.command();
    cmd.args(["--git-dir=.", "hash-object", "--stdin"]);
    let result = process::run(
        &mut cmd,
        &vec![0; 1024 * 1024],
        128,
        None,
        std::time::Duration::ZERO,
    );
    assert_eq!(result, Err(Fault::Unavailable));
}

#[test]
fn https_uses_only_selected_noninteractive_helper_without_global_config() {
    use std::ffi::OsStr;
    // 実行せずに引数と環境の指定だけ確認する。認証ヘルパーにも接続先にも触れない。
    let mut f = Fixture::new();
    f.server.remote = Remote::parse("https://github.com/example/vault.git").unwrap();
    let command = f.server.command();
    assert!(Path::new(command.get_program()).is_absolute());
    let args: Vec<_> = command.get_args().collect();
    let (pairs, remaining) = args.as_chunks::<2>();
    assert!(remaining.is_empty());
    let options: Vec<_> = pairs
        .iter()
        .map(|arg| {
            assert_eq!(arg[0], "-c");
            arg[1].to_str().unwrap()
        })
        .collect();
    assert!(options.contains(&"core.hooksPath=/dev/null"));
    assert!(options.contains(&"http.followRedirects=false"));
    let helpers: Vec<_> = options
        .iter()
        .filter_map(|s| s.strip_prefix("credential.helper="))
        .collect();
    let expected = if std::env::var_os("KAKIKAKE_GIT_AUTH").is_some_and(|v| v == "gh") {
        "!gh auth git-credential"
    } else {
        "manager"
    };
    assert_eq!(helpers, ["", expected]);
    let requested = |key: &str| {
        command
            .get_envs()
            .find(|(k, _)| *k == OsStr::new(key))
            .and_then(|(_, v)| v)
    };
    for (name, value) in [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        (
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        ),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ALLOW_PROTOCOL", "https"),
        ("GCM_INTERACTIVE", "never"),
        ("GCM_GUI_PROMPT", "false"),
        ("GCM_MODAL_PROMPT", "false"),
    ] {
        assert!(requested(name) == Some(OsStr::new(value)));
    }
    for name in [
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_TRACE",
        "GIT_TRACE_CURL",
        "GCM_TRACE",
        "GCM_TRACE_SECRETS",
        "GIT_ASKPASS",
        "SSH_AUTH_SOCK",
        "GITHUB_TOKEN",
        "GH_TOKEN",
    ] {
        assert!(requested(name).is_none());
    }
    f.server.remote = Remote::parse("https://ghe.example.test/example/vault.git").unwrap();
    let enterprise = f.server.command();
    assert!(
        enterprise
            .get_envs()
            .any(|(k, v)| k == "GH_HOST" && v == Some(OsStr::new("ghe.example.test")))
    );
    assert!(
        enterprise
            .get_args()
            .any(|arg| arg == "credential.helper=!gh auth git-credential")
    );
    assert!(
        !enterprise
            .get_args()
            .any(|arg| arg == "credential.helper=manager")
    );
    assert!(
        !enterprise
            .get_envs()
            .any(|(k, _)| k == "GH_ENTERPRISE_TOKEN" || k == "GITHUB_ENTERPRISE_TOKEN")
    );
    f.server.remote = Remote::parse("git@ghe.example.test:example/vault.git").unwrap();
    let ssh = f.server.command();
    assert!(!ssh.get_args().any(|arg| arg == "credential.helper=manager"));
    let line = ssh
        .get_envs()
        .find(|(k, _)| *k == "GIT_SSH_COMMAND")
        .unwrap()
        .1
        .unwrap();
    assert!(
        line.to_str()
            .unwrap()
            .contains("BatchMode=yes -o StrictHostKeyChecking=yes")
    );
}
