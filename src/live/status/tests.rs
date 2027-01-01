use super::super::model::{Binding, Candidate, Change, Header, Settings, Step, Write, digest};
use super::super::storage::{Remote, Reservation};
use super::*;
use zeroize::Zeroizing;

const LOCAL: &str = "10000000000000000000000000000000";
const PEER: &str = "20000000000000000000000000000000";
const FILE: &str = "30000000000000000000000000000000";
const ID: &str = "40000000000000000000000000000000";
const PATH: &str = "作業/原稿.md";
const BYTES: &[u8] = b"original";

fn fixture() -> State {
    let mut state = State {
        format: State::FORMAT,
        vault: "a".repeat(32),
        initializing: None,
        op_registration: None,
        setup: None,
        recovery_path: None,
        root: String::new(),
        root_id: String::new(),
        device: LOCAL.into(),
        devices: [
            (LOCAL.into(), "自宅".into()),
            (PEER.into(), "作業室".into()),
        ]
        .into(),
        ignore: Default::default(),
        settings: Settings {
            remote: Some(Remote::Git("unused".into())),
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
        epoch: "b".repeat(32),
        index: Default::default(),
    };
    let h = Header {
        id: ID.into(),
        file: FILE.into(),
        path: PATH.into(),
        at: 1000,
        author: LOCAL.into(),
        change: Change::Created,
        parents: Default::default(),
        size: BYTES.len(),
        digest: digest(BYTES),
    };
    state
        .push(Entry {
            h,
            detection: None,
            received: None,
            sent: Some(2000),
            private: false,
        })
        .unwrap();
    state.bindings.insert(
        FILE.into(),
        Binding {
            parent_id: "parent".into(),
            path: PATH.into(),
            identity: "first".into(),
            bases: vec![ID.into()],
            absent: false,
        },
    );
    state.sync.last_check = Some(4000);
    state.sync.last_success = Some(3000);
    state
}

fn json_for(report: Report, state: &State, code: u8) -> Value {
    let output = report.finish(state, true);
    assert_eq!(output.code, code);
    assert_eq!(output.stderr, "");
    let reply: Value = serde_json::from_str(&output.stdout).unwrap();
    assert_eq!(reply["command"], "status");
    assert_eq!(reply["schema_version"], 1);
    reply
}

fn compare(s: &State, identity: &str, bytes: &[u8]) -> Report {
    path::compare(
        s,
        &s.versions[0],
        s.bindings.get(FILE),
        BYTES,
        Some((identity.into(), Zeroizing::new(bytes.to_vec()))),
    )
    .unwrap()
}

fn no_delivery(reply: &Value) {
    for field in ["ref", "local", "cloud", "peers", "attachments"] {
        assert_eq!(reply.get(field), Some(&Value::Null));
    }
}

#[test]
fn only_the_exact_file_version_and_bytes_have_delivery_evidence() {
    let mut s = fixture();
    let matched = json_for(compare(&s, "first", BYTES), &s, 0);
    assert_eq!(matched["working_copy"]["state"], "matched");
    assert_eq!(matched["ref"], ID);
    assert_eq!(matched["cloud"]["state"], "sent");
    let changed = compare(&s, "first", b"modified");
    assert!(!changed.text.contains("Sent"));
    let changed = json_for(changed, &s, 0);
    no_delivery(&changed);
    assert_eq!(changed["working_copy"]["state"], "unrecorded");
    assert_eq!(changed["working_copy"]["reason"], "modified");
    assert_eq!(changed["working_copy"]["last_recorded_ref"], ID);
    let replaced = json_for(compare(&s, "second", BYTES), &s, 1);
    no_delivery(&replaced);
    assert_eq!(replaced["working_copy"]["reason"], "identity_changed");
    assert_eq!(replaced["error"]["code"], "io_error");
    s.bindings.get_mut(FILE).unwrap().bases.clear();
    let pending = json_for(compare(&s, "first", BYTES), &s, 1);
    no_delivery(&pending);
    assert_eq!(pending["working_copy"]["reason"], "version_changed");
}

#[test]
fn private_edits_and_notices_never_echo_content_or_untrusted_labels() {
    let mut s = fixture();
    let before = compare(&s, "first", b"TEST_WITHHOLD");
    assert!(!before.text.contains("TEST_WITHHOLD"));
    assert!(before.data["path"].is_null());
    no_delivery(&before.data);
    s.versions[0].detection = Some(Detection {
        category: "sensitive\u{1b}".into(),
        line: 3,
    });
    s.devices.insert(PEER.into(), "unsafe\u{1b}".into());
    for (language, line) in [
        (crate::cli::Language::Ja, "3行目"),
        (crate::cli::Language::En, "Line 3"),
    ] {
        language.scope(|| {
            for report in [
                version(&s, ID).unwrap(),
                compare(&s, "first", BYTES),
                overview::snapshot(&s).unwrap(),
            ] {
                let out = format!("{}{}", report.data, report.text);
                for value in [PATH, "sensitive", "unsafe", "original", "作業室", "自宅"] {
                    assert!(!out.contains(value));
                }
                assert!(out.contains(ID));
                assert!(out.contains(line));
            }
        });
    }
    let reply = json_for(version(&s, ID).unwrap(), &s, 0);
    assert_eq!(reply["cloud"]["state"], "held");
    assert!(reply["path"].is_null());
    assert_eq!(reply["peers"], json!([]));
}

#[test]
fn recorded_times_do_not_imply_a_peer_receipt_or_a_disk_match() {
    let mut s = fixture();
    s.settings.excluded.push("作業".into());
    let first = json_for(version(&s, ID).unwrap(), &s, 0);
    assert!(first.get("working_copy").is_none());
    assert_eq!(first["cloud"], json!({"state":"sent","at":stamp(2000)}));
    assert_eq!(first["peers"][0]["state"], "unconfirmed");
    assert_eq!(first["peers"][0]["scope"], "unknown");
    assert_eq!(first["coverage"]["last_cloud_check"], stamp(4000));
    s.sync
        .receipts
        .insert(ID.into(), [(PEER.into(), 5000)].into());
    s.versions[0].received = Some(6000);
    let next = json_for(version(&s, ID).unwrap(), &s, 0);
    assert_eq!(next["local"]["at"], stamp(6000));
    assert_eq!(next["cloud"]["at"], stamp(2000));
    assert_eq!(next["peers"][0]["state"], "received");
    assert_eq!(next["peers"][0]["at"], stamp(5000));
}

#[test]
fn an_unconfirmed_upload_is_not_a_verified_delivery() {
    let mut s = fixture();
    s.versions[0].sent = None;
    assert_eq!(cloud(&s, &s.versions[0]), "pending");
    s.sync.reservations.insert(
        ID.into(),
        Reservation {
            name: String::new(),
            ids: vec![ID.into()],
            generation: Some("1".into()),
            written: Some("2".into()),
        },
    );
    assert_eq!(cloud(&s, &s.versions[0]), "unconfirmed");
    s.sync.reservations.clear();
    s.versions[0].private = true;
    assert_eq!(cloud(&s, &s.versions[0]), "excluded");
    s.settings.remote = None;
    assert_eq!(cloud(&s, &s.versions[0]), "local_only");
}

#[test]
fn summary_surfaces_review_ids_and_stop_reasons_without_paths_or_raw_errors() {
    let mut s = fixture();
    s.sync.failed = Some((9000, "auth_expired".into()));
    s.holds
        .insert("c".repeat(32), "private reason\u{1b}".into());
    s.missing.insert("d".repeat(32));
    s.candidates.insert(
        FILE.into(),
        vec![Candidate {
            id: "e".repeat(32),
            path: "sensitive.md".into(),
            identity: String::new(),
            digest: String::new(),
            at: 8000,
            private: false,
        }],
    );
    let mut h = s.versions[0].h.clone();
    h.file = "f".repeat(32);
    s.writes.insert(
        "sensitive-request".into(),
        Write {
            h,
            step: Step::Blocked,
            request: String::new(),
            fingerprint: String::new(),
            before: None,
            expected_heads: vec![],
            identity: None,
            incoming: false,
            observed: None,
            private: false,
            generation: 0,
            observed_identity: None,
        },
    );
    let report = overview::snapshot(&s).unwrap();
    let both = format!("{}{}", report.text, report.data);
    for marker in ["private reason", "sensitive", PATH] {
        assert!(!both.contains(marker));
    }
    let data = json_for(report, &s, 0);
    assert_eq!(data["last_sync_success"], stamp(3000));
    assert_eq!(data["unsent"]["identity_unknown"], 1);
    assert!(both.contains("Unsent due to holds"));
    assert_eq!(data["coverage"]["last_cloud_check"], stamp(4000));
    assert_eq!(
        data["sync_stop"],
        json!({"reason":"auth_expired","at":stamp(9000)})
    );
    assert_eq!(data["holds"][0]["hold_id"], FILE);
    for reason in [
        "write_in_doubt",
        "identity_unknown",
        "deletion_pending",
        "unverifiable",
    ] {
        assert!(
            data["holds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["reason"] == reason)
        );
    }
}

#[test]
fn retired_files_are_absent_from_notifications_and_transfer_queues() {
    let mut s = fixture();
    s.missing.insert(FILE.into());
    s.versions[0].detection = Some(Detection {
        category: "credential".into(),
        line: 4,
    });
    s.sync.retired.insert(FILE.into());
    assert!(matches!(version(&s, ID), Err(Error::NotFound)));
    let report = overview::snapshot(&s).unwrap();
    let both = format!("{}{}", report.data, report.text);
    for value in [ID, PATH, "Line 4"] {
        assert!(!both.contains(value));
    }
    assert_eq!(
        report.data["purges"][0],
        json!({
            "file_id":FILE,"state":"retired","erased":false,"reason":"git_history_retained"
        })
    );
    assert_eq!(report.data["holds"], json!([]));
    assert_eq!(report.data["erasure"]["erased"], false);
    assert_eq!(report.data["erasure"]["device_acks"], Value::Null);
    assert_eq!(report.data["erasure"]["known_devices"], 2);
    assert_eq!(
        report.data["erasure"]["reasons"],
        json!([
            "working_files_retained",
            "ledger_retained",
            "device_erasure_unverified",
            "git_history_retained",
            "git_cache_unverified"
        ])
    );
    assert!(report.text.contains("Distribution stopped"));
    assert!(report.text.contains("Erasure is incomplete"));
}

#[test]
fn unconfirmed_stop_suppresses_details_and_is_counted_only_once() {
    let mut s = fixture();
    let old = "9".repeat(32);
    s.settings.remote = Some(Remote::Gcs {
        url: "gs://example/vault".into(),
        emulator: None,
    });
    s.sync.stopping.extend([FILE.into(), old.clone()]);
    s.sync.retired.insert(old.clone());
    s.versions[0].sent = None;
    s.holds.insert(FILE.into(), "path_occupied".into());
    let mut h = s.versions[0].h.clone();
    h.id = "7".repeat(32);
    s.sync.awaiting.insert(h.id.clone(), h.clone());
    assert!(matches!(version(&s, ID), Err(Error::NotFound)));
    assert!(matches!(version(&s, &h.id), Err(Error::NotFound)));
    let report = overview::snapshot(&s).unwrap();
    let both = format!("{}{}", report.text, report.data);
    for marker in [
        ID,
        &h.id,
        PATH,
        "自宅",
        "作業室",
        "path_occupied",
        "git_history_retained",
    ] {
        assert!(!both.contains(marker));
    }
    assert!(report.text.contains("kakikake sync"));
    let data = json_for(report, &s, 0);
    assert_eq!(data["purge_counts"], json!({"stopping":1, "retired":1}));
    assert_eq!(data["erasure"]["erased"], false);
    assert_eq!(
        data["erasure"]["reasons"],
        json!([
            "stop_unconfirmed",
            "working_files_retained",
            "ledger_retained",
            "device_erasure_unverified",
            "gcs_objects_unverified",
            "gcs_generations_unverified",
            "gcs_retention_unverified"
        ])
    );
    assert_eq!(
        data["purges"],
        json!([
            {"file_id":FILE,"state":"stopping","reason":"stop_unconfirmed","erased":false},
            {"file_id":old,"state":"retired","reason":"erasure_unverified","erased":false}
        ])
    );
    assert_eq!(data["pending"], json!([]));
    assert_eq!(data["pending_downloads"], json!([]));
    s.sync.stopping.insert("untrusted\u{1b}".into());
    assert!(matches!(overview::snapshot(&s), Err(Error::Corrupt)));
}

#[test]
fn exclusions_propagate_to_missing_descendants_in_any_order_only() {
    let mut s = fixture();
    // A previously downloaded parent can still satisfy a dependency even
    // after its path has been excluded. The other parent is not available.
    s.settings.excluded = vec!["作業".into(), "非公開".into()];
    let parent = "f".repeat(32);
    let child = "b".repeat(32);
    let grandchild = "a".repeat(32);
    let pending = "e".repeat(32);
    for (id, path, ancestors) in [
        (&parent, "非公開/古い.md", vec![(ID, true)]),
        (&child, "移動/次.md", vec![(parent.as_str(), false)]),
        (
            &grandchild,
            "移動/先.md",
            vec![(child.as_str(), true), (pending.as_str(), true)],
        ),
        (&pending, "公開/続き.md", vec![(ID, true)]),
    ] {
        let mut h = s.versions[0].h.clone();
        h.id = id.clone();
        h.path = path.into();
        h.parents = ancestors
            .into_iter()
            .map(|(id, direct)| (id.to_owned(), direct))
            .collect();
        s.sync.awaiting.insert(id.clone(), h);
    }
    assert_eq!(
        s.blocked_downloads(),
        [parent.clone(), child.clone(), grandchild.clone()].into()
    );
    let report = overview::snapshot(&s).unwrap();
    let both = format!("{}{}", report.text, report.data);
    for marker in [&parent, &child, &grandchild, "非公開/", "移動/"] {
        assert!(!both.contains(marker));
    }
    let data = json_for(report, &s, 0);
    assert_eq!(
        data["downloads"],
        json!({"pending":1,"excluded":1,"excluded_parent":2})
    );
    assert_eq!(data["pending_downloads"], json!([pending]));
    assert_eq!(data["coverage"]["issues"], json!([]));
    assert_eq!(
        version(&s, &parent).unwrap().data["local"]["reason"],
        "scope_excluded"
    );
    assert_eq!(
        version(&s, &child).unwrap().data["local"]["reason"],
        "excluded_parent"
    );
    s.sync.awaiting.remove(&pending);
    assert_eq!(overview::snapshot(&s).unwrap().data["holds"], json!([]));
    s.settings.excluded.clear();
    assert!(s.blocked_downloads().is_empty());
}

#[test]
fn every_distinct_hold_keeps_its_reason_and_preview_choices() {
    let mut s = fixture();
    let bound_step = review::next(&s, FILE, "path_occupied");
    assert!(bound_step.contains("scan") && !bound_step.contains("--as"));
    assert!(review::next(&s, FILE, "identity_conflict").contains("scan"));
    s.bindings.remove(FILE);
    s.holds.insert(FILE.into(), "path_occupied".into());
    s.missing.insert(FILE.into());
    s.candidates.insert(
        FILE.into(),
        vec![Candidate {
            id: "c".repeat(32),
            path: "hidden.md".into(),
            identity: String::new(),
            digest: String::new(),
            at: 6000,
            private: true,
        }],
    );
    let report = overview::snapshot(&s).unwrap();
    let holds = report.data["holds"].as_array().unwrap();
    assert_eq!(holds.len(), 3);
    for (reason, choices) in [
        ("path_occupied", &["--as"][..]),
        ("identity_unknown", &["--same", "--separate"]),
        ("deletion_pending", &["--delete"]),
    ] {
        let item = holds.iter().find(|h| h["reason"] == reason).unwrap();
        assert_eq!(item["hold_id"], FILE);
        let step = item["next_step"].as_str().unwrap();
        assert!(report.text.contains(step));
        assert!(step.contains("--preview"));
        for choice in choices {
            assert!(step.contains(choice));
        }
    }
    assert!(!report.text.contains("hidden.md"));
    assert!(review::next(&s, FILE, "remote_move").contains("--keep-local"));
    assert!(review::next(&s, FILE, "write_in_doubt").contains("--cancel"));
    assert!(review::next(&s, FILE, "conflict").contains("--use"));

    s.holds.insert(FILE.into(), "identity_conflict".into());
    let report = overview::snapshot(&s).unwrap();
    assert_eq!(report.data["unsent"]["identity_conflict"], 1);
    assert_eq!(report.data["unsent"]["identity_unknown"], 1);
    assert!(report.text.contains("kakikake scan"));
    assert!(!report.text.contains("--same"));
}
