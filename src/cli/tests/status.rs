use super::*;

const NOTE: &str = "パン屋/調査メモ.md";
const REC: &str = "--demo=recorded";
const EDIT: &str = "--demo=unrecorded";

fn status(args: &[&str], code: u8) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    let out = execute(&args);
    assert_eq!(out.code, code);
    assert!(out.stderr.is_empty());
    let value: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["command"], "status");
    assert!(value["coverage"]["issues"].is_array());
    assert!(value.get("text").is_none());
    value
}

fn empty_delivery(page: &Value) {
    for field in ["ref", "local", "cloud", "peers", "attachments"] {
        assert_eq!(page.get(field), Some(&Value::Null), "{field}");
    }
}

#[test]
fn same_size_edit_does_not_reuse_the_sent_version() {
    let before = status(&[EDIT, "status", "r2"], 0);
    assert!(before.get("working_copy").is_none());
    assert_eq!(before["cloud"]["state"], "sent");
    let edited = status(&[EDIT, "status", "--path", NOTE], 0);
    assert_eq!(
        edited["coverage"]["last_cloud_check"],
        "2026-12-29T08:31:00+09:00"
    );
    assert_eq!(edited["path"], NOTE);
    assert_eq!(
        edited["working_copy"],
        json!({"state":"unrecorded","reason":"modified","checked_at":"2026-12-29T09:10:00+09:00","last_recorded_ref":"r2"})
    );
    empty_delivery(&edited);
    let text = execute(&[EDIT, "status", "--path", NOTE]).stdout;
    assert!(
        text.contains("未記録")
            && text.contains("09:10")
            && text.contains("r2")
            && !text.contains("送信済み")
    );
    let old = json_output(&[EDIT, "show", "r2", "--json"], 0);
    let new = json_output(&[REC, "show", "r4", "--json"], 0);
    let old = old["items"][0]["text"].as_str().unwrap();
    let new = new["items"][0]["text"].as_str().unwrap();
    assert_ne!(old, new);
    assert_eq!(old.len(), new.len());
    assert!(!text.contains(old) && !text.contains(new));
}

#[test]
fn recorded_example_keeps_the_four_clocks_and_peer_state_independent() {
    let out = status(&[REC, "status", "--path", "パン屋\\調査メモ.md"], 0);
    assert_eq!(out["ref"], "r4");
    assert_eq!(out["path"], NOTE);
    assert_eq!(
        out["coverage"]["last_cloud_check"],
        "2026-12-29T09:12:00+09:00"
    );
    assert_eq!(
        out["working_copy"],
        json!({"state":"matched","checked_at":"2026-12-29T09:13:00+09:00","last_recorded_ref":"r4"})
    );
    assert_eq!(
        out["local"],
        json!({"device":"ノートPC","state":"saved","at":"2026-12-29T09:10:00+09:00"})
    );
    assert_eq!(
        out["cloud"],
        json!({"state":"sent","at":"2026-12-29T09:12:00+09:00"})
    );
    assert_eq!(
        out["peers"],
        json!([{"device":"自宅","scope":"excluded","scope_at":"2026-12-29T08:31:00+09:00","state":"unconfirmed","at":null}])
    );
    assert_eq!(out["attachments"], json!([]));
    let text = execute(&[REC, "status", "--path", NOTE]).stdout;
    for part in [
        "一致",
        "r4",
        "09:10",
        "09:13",
        "09:12",
        "送信済み",
        "自宅",
        "対象外",
        "08:31",
        "受信は未確認",
    ] {
        assert!(text.contains(part), "{part}");
    }
    let old = status(&[REC, "status", "r2"], 0);
    assert_eq!(old["ref"], "r2");
    assert!(old.get("working_copy").is_none() && !old.to_string().contains("r4"));
}

#[test]
fn history_conflict_and_missing_media_use_the_existing_records() {
    let current = status(&["--demo", "status", "--path", "作業中.md"], 0);
    assert_eq!(current["ref"], "v25");
    assert_eq!(status(&["--demo", "status", "r2"], 0)["ref"], "r2");
    let old = status(&["--demo=history", "status", "--path", "通販/調査.md"], 0);
    assert_eq!(old["ref"], "r1");
    let deletion = status(
        &["--demo=history", "status", "--path", "記録/引き渡し.md"],
        0,
    );
    assert_eq!(deletion["ref"], "d3");
    assert_eq!(deletion["working_copy"]["reason"], "deleted");
    let conflict = status(&["--demo=conflict", "status", "--path", "航路/観測.md"], 0);
    empty_delivery(&conflict);
    assert_eq!(conflict["working_copy"]["state"], "conflict");
    assert_eq!(
        conflict["working_copy"]["current_refs"],
        json!(["c1", "c2"])
    );
    let summary = status(&["--demo=conflict", "status"], 0);
    assert_eq!(
        summary["conflicts"][0]["conflict_id"],
        conflict["working_copy"]["conflict_id"]
    );
    let image = status(&["--demo", "status", "--path", "別件/1.png"], 1);
    empty_delivery(&image);
    assert_eq!(image["working_copy"]["reason"], "not_downloaded");
    assert_eq!(
        status(&["--demo", "status", "x1"], 0)["local"]["state"],
        "not_downloaded"
    );
}

