use super::*;
use clap::Parser;
use jiff::tz::offset;
use model::{Change, Entry, Header, Settings, State};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn id(n: u32) -> String {
    format!("{n:032x}")
}

struct Fixture {
    state: State,
    local: Key,
    bytes: BTreeMap<String, Vec<u8>>,
}

impl Fixture {
    fn new() -> Self {
        let state = State {
            format: State::FORMAT,
            vault: id(100),
            initializing: None,
            op_registration: None,
            setup: None,
            recovery_path: None,
            root: String::new(),
            root_id: String::new(),
            device: id(101),
            devices: [(id(101), "手元".into())].into(),
            ignore: Default::default(),
            settings: Settings {
                remote: None,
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
            epoch: id(102),
            index: Default::default(),
        };
        Self {
            state,
            local: Key::generate().unwrap(),
            bytes: BTreeMap::new(),
        }
    }

    fn header(&self, n: u32, file: u32, parents: &[u32], body: &str) -> Header {
        Header {
            id: id(n),
            file: id(file),
            path: format!("記録/{file}.md"),
            at: i64::from(n) * 1000,
            author: self.state.device.clone(),
            change: if parents.is_empty() {
                Change::Created
            } else {
                Change::Modified
            },
            parents: parents.iter().map(|&p| (id(p), true)).collect(),
            size: body.len(),
            digest: model::digest(body.as_bytes()),
        }
    }

    fn push(&mut self, n: u32, file: u32, parents: &[u32], body: &str) {
        let h = self.header(n, file, parents, body);
        self.bytes.insert(h.id.clone(), body.as_bytes().to_vec());
        self.state
            .push(Entry {
                h,
                detection: None,
                received: None,
                sent: None,
                private: true,
            })
            .unwrap();
    }

    fn run(&self, args: &[&str], json: bool) -> Result<Output> {
        let ledger = Ledger {
            state: &self.state,
            local: &self.local,
            bytes: &|h| self.bytes.get(&h.id).cloned().ok_or(Error::Io),
        };
        let cmd = crate::cli::Cli::try_parse_from(
            std::iter::once("kakikake").chain(args.iter().copied()),
        )
        .unwrap()
        .command
        .unwrap();
        execute(&ledger, &cmd, &TimeZone::fixed(offset(-5)), json)
    }

    fn json(&self, args: &[&str], code: u8) -> Value {
        let out = self.run(args, true).unwrap();
        assert_eq!(out.code, code);
        assert!(out.stderr.is_empty());
        let data: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(data["schema_version"], 1);
        assert_eq!(data["coverage"]["scope"], "local_vault");
        data
    }
}

#[test]
fn real_references_and_zone_apply_to_rows_overview_coverage_and_diff() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "一行目\n二行目\n");
    f.push(2, 10, &[1], "一行目\n修正\n三行目\n");
    f.state.sync.last_check = Some(3000);
    f.state.settings.paused = true;
    let log = f.json(
        &["log", "1969-12-31", "--file", &id(1), "--device", "手元"],
        0,
    );
    assert_eq!(log["range"]["from"], "1969-12-31T00:00:00-05:00");
    let previous = f.json(&["log", "--last-active-day"], 0);
    assert_eq!(previous["range"], log["range"]);
    assert_eq!(
        log["coverage"]["last_cloud_check"],
        "1969-12-31T19:00:03-05:00"
    );
    assert_eq!(log["coverage"]["issues"], json!([{"code":"sync_paused"}]));
    assert_eq!(log["overview"][0]["samples"][0]["ref"], id(2));
    assert_eq!(log["items"][0]["current_refs"], json!([id(2)]));
    assert_eq!(log["items"][0]["recorded_at"], "1969-12-31T19:00:01-05:00");
    let old = f.json(&["log", "--before", &id(2)], 0);
    assert_eq!(old["items"][0]["ref"], id(1));
    let lines = f.json(&["show", &id(2), "--lines", "2-2"], 0);
    assert_eq!(lines["items"][0]["text"], "修正");
    assert_eq!(lines["items"][0]["next_line"], 3);
    let show = f.json(&["show", &id(1), "--compare", "current"], 0);
    let mut fields = show
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "command",
            "coverage",
            "items",
            "next_cursor",
            "schema_version"
        ]
    );
    assert_eq!(show["items"][0]["compare_ref"], id(2));
    assert!(
        show["items"][0]["diff"]
            .as_str()
            .unwrap()
            .contains(&format!("+++ {}", id(2)))
    );
    let text = f.run(&["show", &id(1)], false).unwrap().stdout;
    assert!(text.contains("UTC-05:00"));
    assert!(matches!(f.run(&["show", "r2"], true), Err(Error::Invalid)));
}

#[test]
fn hidden_and_failed_heads_are_not_dropped_or_used_for_excerpt() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "visible");
    f.push(2, 10, &[1], "TEST_WITHHOLD");
    f.push(3, 11, &[], "unreadable");
    f.bytes.remove(&id(3));
    let search = f.json(&["search", "visible"], 8);
    assert_eq!(search["items"], json!([]));
    assert_eq!(
        search["coverage"]["exclusions"],
        json!(["content_withheld"])
    );
    assert_eq!(search["coverage"]["issues"], json!([{"code":"unreadable"}]));
    for args in [
        vec!["show".into(), id(2), "--compare".into(), id(1)],
        vec!["show".into(), id(1), "--compare".into(), id(2)],
    ] {
        let show = f.json(&args.iter().map(String::as_str).collect::<Vec<_>>(), 4);
        assert_eq!(show["items"], json!([]));
        assert!(!show.to_string().contains("TEST_WITHHOLD"));
    }
    f.push(4, 10, &[2], "clean");
    let log = f.json(&["log", "--file", &id(4)], 0);
    assert!(log["items"][1]["excerpt"].is_null());
    assert!(!log.to_string().contains(&id(2)));
    let show = f.json(&["show", &id(4), &id(3)], 8);
    assert_eq!(show["items"][0]["previous_refs"], json!([]));
    f.state.sync.retired.insert(id(10));
    assert_eq!(f.json(&["show", &id(1)], 3)["items"], json!([]));
}

