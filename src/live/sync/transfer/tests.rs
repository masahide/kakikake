#[cfg(windows)]
use super::super::super::{crypto::Key, fs, ledger};
use super::*;

const TEXT: &[u8] = b"memo";

fn num(n: usize) -> String {
    format!("{n:032x}")
}

fn object(n: usize, file: usize, path: &str, parents: &[usize]) -> Object {
    Object {
        h: Header {
            id: num(n),
            file: num(file),
            path: path.into(),
            at: 1,
            author: num(300),
            change: if parents.is_empty() {
                Change::Created
            } else {
                Change::Modified
            },
            parents: parents.iter().map(|p| (num(*p), true)).collect(),
            size: TEXT.len(),
            digest: digest(TEXT),
        },
        name: format!("ab/{}", num(n + 500)),
        oid: "1".into(),
        sent: 1,
    }
}

fn fixture() -> (State, Catalog) {
    let mut state = State {
        format: 1,
        vault: num(100),
        initializing: None,
        root: String::new(),
        root_id: String::new(),
        device: num(200),
        devices: [(num(200), "受信側".into())].into(),
        settings: Settings {
            remote: None,
            default_path: None,
            excluded: vec!["private".into()],
            paused: false,
            generation: 0,
        },
        versions: vec![],
        bindings: Default::default(),
        writes: Default::default(),
        candidates: Default::default(),
        replacement_holds: Default::default(),
        withdrawn: Default::default(),
        missing: Default::default(),
        holds: Default::default(),
        incomplete: false,
        sync: Transfer::default(),
        epoch: num(400),
        index: Default::default(),
        local_seals: 0,
        shared_seals: 0,
    };
    let mut c = Catalog::empty(state.vault.clone());
    c.devices.insert(num(300), "送信側".into());
    c.sequence = 1;
    c.entries = vec![
        object(4, 40, "Private/a.md", &[]),
        object(3, 40, "public/a.md", &[4]),
        object(2, 40, "public/b.md", &[3]),
        object(1, 10, "other.md", &[]),
    ];
    c.note(
        &mut state,
        &Head {
            revision: "1".into(),
            data: vec![1],
        },
    )
    .unwrap();
    (state, c)
}

#[test]
fn excluded_ancestor_defers_only_dependents_until_reincluded() {
    let (mut s, c) = fixture();
    let ids = |s: &State| {
        c.downloads(s)
            .iter()
            .map(|o| o.h.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&s), [num(1)]);
    assert_eq!(s.sync.awaiting.len(), 4);
    assert!(s.waiting(&num(40)));
    s.settings.excluded.clear();
    assert_eq!(ids(&s), [num(4), num(3), num(2), num(1)]);
}

#[test]
fn ambiguous_identity_and_stopping_block_uploads_but_path_collision_does_not() {
    let (mut s, _) = fixture();
    let e = Entry {
        h: object(5, 50, "public/note.md", &[]).h,
        private: false,
        detection: None,
        received: None,
        sent: None,
    };
    s.holds.insert(num(50), "path_occupied".into());
    assert!(eligible(&s, &e));
    s.sync.stopping.insert(num(50));
    assert!(!eligible(&s, &e));
    s.sync.stopping.clear();
    s.holds.insert(num(50), "identity_conflict".into());
    assert!(!eligible(&s, &e));
    s.holds.clear();
    s.settings.excluded.push("public".into());
    assert!(!eligible(&s, &e));
}

#[cfg(windows)]
fn sealed(v: &Vault, batch: &[&Object]) -> BTreeMap<String, Vec<u8>> {
    batch
        .iter()
        .map(|o| {
            let ctx = catalog::context(&v.state.vault, &o.h, &o.name);
            (o.name.clone(), v.shared.seal(&ctx, TEXT).unwrap())
        })
        .collect()
}