#[test]
fn unknown_paths_holds_and_retryable_observations_are_distinct() {
    for (path, reason, code) in [
        ("保存中.md", "resaving", 1),
        ("置換.md", "identity_unknown", 1),
        ("書込中.md", "write_in_doubt", 1),
        ("拒否.md", "access_denied", 4),
        ("未確認.md", "unavailable", 1),
        ("判定失敗.md", "scan_failed", 1),
    ] {
        let page = status(&[EDIT, "status", "--path", &format!("パン屋/{path}")], code);
        assert_eq!(page["working_copy"]["state"], "unverifiable");
        assert_eq!(page["working_copy"]["reason"], reason);
        assert_eq!(
            page["error"]["code"],
            if code == 4 {
                "access_denied"
            } else {
                "io_error"
            }
        );
        empty_delivery(&page);
    }
    for (path, reason) in [("新規.md", "created"), ("消失.md", "deleted")] {
        let page = status(&[EDIT, "status", "--path", &format!("パン屋/{path}")], 0);
        assert_eq!(page["working_copy"]["state"], "unrecorded");
        assert_eq!(page["working_copy"]["reason"], reason);
        empty_delivery(&page);
    }
    let missing = status(&[EDIT, "status", "--path", "未知/ファイル.md"], 3);
    assert_eq!(missing["error"]["code"], "path_not_found");
    assert!(!missing.to_string().contains("未知"));
}

#[test]
fn summary_never_claims_a_disk_match_and_preserves_unknown_capacity() {
    let out = status(&[EDIT, "status"], 0);
    for key in ["working_copy", "local", "cloud", "ref", "attachments"] {
        assert!(out.get(key).is_none());
    }
    for reason in ["identity_unknown", "write_in_doubt"] {
        assert!(
            out["holds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["reason"] == reason
                    && h["hold_id"].is_string()
                    && h["next_step"].is_string())
        );
    }
    let partial = status(&["--demo=partial", "status"], 0);
    for field in ["pending", "quarantines", "recording_failures", "next_steps"] {
        assert!(!partial[field].as_array().unwrap().is_empty());
    }
    assert_eq!(partial["storage"]["local"]["available_bytes"], 0);
    for field in [
        "used_bytes",
        "history_bytes",
        "available_bytes",
        "reclaimable_bytes",
    ] {
        assert_eq!(partial["storage"]["cloud"].get(field), Some(&Value::Null));
        assert!(partial["storage"]["local"][field].is_u64());
    }
    let summary = execute(&["--demo", "status"]).stdout;
    assert!(!summary.contains("すべて送信済み") && !summary.contains("くるみパン"));
    assert!(summary.contains("未確認"));
}

#[test]
fn scan_notices_and_attachment_status_do_not_disclose_unapproved_metadata() {
    let waiting = status(&[REC, "status", "--path", "パン屋/資料.png"], 0);
    assert_eq!(waiting["ref"], "r5");
    assert_eq!(waiting["cloud"]["state"], "held");
    assert_eq!(waiting["working_copy"]["state"], "matched");
    assert!(!waiting.to_string().contains("資料.png"));
    let note = status(&[REC, "status", "a1"], 0);
    assert_eq!(note["attachments"][0]["ref"], "a2");
    assert_eq!(note["attachments"][0]["cloud"]["state"], "pending");
    for demo in ["--demo=withheld", "--demo=pending", "--demo=partial"] {
        for args in [vec![demo, "status"], vec![demo, "status", "s1"]] {
            let page = status(&args, 0);
            let plain = execute(&args);
            for marker in ["灯台のしおり", "浜辺端末", "内海", "波音.md", "余白を確認"]
            {
                assert!(!page.to_string().contains(marker));
                assert!(!format!("{}{}", plain.stdout, plain.stderr).contains(marker));
            }
        }
        assert_eq!(status(&[demo, "status", "s1"], 0)["cloud"]["state"], "held");
    }
    assert_eq!(
        status(
            &["--demo=withheld", "status", "--path", "編集/レイアウト.md"],
            0
        )["ref"],
        "s2"
    );
}