#[test]
fn undownloaded_parents_are_sorted_and_prevent_stale_current_results() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "old");
    for h in [
        f.header(5, 10, &[1], "middle"),
        f.header(2, 10, &[5], "new"),
    ] {
        f.state.sync.awaiting.insert(h.id.clone(), h);
    }
    let page = f.json(&["search", "old"], 8);
    assert_eq!(page["items"], json!([]));
    assert_eq!(
        page["coverage"]["issues"],
        json!([{"code":"not_downloaded"}])
    );
    assert_eq!(
        f.json(&["show", &id(2)], 3)["error"]["code"],
        "not_downloaded"
    );
}

#[test]
fn cursor_freezes_arrival_order_and_coverage_but_rechecks_visibility() {
    let mut f = Fixture::new();
    for n in 1..=3 {
        f.push(n, n + 10, &[], "searchable");
    }
    f.state.incomplete = true;
    let page = f.json(&["log", "1969-12-31", "--limit", "1"], 8);
    let token = page["next_cursor"].as_str().unwrap();
    let args = ["log", "1969-12-31", "--limit", "1", "--cursor", token];
    f.state.incomplete = false;
    f.push(4, 14, &[], "new arrival");
    let next = f.json(&args, 8);
    assert_eq!(next["items"][0]["ref"], id(2));
    assert!(next.get("overview").is_none());
    assert_eq!(next["coverage"], page["coverage"]);
    let last = f.json(
        &[
            "log",
            "1969-12-31",
            "--limit",
            "1",
            "--cursor",
            next["next_cursor"].as_str().unwrap(),
        ],
        8,
    );
    assert_eq!(last["items"][0]["ref"], id(1));
    assert!(last["next_cursor"].is_null());
    assert!(matches!(
        f.run(&["log", "--cursor", token], true),
        Err(Error::Cursor)
    ));
    f.state.versions[0].detection = Some(model::Detection {
        category: "test".into(),
        line: 1,
    });
    assert!(matches!(f.run(&args, true), Err(Error::Cursor)));
    f.state.versions[0].detection = None;
    f.state.sync.retired.insert(id(11));
    assert!(matches!(f.run(&args, true), Err(Error::Cursor)));
}

#[test]
fn search_cursor_binds_terms_epoch_and_the_original_groups() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "searchable");
    f.push(2, 10, &[1], "searchable\nextra");
    f.push(3, 11, &[], "searchable");
    let first = f.json(&["search", "searchable", "--history", "--limit", "1"], 0);
    let token = first["next_cursor"].as_str().unwrap();
    assert!(!token.contains("searchable"));
    f.push(4, 10, &[2], "searchable\nlate");
    let args = [
        "search",
        "searchable",
        "--history",
        "--limit",
        "1",
        "--cursor",
        token,
    ];
    let next = f.json(&args, 0);
    assert_eq!(next["items"][0]["ref"], id(2));
    assert_eq!(next["items"][0]["first_ref"], id(1));
    assert_eq!(next["items"][0]["version_count"], 2);
    let mut changed = args;
    changed[1] = "other";
    assert!(matches!(f.run(&changed, true), Err(Error::Cursor)));
    f.state.epoch = id(104);
    assert!(matches!(f.run(&args, true), Err(Error::Cursor)));
}

#[test]
fn names_remain_private_and_local_images_have_no_unverified_working_path() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "original");
    f.push(2, 10, &[1], "revised");
    f.push(3, 11, &[], "image");
    f.state.versions[0].h.path = "TEST_WITHHOLD.md".into();
    f.state.versions[2].h.path = "記録/図.png".into();
    f.state.devices.insert(id(101), "TEST_WITHHOLD".into());
    f.state.sync.failed = Some((5000, "TEST_WITHHOLD".into()));
    let page = f.json(&["log"], 0);
    assert_eq!(page["coverage"]["exclusions"], json!(["content_withheld"]));
    assert_eq!(
        page["coverage"]["issues"],
        json!([{"code":"sync_unverified"}])
    );
    assert!(!page.to_string().contains("TEST_WITHHOLD"));
    let image = f.json(&["show", &id(3)], 0);
    assert_eq!(
        image["items"][0]["location"],
        json!({"state":"local","local_path":null})
    );
    assert_eq!(image["items"][0]["kind"], "image");
    let text = f.run(&["show", &id(2)], false).unwrap();
    assert!(!text.stdout.contains("TEST_WITHHOLD") && !text.stdout.contains(&id(1)));
    assert!(!text.stderr.contains("TEST_WITHHOLD"));
}

#[test]
fn candidate_names_are_not_values_or_references() {
    let mut f = Fixture::new();
    f.push(1, 10, &[], "recorded");
    let candidate = model::Candidate {
        private: false,
        id: id(8),
        path: "pending-name.md".into(),
        identity: String::new(),
        digest: model::digest(b"pending"),
        at: 2000,
    };
    f.state.candidates.insert(id(10), vec![candidate]);
    let page = f.json(&["log"], 0);
    assert_eq!(page["coverage"]["exclusions"], json!(["scan_pending"]));
    assert!(!page.to_string().contains("pending-name"));
    assert!(!page.to_string().contains(&id(8)));
}

#[path = "lines.rs"]
mod lines;
