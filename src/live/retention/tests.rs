//! 日付を動かさず、時刻の起点と境界、保持対象の優先を調べる。
use super::*;

const SAVED: i64 = 7 * DAY;
const PUBLISHED: i64 = 14 * DAY;

fn history(path: &str, shared: bool, deleted: bool) -> State {
    let device = "a".repeat(32);
    let file = "b".repeat(32);
    let older = "1".repeat(32);
    let newer = "2".repeat(32);
    let mut state = State {
        format: State::FORMAT,
        vault: "f".repeat(32),
        initializing: None,
        op_registration: None,
        setup: None,
        recovery_path: None,
        root: String::new(),
        root_id: String::new(),
        device: device.clone(),
        devices: [(device.clone(), "A".into())].into(),
        ignore: Default::default(),
        settings: Settings {
            remote: shared.then(|| Remote::Git("unused".into())),
            default_path: None,
            excluded: vec![],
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
        sync: Default::default(),
        local_seals: 0,
        shared_seals: 0,
        epoch: "e".repeat(32),
        index: Default::default(),
    };
    let mut push = |id: &str, at, sent, change, bytes: &[u8], parents| {
        state
            .push(Entry {
                h: Header {
                    id: id.into(),
                    file: file.clone(),
                    path: path.into(),
                    at,
                    author: device.clone(),
                    change,
                    parents,
                    size: bytes.len(),
                    digest: digest(bytes),
                },
                detection: None,
                received: None,
                sent: shared.then_some(sent),
                private: false,
            })
            .unwrap();
    };
    push(&older, 1, DAY, Change::Created, b"old", Default::default());
    if deleted {
        push(
            &newer,
            SAVED,
            PUBLISHED,
            Change::Deleted,
            b"",
            direct(std::slice::from_ref(&older)),
        );
    } else {
        push(
            &newer,
            SAVED,
            PUBLISHED,
            Change::Modified,
            b"new",
            direct(std::slice::from_ref(&older)),
        );
    }
    state.bindings.insert(
        file,
        Binding {
            parent_id: "parent".into(),
            path: path.into(),
            identity: "file".into(),
            bases: vec![newer],
            absent: deleted,
        },
    );
    state
}

#[test]
fn age_is_counted_from_the_successor_or_its_confirmed_publication() {
    for shared in [false, true] {
        for deleted in [false, true] {
            for (path, days) in [("メモ.md", 180), ("写真.png", 30), ("資料.pdf", 30)] {
                let s = history(path, shared, deleted);
                let at = if shared { PUBLISHED } else { SAVED };
                let cutoff = at + days * DAY;
                for when in [at, cutoff - DAY, cutoff - 1] {
                    assert!(select(&s, 180, 30, when).is_empty());
                }
                for when in [cutoff, cutoff + DAY] {
                    let items = select(&s, 180, 30, when);
                    assert_eq!(items.len(), 1);
                    assert_eq!(items[0].id, s.versions[0].h.id);
                    assert_eq!(items[0].superseded_at, stamp(at));
                }
            }
        }
    }
}

#[test]
fn only_acknowledged_known_versions_with_a_checked_working_base_are_eligible() {
    let mut s = history("一.md", true, false);
    let old = s.versions[0].h.id.clone();
    let new = s.versions[1].h.id.clone();
    let file = s.versions[0].h.file.clone();
    let eligible = |s: &State| !select(s, 0, 0, PUBLISHED).is_empty();
    assert!(eligible(&s));
    for invalid in [None, Some(0), Some(PUBLISHED + 1)] {
        s.versions[1].sent = invalid;
        assert!(!eligible(&s));
    }
    s.versions[1].sent = Some(PUBLISHED);
    let peer = "c".repeat(32);
    s.devices.insert(peer.clone(), "B".into());
    assert!(!eligible(&s));
    s.sync
        .receipts
        .insert(new.clone(), [(peer.clone(), PUBLISHED)].into());
    assert!(!eligible(&s));
    s.sync
        .receipts
        .insert(old.clone(), [(peer, PUBLISHED)].into());
    assert!(eligible(&s));
    s.sync.stopping.insert(file.clone());
    assert!(!eligible(&s));
    s.sync.stopping.clear();
    s.bindings.get_mut(&file).unwrap().bases = vec![old.clone()];
    assert!(!eligible(&s));
    s.bindings.get_mut(&file).unwrap().bases = vec![new];
    assert!(eligible(&s));
    s.incomplete = true;
    assert!(!eligible(&s));
    s.incomplete = false;
    s.versions[0].private = true;
    assert!(!eligible(&s));
    s.versions[0].private = false;
    s.sync.pruned.insert(old);
    assert!(!eligible(&s));
}