#[test]
fn status_rejects_untrusted_arguments_and_obeys_lock_and_demo_boundaries() {
    for args in [
        vec!["status", "--path", "未許可"],
        vec!["--demo", "status", "--path", ""],
        vec!["--demo", "status", "--path", "../未許可"],
        vec!["--demo", "status", "--path", "C:\\未許可"],
        vec!["--demo", "status", "r2", "--path", "未許可"],
        vec!["--demo=locked", "status", "未許可", "--demo"],
        vec!["--demo", "status", "未許可", "r2"],
    ] {
        let out = status(&args, 2);
        assert_eq!(out["error"]["code"], "invalid_argument");
        assert!(!out.to_string().contains("未許可"));
    }
    for args in [
        vec!["--demo=locked", "status"],
        vec!["--demo=locked", "status", "r2"],
        vec!["--demo=locked", "status", "--path", "未許可"],
    ] {
        let out = status(&args, 4);
        assert_eq!(out["error"]["code"], "vault_locked");
        assert!(!out.to_string().contains("未許可"));
    }
}

#[test]
fn renamed_hidden_path_is_indistinguishable_from_an_unknown_path() {
    for demo in ["--demo=withheld", "--demo=partial"] {
        for json in [false, true] {
            let check = |path| {
                let mut args = vec![demo, "status", "--path", path];
                if json {
                    args.push("--json");
                }
                execute(&args)
            };
            let old = check("内海/波音.md");
            let unknown = check("未知/見当たらない.md");
            assert_eq!(old.code, 3);
            assert_eq!(
                (old.code, &old.stdout, &old.stderr),
                (unknown.code, &unknown.stdout, &unknown.stderr)
            );
            assert!(format!("{}{}", old.stdout, old.stderr).contains("path_not_found"));
        }
    }
    let waiting = status(&["--demo=pending", "status", "--path", "内海/波音.md"], 0);
    assert_eq!(waiting["scan"]["state"], "pending");
    assert_eq!(waiting["cloud"]["state"], "held");
    assert!(waiting["path"].is_null());
    assert!(!waiting.to_string().contains("内海"));
}

#[test]
fn a_later_exclusion_keeps_the_earlier_receipt_for_the_note_only() {
    let note = status(&[REC, "status", "a1"], 0);
    let image = status(&[REC, "status", "--path", "図版/見本.png"], 0);
    assert_eq!(
        note["peers"],
        json!([{
            "device":"作業室","scope":"excluded","scope_at":"2026-12-29T09:08:00+09:00",
            "state":"received","at":"2026-12-29T09:03:00+09:00"
        }])
    );
    assert_eq!(
        image["peers"],
        json!([{
            "device":"作業室","scope":"unknown","scope_at":null,
            "state":"unconfirmed","at":null
        }])
    );
    let attached = &note["attachments"][0];
    assert_eq!(attached["ref"], "a2");
    assert_eq!(attached["peers"], image["peers"]);
    assert_eq!(attached["cloud"], image["cloud"]);
    assert_eq!(attached["cloud"]["state"], "pending");
    let output = execute(&[REC, "status", "--path", "図版/案内.md"]);
    let (main, attachment) = output.stdout.split_once("添付  a2").unwrap();
    for part in ["作業室", "対象外", "09:08", "受信確認", "09:03"] {
        assert!(main.contains(part), "{part}");
        if part != "作業室" {
            assert!(!attachment.contains(part), "{part}");
        }
    }
    for part in ["作業室", "設定は未確認", "受信は未確認", "送信待ち"] {
        assert!(attachment.contains(part), "{part}");
    }
    for id in ["r4", "r5"] {
        assert!(
            !status(&[REC, "status", id], 0)
                .to_string()
                .contains("作業室")
        );
    }
}

