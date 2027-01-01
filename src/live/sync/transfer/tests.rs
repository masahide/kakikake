use super::super::super::crypto::Key;
#[cfg(windows)]
use super::super::super::{fs, ledger};
use super::*;

const TEXT: &[u8] = b"memo";

fn num(n: usize) -> String {
    format!("{n:032x}")
}

fn object(n: usize, file: usize, path: &str, parents: &[usize]) -> Version {
    Version {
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
        body: Some(catalog::Part { pack: 0, offset: 0 }),
        sent: 1,
    }
}

fn single(v: &Version) -> Pack {
    Pack::new(
        format!("ab/{}", v.h.id),
        "1".into(),
        std::slice::from_ref(&v.h),
    )
}

fn fixture() -> (State, Catalog) {
    let mut state = State {
        format: State::FORMAT,
        vault: num(100),
        initializing: None,
        op_registration: None,
        setup: None,
        recovery_path: None,
        root: String::new(),
        root_id: String::new(),
        device: num(200),
        devices: [(num(200), "受信側".into())].into(),
        ignore: Default::default(),
        settings: Settings {
            remote: None,
            default_path: None,
            excluded: vec!["private".into()],
            sync_ignore: false,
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
    for (i, v) in c.entries.iter_mut().enumerate() {
        v.body.as_mut().unwrap().pack = i;
        c.packs.push(single(v));
    }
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
fn accept_batch(
    v: &mut Vault,
    batch: &[&Version],
    generation: u64,
    received: BTreeMap<String, Vec<u8>>,
) -> Result<usize> {
    let packs = batch.iter().map(|v| single(v)).collect::<Vec<_>>();
    let downloads = batch
        .iter()
        .zip(&packs)
        .map(|(&obj, pack)| Download {
            group: Group {
                versions: std::slice::from_ref(obj),
                object: Some(pack),
            },
            wanted: vec![obj],
        })
        .collect::<Vec<_>>();
    super::accept_batch(v, &downloads, generation, received)
}

#[cfg(windows)]
fn sealed(v: &Vault, batch: &[&Version]) -> BTreeMap<String, Vec<u8>> {
    batch
        .iter()
        .map(|o| {
            let name = single(o).name;
            let binding = pack::manifest(std::slice::from_ref(&o.h)).unwrap();
            let ctx = pack::context(&v.state.vault, &name, &binding);
            let data = v.shared.seal(&ctx, TEXT).unwrap();
            (name, data)
        })
        .collect()
}

#[cfg(windows)]
fn isolated_fixture() -> Option<(std::path::PathBuf, State, Catalog)> {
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
        return None;
    }
    let base = env::current_dir().unwrap();
    let home = base.join("managed");
    assert_eq!(env::var_os("KAKIKAKE_HOME").unwrap(), home);
    std::fs::create_dir(&home).unwrap();
    ledger::private_tree(&ledger::home().unwrap()).unwrap();
    let work = base.join("work");
    std::fs::create_dir(&work).unwrap();
    let root = fs::root(&work).unwrap();
    let (mut s, c) = fixture();
    s.root = root.to_str().unwrap().into();
    s.root_id = fs::root_identity(&root).unwrap();
    Some((root, s, c))
}

#[cfg(windows)]
#[test]
fn shared_seals_count_objects_and_publications_and_leave_noop_available_at_limit() {
    use super::super::super::storage::Remote;
    let Some((root, mut s, _)) = isolated_fixture() else {
        return;
    };
    let remote = std::env::current_dir().unwrap().join("remote.git");
    let init = std::process::Command::new("git.exe")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "NUL")
        .args([
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--object-format=sha1",
        ])
        .arg(&remote)
        .status()
        .unwrap();
    assert!(init.success());
    s.sync = Transfer::default();
    s.settings.remote = Some(Remote::Git(remote.to_str().unwrap().into()));
    s.initializing = Some(false);
    s.shared_seals = ledger::MAX_SEALS - 2;
    drop(Vault::create(root.clone(), s, Key::generate().unwrap()).unwrap());
    for i in 0..3 {
        std::fs::write(root.join(format!("{i}.md")), TEXT).unwrap();
    }
    super::super::start(&root).unwrap();
    let gap = std::sync::atomic::AtomicBool::new(false);
    let sync = || super::super::background(&root, &gap, |_| {});
    assert_eq!(sync().unwrap().sent, 0);
    let state = Vault::open(&root).unwrap().state;
    assert_eq!(state.shared_seals, ledger::MAX_SEALS);
    assert_eq!(
        state.versions.iter().filter(|e| e.sent.is_some()).count(),
        3
    );
    std::fs::write(root.join("new.md"), TEXT).unwrap();
    assert!(matches!(sync(), Err(Error::Limit)));
    let after = Vault::open(&root).unwrap().state;
    assert_eq!(after.sync.revision, state.sync.revision);
    assert_eq!(
        after.versions.iter().filter(|e| e.sent.is_none()).count(),
        1
    );
}

#[cfg(windows)]
#[test]
fn resume_verifies_staged_bytes_before_visibility_and_receipts() {
    let Some((root, s, mut c)) = isolated_fixture() else {
        return;
    };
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

fn packed_fixture() -> (Catalog, Key, Vec<u8>) {
    let (_, mut c) = fixture();
    let key = Key::generate().unwrap();
    let name = catalog::object_name().unwrap();
    let headers = c.entries.iter().map(|v| v.h.clone()).collect::<Vec<_>>();
    let binding = pack::manifest(&headers).unwrap();
    let plain = TEXT.repeat(headers.len());
    let data = key
        .seal(
            &pack::context(&c.vault, &name, &binding),
            &pack::compress(&plain).unwrap(),
        )
        .unwrap();
    c.packs = vec![Pack::new(name, "1".into(), &headers)];
    for (i, v) in c.entries.iter_mut().enumerate() {
        v.body = Some(catalog::Part {
            pack: 0,
            offset: i * TEXT.len(),
        });
    }
    let head = Head {
        revision: "1".into(),
        data: c.encode(&key).unwrap(),
    };
    (Catalog::decode(&c.vault, &key, &head).unwrap(), key, data)
}

#[test]
fn empty_and_single_version_catalogs_use_the_same_required_pack_table() {
    let (mut state, mut c) = fixture();
    let key = Key::generate().unwrap();
    state.reindex().unwrap();
    for format in (0..=State::FORMAT + 1).filter(|&f| f != State::FORMAT) {
        state.format = format;
        assert_eq!(state.reindex(), Err(Error::Corrupt));
    }
    for count in [1, 0] {
        c.entries.truncate(count);
        c.packs.truncate(count);
        let head = Head {
            revision: "1".into(),
            data: c.encode(&key).unwrap(),
        };
        let catalog = Catalog::decode(&c.vault, &key, &head).unwrap();
        let mut json = serde_json::to_value(&catalog).unwrap();
        assert_eq!(json["format"], 2);
        assert_eq!(json["packs"].as_array().unwrap().len(), count);
        assert_eq!(catalog.objects().len(), count);
        if count == 1 {
            assert_eq!(json["packs"][0]["codec"], "raw");
            assert_eq!(json["entries"][0]["body"]["pack"], 0);
            assert_eq!(json["entries"][0]["body"]["offset"], 0);
        }
        json.as_object_mut().unwrap().remove("packs");
        assert!(serde_json::from_value::<Catalog>(json).is_err());
    }
}

#[test]
fn single_version_authenticates_its_header_and_cannot_change_codec_or_omit_its_body() {
    let (_, mut c) = fixture();
    let key = Key::generate().unwrap();
    let h = &c.entries[0].h;
    let binding = pack::manifest(std::slice::from_ref(h)).unwrap();
    let ctx = pack::context(&c.vault, &c.packs[0].name, &binding);
    let data = key.seal(&ctx, TEXT).unwrap();
    let open = |c: &Catalog| c.groups().unwrap()[0].open(&c.vault, &key, &data);
    assert_eq!(*open(&c).unwrap(), TEXT);
    c.entries[0].h.path = "other-path.md".into();
    assert_eq!(open(&c), Err(Error::Corrupt));
    let mut json = serde_json::to_value(&c).unwrap();
    json["packs"][0]["codec"] = "zlib".into();
    let wrong: Catalog = serde_json::from_value(json).unwrap();
    assert_eq!(wrong.encode(&key), Err(Error::Corrupt));
    c.entries[0].body = None;
    assert_eq!(c.encode(&key), Err(Error::Corrupt));
}

#[test]
fn packed_layout_requires_exact_references_and_only_known_fields() {
    let (c, key, _) = packed_fixture();
    assert_eq!(c.objects().len(), 1);
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(json["format"], 2);
    for (path, value) in [
        ("/format", 1),
        ("/format", 3),
        ("/entries/1/body/pack", 1),
        ("/entries/1/body/offset", 0),
        ("/entries/1/body/offset", 5),
        ("/entries/1/body/offset", u64::MAX),
        ("/packs/0/size", 15),
        ("/packs/0/size", 17),
        ("/packs/0/size", pack::MAX_PLAIN as u64 + 1),
        ("/packs/0/count", 3),
        ("/packs/0/count", 5),
        ("/packs/0/count", 257),
    ] {
        let mut changed = json.clone();
        *changed.pointer_mut(path).unwrap() = value.into();
        let head = Head {
            revision: "1".into(),
            data: key
                .seal(
                    &["catalog-v2", &c.vault],
                    &serde_json::to_vec(&changed).unwrap(),
                )
                .unwrap(),
        };
        assert!(
            matches!(Catalog::decode(&c.vault, &key, &head), Err(Error::Corrupt)),
            "{path}: {value}"
        );
    }
    let mut conflict = json.clone();
    conflict["entries"][0]["name"] = catalog::object_name().unwrap().into();
    conflict["entries"][0]["oid"] = "123".into();
    assert!(serde_json::from_value::<Catalog>(conflict).is_err());
    let mut codec = json;
    codec["packs"][0]["codec"] = "unknown".into();
    assert!(serde_json::from_value::<Catalog>(codec).is_err());
    let mut missing = c.clone();
    missing.entries.pop();
    assert!(matches!(missing.groups(), Err(Error::Corrupt)));
    let mut extra = c.clone();
    extra.packs.push(c.packs[0].clone());
    assert!(matches!(extra.groups(), Err(Error::Corrupt)));
    let mut duplicate = c.clone();
    duplicate.entries[1].h.id = duplicate.entries[0].h.id.clone();
    assert_eq!(duplicate.encode(&key), Err(Error::Corrupt));
    let mut pruned = c.clone();
    pruned.pruned.insert(c.entries[0].h.id.clone());
    assert_eq!(pruned.encode(&key), Err(Error::Corrupt));
}

#[test]
fn pack_authenticates_vault_name_and_ordered_headers_and_checks_all_bodies() {
    let (c, key, data) = packed_fixture();
    let open = |catalog: &Catalog, data: &[u8]| {
        catalog.groups().unwrap()[0].open(&catalog.vault, &key, data)
    };
    assert_eq!(*open(&c, &data).unwrap(), TEXT.repeat(4));
    let mut other = c.clone();
    other.vault = num(101);
    assert_eq!(open(&other, &data), Err(Error::Corrupt));
    let mut other = c.clone();
    other.packs[0].name = catalog::object_name().unwrap();
    assert_eq!(open(&other, &data), Err(Error::Corrupt));
    let mut other = c.clone();
    other.entries[0].h.id = num(102);
    assert_eq!(open(&other, &data), Err(Error::Corrupt));
    let mut damaged = data;
    damaged[18] ^= 1;
    assert_eq!(open(&c, &damaged), Err(Error::Corrupt));
    // AAD とサイズが正しくても、対象外のバージョンの内容不一致で全体を止める。
    let binding = pack::manifest(&c.entries.iter().map(|v| &v.h).collect::<Vec<_>>()).unwrap();
    let mut wrong = TEXT.repeat(4);
    wrong[0] ^= 1;
    let bad = key
        .seal(
            &pack::context(&c.vault, &c.packs[0].name, &binding),
            &pack::compress(&wrong).unwrap(),
        )
        .unwrap();
    assert_eq!(open(&c, &bad), Err(Error::Corrupt));
}

#[test]
fn zlib_requires_one_complete_stream_with_exact_bounded_output() {
    for plain in [vec![], vec![42; pack::MAX_PLAIN]] {
        let compressed = pack::compress(&plain).unwrap();
        assert_eq!(*pack::inflate(&compressed, plain.len()).unwrap(), plain);
        assert_eq!(
            pack::inflate(&compressed, plain.len() + 1),
            Err(Error::Corrupt)
        );
        assert_eq!(
            pack::inflate(&compressed[..compressed.len() - 1], plain.len()),
            Err(Error::Corrupt)
        );
        assert_eq!(
            pack::inflate(&compressed.repeat(2), plain.len()),
            Err(Error::Corrupt)
        );
        if !plain.is_empty() {
            assert_eq!(pack::inflate(&compressed, 10), Err(Error::Corrupt));
        }
    }
}

#[test]
fn packs_stop_at_size_count_and_single_version_boundaries() {
    let mut h = object(1, 10, "doc.md", &[]).h;
    assert_eq!(pack_len(&vec![h.clone(); 257]), 256);
    h.size = pack::MAX_MEMBER;
    assert_eq!(pack_len(&vec![h.clone(); 9]), 8);
    let mut large = h.clone();
    large.size += 1;
    assert_eq!(pack_len(&[h.clone(), large.clone()]), 1);
    assert_eq!(pack_len(&[large, h]), 1);
}