#[cfg(windows)]
#[test]
fn resume_verifies_staged_bytes_before_visibility_and_receipts() {
    use std::{env, process::Command};
    // データフォルダを一時ディレクトリに限定し、並行テストの環境変数を変更しない。
    if env::var_os("KAKIKAKE_TEST_TRANSFER_CHILD").is_none() {
        let temp = tempfile::tempdir().unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .arg("--exact")
            .arg(std::thread::current().name().unwrap())
            .current_dir(temp.path())
            .env("KAKIKAKE_TEST_TRANSFER_CHILD", "1")
            .env("KAKIKAKE_HOME", temp.path().join("managed"))
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let base = env::current_dir().unwrap();
    let home = base.join("managed");
    assert_eq!(env::var_os("KAKIKAKE_HOME").unwrap(), home);
    std::fs::create_dir(&home).unwrap();
    ledger::private_tree(&ledger::home().unwrap()).unwrap();
    let work = base.join("work");
    std::fs::create_dir(&work).unwrap();
    let root = fs::root(&work).unwrap();
    let (mut s, mut c) = fixture();
    s.root = root.to_str().unwrap().into();
    s.root_id = fs::root_identity(&root).unwrap();
    let mut v = Vault::create(root.clone(), s, Key::generate().unwrap()).unwrap();

    // 対象外のバージョンや未取得の親を持つ子は、本文の取得結果を見る前に拒む。
    for o in &c.entries[..3] {
        assert_eq!(
            accept_batch(&mut v, &[o], 0, BTreeMap::new()),
            Err(Error::Raced)
        );
        assert!(!v.has_body(&o.h.id).unwrap());
    }
    let todo = c.downloads(&v.state);
    let encrypted = sealed(&v, &todo);
    accept_batch(&mut v, &todo, 0, encrypted).unwrap();
    assert_eq!(v.state.versions.len(), 1);
    assert!(collect_receipts(&v, &mut c).unwrap());
    assert_eq!(c.receipts.len(), 1);
    assert!(c.receipts.contains_key(&num(1)));

    // 本文保存後、受信確定前で中断。再開時は重複登録せず親から確定する。
    v.state.settings.excluded.clear();
    v.state.settings.generation += 1;
    v.commit(&[(&num(4), TEXT)]).unwrap();
    drop(v);
    let mut v = Vault::open(&root).unwrap();
    assert!(v.state.waiting(&num(40)));
    assert!(v.state.entry(&num(4)).is_none());
    assert!(!collect_receipts(&v, &mut c).unwrap());
    let todo = c.downloads(&v.state);
    assert_eq!(
        accept_batch(&mut v, &todo, 0, BTreeMap::new()),
        Err(Error::Raced)
    );
    let encrypted = sealed(&v, &todo);
    accept_batch(&mut v, &todo, 1, encrypted).unwrap();
    drop(v);
    let mut v = Vault::open(&root).unwrap();
    assert!(v.state.sync.awaiting.is_empty());
    assert_eq!(v.state.versions.len(), 4);
    assert!(collect_receipts(&v, &mut c).unwrap());
    assert_eq!(c.receipts.len(), 4);

    // 受信時の再スキャンで保留したバージョンは通知しない。
    let hidden = object(6, 60, "public/TEST_WITHHOLD.md", &[]);
    v.state.sync.awaiting.insert(num(6), hidden.h.clone());
    let encrypted = sealed(&v, &[&hidden]);
    accept_batch(&mut v, &[&hidden], 1, encrypted).unwrap();
    assert!(!v.state.visible(v.state.entry(&num(6)).unwrap()));
    assert!(!collect_receipts(&v, &mut c).unwrap());
    assert!(!c.receipts.contains_key(&num(6)));

    // 検証失敗時は未確定のまま。保存済みの本文を勝手に置き換えない。
    let other = object(5, 50, "public/new.md", &[]);
    v.state.sync.awaiting.insert(num(5), other.h.clone());
    v.commit(&[(&num(5), b"different")]).unwrap();
    let encrypted = sealed(&v, &[&other]);
    assert_eq!(
        accept_batch(&mut v, &[&other], 1, encrypted),
        Err(Error::Corrupt)
    );
    drop(v);
    let mut v = Vault::open(&root).unwrap();
    assert!(v.state.entry(&num(5)).is_none());
    assert!(v.state.waiting(&num(50)));
    assert_eq!(v.raw(&num(5)).unwrap(), b"different");
    assert!(!collect_receipts(&v, &mut c).unwrap());

    // 通知済みのバージョンは再読せず、未通知のバージョンは送信直前に再検証する。
    v.state.versions[0].h.digest = digest(b"changed");
    assert!(!collect_receipts(&v, &mut c).unwrap());
    c.receipts.remove(&num(1));
    v.state.settings.excluded.push("other.md".into());
    assert!(!collect_receipts(&v, &mut c).unwrap());
    v.state.settings.excluded.clear();
    assert_eq!(collect_receipts(&v, &mut c), Err(Error::Corrupt));
    assert!(!c.receipts.contains_key(&num(1)));
}