fn sync_overview(demo: &str, success: &str, checked: &str, stop: Option<(&str, &str)>) -> Value {
    let value = status(&[demo, "status"], 0);
    let time = |s: &str| format!("2026-12-29T{s}:00+09:00");
    assert_eq!(value["last_sync_success"], time(success));
    assert_eq!(value["coverage"]["last_cloud_check"], time(checked));
    let expected = stop.map(|(reason, at)| json!({"reason":reason, "at":time(at)}));
    assert_eq!(
        value.get("sync_stop"),
        Some(&expected.unwrap_or(Value::Null))
    );
    let plain = execute(&[demo, "status"]);
    assert_eq!(plain.code, 0);
    assert!(
        plain
            .stdout
            .lines()
            .any(|s| s.contains("同期") && s.contains("成功") && s.contains(success))
    );
    assert!(
        plain
            .stdout
            .lines()
            .any(|s| s.contains("最終照合") && s.contains(checked))
    );
    for marker in ["パン屋/", "図版/", "作業中.md", "注文画面", "見本.png"] {
        assert!(!plain.stdout.contains(marker) && !value.to_string().contains(marker));
    }
    if let Some((reason, at)) = stop {
        let (cause, first, second) = match reason {
            "auth_expired" => ("認証切れ", "再認証", "照合を再試行"),
            "cloud_full" => (
                "クラウド容量不足",
                "クラウドの空き容量を確保",
                "送信を再試行",
            ),
            _ => unreachable!(),
        };
        assert!(
            plain
                .stdout
                .lines()
                .any(|s| s.contains(cause) && s.contains(at))
        );
        let steps = value["next_steps"].as_array().unwrap();
        for (index, phrase) in [first, second].iter().enumerate() {
            assert!(steps[index].as_str().unwrap().contains(phrase));
            assert_eq!(plain.stdout.matches(phrase).count(), 1);
        }
        assert!(plain.stdout.find(first) < plain.stdout.find(second));
    }
    value
}

#[test]
fn sync_auth_expiry_keeps_the_last_cloud_check_and_issue() {
    let page = sync_overview(
        "--demo=unverified",
        "08:30",
        "08:31",
        Some(("auth_expired", "08:45")),
    );
    assert_eq!(
        page["coverage"]["issues"],
        json!([{"code":"sync_unverified"}])
    );
}

#[test]
fn sync_quota_preserves_saved_and_pending_items_and_prioritizes_free_space() {
    let quota = "--demo=quota";
    let page = sync_overview(quota, "08:31", "09:12", Some(("cloud_full", "09:13")));
    assert_eq!(page["storage"]["cloud"]["available_bytes"], 0);
    assert!(page["storage"]["local"]["available_bytes"].is_null());
    assert_eq!(page["pending"], json!(["a2"]));
    for (id, state) in [("r4", "sent"), ("a2", "pending")] {
        let version = status(&[quota, "status", id], 0);
        assert_eq!(version["cloud"]["state"], state);
        assert_eq!(version, status(&[REC, "status", id], 0));
        assert!(version.get("sync_stop").is_none() && version.get("last_sync_success").is_none());
    }
    let path = status(&[quota, "status", "--path", NOTE], 0);
    assert_eq!(path, status(&[REC, "status", "--path", NOTE], 0));
    assert!(path.get("sync_stop").is_none() && path.get("last_sync_success").is_none());
}

#[test]
fn sync_unknown_is_explicit_only_in_an_unlocked_overview() {
    let recorded = sync_overview(REC, "08:31", "09:12", None);
    assert_eq!(recorded["pending"], json!(["a2"]));
    for demo in [
        "--demo",
        EDIT,
        "--demo=history",
        "--demo=partial",
        "--demo=withheld",
        "--demo=pending",
        "--demo=conflict",
        "--demo=missing",
    ] {
        let summary = status(&[demo, "status"], 0);
        for key in ["last_sync_success", "sync_stop"] {
            assert_eq!(summary.get(key), Some(&Value::Null), "{demo} {key}");
        }
        let plain = execute(&[demo, "status"]).stdout;
        assert!(
            plain
                .lines()
                .any(|l| l.contains("同期") && l.contains("成功") && l.contains("未確認"))
        );
        assert!(!plain.contains("認証切れ") && !plain.contains("クラウド容量不足"));
    }
    let locked = status(&["--demo=locked", "status"], 4);
    assert!(locked.get("sync_stop").is_none() && locked.get("last_sync_success").is_none());
}

#[test]
fn sync_stop_with_an_unknown_time_is_not_an_unknown_cause() {
    use kakikake::query::{Reader, SyncStop, SyncStopReason};
    let mut reader = Reader::default();
    reader.set_sync_stop(Some(SyncStop {
        reason: SyncStopReason::AuthExpired,
        at: None,
    }));
    let render = |json| output::status::overview(reader.status(), json).stdout;
    let summary: Value = serde_json::from_str(&render(true)).unwrap();
    assert_eq!(
        summary["sync_stop"],
        json!({"reason":"auth_expired","at":null})
    );
    assert!(
        render(false)
            .lines()
            .any(|s| s.contains("認証切れ") && s.contains("未確認"))
    );
}
