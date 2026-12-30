use super::*;
use crate::history::{ParentEdge, Version};
use crate::policy::ScanState::{self, *};
use jiff::{Timestamp, Zoned, tz::TimeZone};
use std::collections::BTreeSet;

mod search_tests;
mod status_tests;

fn id(n: u32) -> VersionId {
    VersionId(u128::from(n).to_be_bytes())
}

fn time(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn now() -> Zoned {
    time("2026-12-29T09:00+09:00").to_zoned(TimeZone::fixed(jiff::tz::offset(9)))
}

fn yesterday() -> LogQuery {
    LogQuery {
        day: Day::Yesterday,
        ..Default::default()
    }
}

fn record(file: u32, at: Timestamp, text: &str) -> Record {
    Record {
        file: FileId(u128::from(file).to_be_bytes()),
        source: Source {
            path: format!("仕事/{file}.md"),
            device: "自宅".into(),
            saved_at: None,
            recorded_at: at,
            received_at: None,
        },
        change: Change::Created,
        body: Body::Text(text.into()),
        attachments: vec![],
    }
}

fn version(n: u32, parent: Option<u32>, policy: ScanState) -> Version {
    Version {
        id: id(n),
        policy,
        parents: parent
            .into_iter()
            .map(|p| (id(p), ParentEdge::Direct))
            .collect(),
    }
}

fn insert(reader: &mut Reader, n: u32, parent: Option<u32>, policy: ScanState, mut r: Record) {
    if parent.is_some() {
        r.change = Change::Modified;
    }
    reader.insert(version(n, parent, policy), r).unwrap();
}

fn log_ids(page: &LogPage<'_>) -> Vec<VersionId> {
    page.items.iter().map(|i| i.item.id).collect()
}

fn example() -> Timestamp {
    time("2026-12-28T17:10+09:00")
}

#[test]
fn all_1026_versions_once_with_one_overview_and_original_on_page_52() {
    let mut reader = Reader::default();
    insert(
        &mut reader,
        0,
        None,
        Allowed,
        record(1, example(), "見出し\n上書き前の一行"),
    );
    for n in 1..=25 {
        let at = time(&format!("2026-12-28T17:{}+09:00", 20 + n));
        insert(
            &mut reader,
            n,
            Some(n - 1),
            Allowed,
            record(1, at, &format!("レビュー{n}")),
        );
    }
    for n in 1..=1000 {
        let at = time(&format!("2026-12-28T18:{:02}+09:00", (n - 1) * 60 / 1000));
        insert(
            &mut reader,
            25 + n,
            None,
            Allowed,
            record(1 + n, at, "別件"),
        );
    }
    let mut cursor = None;
    let mut seen = BTreeSet::new();
    for page in 1..=52 {
        let response = reader.log(&yesterday(), &now(), cursor);
        assert_eq!(response.exit_code(), 0);
        let data = response.data;
        let ids = log_ids(&data);
        let end = 1026u32 - (page - 1) * 20;
        assert_eq!(
            ids,
            (end.saturating_sub(20)..end).map(id).collect::<Vec<_>>()
        );
        assert!(ids.into_iter().all(|id| seen.insert(id)));
        if page == 1 {
            let overview = data.overview.unwrap();
            assert_eq!(overview.len(), 2);
            assert_eq!((overview[0].hour.hour(), overview[0].count), (17, 26));
            assert_eq!(overview[0].samples.len(), 1);
            assert_eq!(overview[0].samples[0].id, id(25));
            assert_eq!((overview[1].hour.hour(), overview[1].count), (18, 1000));
            assert_eq!(
                overview[1].samples.iter().map(|s| s.id).collect::<Vec<_>>(),
                [id(1023), id(1024), id(1025)]
            );
        } else {
            assert!(data.overview.is_none());
        }
        cursor = data.next_cursor;
        assert_eq!(cursor.is_some(), page < 52);
    }
    assert_eq!(seen.len(), 1026);
    let result = reader.show(Show::Lines(id(0), 2..=2));
    assert_eq!(result.data[0].text, Some("上書き前の一行"));
    assert_eq!(result.data[0].item.source.time(), example());
    assert_eq!(result.data[0].next_refs, [id(1)]);
}

fn small_reader() -> Reader {
    let mut reader = Reader::default();
    for n in [3, 1, 2] {
        insert(&mut reader, n, None, Allowed, record(n, example(), "本文"));
    }
    reader
}

fn limited() -> LogQuery {
    LogQuery {
        limit: 1,
        ..yesterday()
    }
}

#[test]
fn cursor_pins_targets_dates_and_current_refs_even_after_a_late_child() {
    let mut reader = small_reader();
    let first = reader.log(&limited(), &now(), None).data;
    assert_eq!(log_ids(&first), [id(3)]);
    let cursor = first.next_cursor.unwrap();
    let range = first.range;
    insert(
        &mut reader,
        4,
        Some(2),
        Allowed,
        record(2, example(), "遅着"),
    );
    let second = reader
        .log(&limited(), &now().tomorrow().unwrap(), Some(cursor))
        .data;
    assert_eq!(second.range, range);
    assert_eq!(log_ids(&second), [id(2)]);
    assert_eq!(second.items[0].item.current_refs, [id(2)]);
    let next = second.next_cursor;
    let third = reader.log(&limited(), &now(), next).data;
    assert_eq!(log_ids(&third), [id(1)]);
    assert!(third.next_cursor.is_none());
    assert_eq!(log_ids(&reader.log(&limited(), &now(), None).data), [id(4)]);
}

#[test]
fn hidden_correction_denies_both_comparisons_without_leaking_related_data() {
    let mut reader = Reader::default();
    insert(&mut reader, 1, None, Allowed, record(1, example(), "最初"));
    let mut hidden = record(1, example(), "非表示の原文");
    hidden.source.path = "非表示の名前".into();
    insert(&mut reader, 2, Some(1), Held, hidden);
    let initial = reader.show(Show::One(id(1)));
    assert_eq!(initial.data.len(), 1);
    assert!(initial.data[0].item.current_refs.is_empty());
    assert!(initial.data[0].next_refs.is_empty());
    assert_eq!(
        reader
            .show(Show::Compare(id(1), Compare::Current))
            .exit_code(),
        4
    );
    insert(
        &mut reader,
        3,
        Some(2),
        Allowed,
        record(1, example(), "修正済み"),
    );
    let log = reader.log(&yesterday(), &now(), None);
    assert_eq!(log_ids(&log.data), [id(1), id(3)]);
    assert!(log.data.items[1].excerpt.is_none());
    assert_eq!(log.data.overview.unwrap()[0].count, 2);
    assert_eq!(
        log.coverage.exclusions,
        BTreeSet::from([Reason::ContentWithheld])
    );
    for [a, b] in [[2, 3], [3, 2]] {
        let result = reader.show(Show::Compare(id(a), Compare::Version(id(b))));
        assert_eq!(result.exit_code(), 4);
        assert!(result.data.is_empty());
    }
    let result = reader.show(Show::Many(&[id(3), id(2), id(1)]));
    assert_eq!(result.exit_code(), 8);
    assert_eq!(result.coverage.issues[0].request_index, Some(1));
    assert_eq!(result.data[0].text, Some("修正済み"));
    assert!(result.data[0].previous_refs.is_empty());
    assert_eq!(result.data[1].item.id, id(1));
}

#[test]
fn saved_then_recorded_time_define_the_local_day_and_received_time_does_not() {
    let mut r = Reader::default();
    let midnight = time("2026-12-29T00:00+09:00");
    let saved = time("2026-12-28T23:59:58+09:00");
    let recorded = time("2026-12-29T00:00:03+09:00");
    let received = time("2026-12-29T08:00+09:00");
    for (n, stamp) in [(1, Some(saved)), (2, None)] {
        let mut row = record(n, recorded, "内容");
        row.source.saved_at = stamp;
        row.source.received_at = Some(received);
        insert(&mut r, n, None, Allowed, row);
    }
    insert(&mut r, 3, None, Allowed, record(3, midnight, "午前0時"));
    insert(
        &mut r,
        4,
        None,
        Allowed,
        record(4, time("2026-12-28T00:00+09:00"), "前日開始"),
    );
    let page = r.log(&yesterday(), &now(), None).data;
    assert_eq!(log_ids(&page), [id(4), id(1)]);
    let range = page.range.unwrap();
    assert_eq!(range.start.timestamp(), time("2026-12-28T00:00+09:00"));
    assert_eq!(range.end.timestamp(), midnight);
    let source = page.items[1].item.source;
    assert_eq!(
        (source.time(), source.recorded_at, source.received_at),
        (saved, recorded, Some(received))
    );
    let today = LogQuery {
        day: Day::Today,
        ..Default::default()
    };
    assert_eq!(log_ids(&r.log(&today, &now(), None).data), [id(3), id(2)]);
    let utc = now().timestamp().to_zoned(TimeZone::UTC);
    assert_eq!(
        log_ids(&r.log(&yesterday(), &utc, None).data),
        [id(1), id(3), id(2)]
    );
}

#[test]
fn fall_back_hour_is_grouped_by_local_hour_and_offset() {
    let zone = TimeZone::get("America/New_York").unwrap();
    let when = time("2026-11-02T12:00Z").to_zoned(zone);
    let mut r = Reader::default();
    for (n, stamp) in [(1, "2026-11-01T01:30-04:00"), (2, "2026-11-01T01:30-05:00")] {
        insert(&mut r, n, None, Allowed, record(n, time(stamp), "変更"));
    }
    let q = LogQuery {
        day: Day::Date("2026-11-01".parse().unwrap()),
        ..Default::default()
    };
    let page = r.log(&q, &when, None).data;
    let range = page.range.unwrap();
    assert_eq!(
        range.end.timestamp().as_second() - range.start.timestamp().as_second(),
        25 * 3600
    );
    let overview = page.overview.unwrap();
    assert_eq!(overview.len(), 2);
    assert_eq!((overview[0].hour.hour(), overview[1].hour.hour()), (1, 1));
    assert_ne!(overview[0].hour.offset(), overview[1].hour.offset());
}

#[test]
fn spring_forward_day_uses_both_local_midnights() {
    let zone = TimeZone::get("America/New_York").unwrap();
    let when = time("2026-03-09T12:00Z").to_zoned(zone);
    let mut r = Reader::default();
    for (n, stamp) in [
        (1, "2026-03-07T23:59:59-05:00"),
        (2, "2026-03-08T00:00-05:00"),
        (3, "2026-03-08T01:59:59-05:00"),
        (4, "2026-03-08T03:00-04:00"),
        (5, "2026-03-08T23:59:59-04:00"),
        (6, "2026-03-09T00:00-04:00"),
    ] {
        insert(&mut r, n, None, Allowed, record(n, time(stamp), "変更"));
    }
    let page = r.log(&yesterday(), &when, None).data;
    assert_eq!(log_ids(&page), [id(2), id(3), id(4), id(5)]);
    let range = page.range.unwrap();
    assert_eq!(range.start.timestamp(), time("2026-03-08T05:00Z"));
    assert_eq!(range.end.timestamp(), time("2026-03-09T04:00Z"));
    let hours = page.overview.unwrap();
    assert_eq!(
        hours.iter().map(|h| h.hour.hour()).collect::<Vec<_>>(),
        [0, 1, 3, 23]
    );
}

#[test]
fn last_active_day_respects_filters_and_never_fills_empty_yesterday() {
    let mut r = Reader::default();
    let mut earlier = record(1, time("2026-12-27T18:00+09:00"), "以前");
    earlier.source.path = "旧名/下/作業.md".into();
    insert(&mut r, 1, None, Allowed, earlier);
    insert(
        &mut r,
        2,
        Some(1),
        Allowed,
        record(1, now().timestamp(), "今日"),
    );
    insert(&mut r, 3, None, Held, record(3, example(), "非表示"));
    let page = r.log(&yesterday(), &now(), None);
    assert_eq!(page.exit_code(), 0);
    assert!(page.data.items.is_empty());
    assert!(page.data.overview.unwrap().is_empty());
    let mut other = record(4, example(), "別のフォルダ");
    other.source.path = "旧名別/作業.md".into();
    insert(&mut r, 4, None, Allowed, other);
    let q = LogQuery {
        day: Day::LastActiveDay,
        path: Some("旧名".into()),
        ..Default::default()
    };
    let page = r.log(&q, &now(), None).data;
    assert_eq!(log_ids(&page), [id(1)]);
    assert_eq!(page.range.unwrap().start.date().day(), 27);
    assert_eq!(page.overview.unwrap()[0].samples[0].path, "旧名/下/作業.md");
    let q = LogQuery {
        file: Some(id(2)),
        ..Default::default()
    };
    let recent = r.log(&q, &now(), None).data;
    assert_eq!(log_ids(&recent), [id(1), id(2)]);
    assert!(recent.overview.is_none() && recent.range.is_none());
}

#[test]
fn filters_intersect_and_before_uses_id_to_break_ties() {
    let mut r = small_reader();
    let mut other = record(1, example(), "別PC");
    other.source.device = "外出先".into();
    insert(&mut r, 4, Some(1), Allowed, other);
    insert(&mut r, 5, Some(4), Allowed, record(1, example(), "続き"));
    let q = LogQuery {
        before: Some(id(5)),
        file: Some(id(4)),
        path: Some("仕事\\".into()),
        device: Some("自宅".into()),
        ..yesterday()
    };
    assert_eq!(log_ids(&r.log(&q, &now(), None).data), [id(1)]);
    let q = LogQuery {
        before: Some(id(3)),
        ..Default::default()
    };
    assert_eq!(log_ids(&r.log(&q, &now(), None).data), [id(1), id(2)]);
    r.set_policy(id(3), Pending).unwrap();
    assert_eq!(
        r.log(&q, &now(), None).error,
        Some(QueryError::ContentWithheld)
    );
    let invalid = LogQuery {
        limit: 0,
        ..Default::default()
    };
    assert_eq!(
        r.log(&invalid, &now(), None).error,
        Some(QueryError::InvalidArgument)
    );
}

fn first_cursor(reader: &mut Reader) -> Cursor {
    reader
        .log(&limited(), &now(), None)
        .data
        .next_cursor
        .unwrap()
}

#[test]
fn invalid_changed_replayed_and_evicted_cursors_return_no_items() {
    let mut reader = small_reader();
    let key = first_cursor(&mut reader);
    let other = first_cursor(&mut reader);
    assert!(key != other);
    let mut bad_key = key;
    bad_key.0[1] ^= 1;
    let changed = LogQuery {
        device: Some("自宅".into()),
        ..limited()
    };
    for (query, token) in [(limited(), bad_key), (changed, key), (yesterday(), key)] {
        let result = reader.log(&query, &now(), Some(token));
        assert_eq!(result.error, Some(QueryError::InvalidCursor));
        assert_eq!(result.exit_code(), 2);
        assert!(result.data.items.is_empty());
    }
    let utc = now().timestamp().to_zoned(TimeZone::UTC);
    assert_eq!(
        reader.log(&limited(), &utc, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(reader.log(&limited(), &now(), Some(key)).exit_code(), 0);
    assert_eq!(reader.log(&limited(), &now(), Some(key)).exit_code(), 2);
    for _ in 0..32 {
        first_cursor(&mut reader);
    }
    assert_eq!(
        reader.log(&limited(), &now(), Some(other)).error,
        Some(QueryError::InvalidCursor)
    );
}

#[test]
fn revoke_prune_and_lock_invalidate_old_pages_even_after_reopening() {
    let mut r = small_reader();
    let key = first_cursor(&mut r);
    r.set_policy(id(2), Pending).unwrap();
    assert_eq!(
        r.log(&limited(), &now(), Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(
        r.show(Show::One(id(2))).error,
        Some(QueryError::ContentWithheld)
    );
    r.set_policy(id(2), Allowed).unwrap();
    assert_eq!(r.show(Show::One(id(2))).data[0].text, Some("本文"));
    let key = first_cursor(&mut r);
    r.prune(id(2)).unwrap();
    assert_eq!(
        r.log(&limited(), &now(), Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(
        r.show(Show::One(id(2))).error,
        Some(QueryError::HistoryPruned)
    );
    let key = first_cursor(&mut r);
    r.set_locked(true);
    assert_eq!(
        r.log(&limited(), &now(), None).error,
        Some(QueryError::VaultLocked)
    );
    assert_eq!(
        r.show(Show::One(id(1))).error,
        Some(QueryError::VaultLocked)
    );
    r.set_locked(false);
    assert_eq!(
        r.log(&limited(), &now(), Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
}

#[test]
fn vault_ids_are_unique_and_invalid_parents_leave_heads_intact() {
    let mut r = small_reader();
    let result = r.insert(version(1, None, Held), record(4, example(), "別ファイル"));
    assert_eq!(result, Err(HistoryError::DuplicateVersion));
    let mut child = version(4, Some(1), Allowed);
    child.parents.insert(id(2), ParentEdge::Direct);
    assert_eq!(
        r.insert(child, record(1, example(), "別ファイルの親")),
        Err(HistoryError::MissingParent)
    );
    let original = r.show(Show::One(id(1)));
    assert_eq!(original.data[0].text, Some("本文"));
    assert_eq!(original.data[0].item.current_refs, [id(1)]);
    assert_eq!(
        r.show(Show::One(id(4))).error,
        Some(QueryError::RefNotFound)
    );
}

#[test]
fn coverage_separates_exclusions_failures_and_missing_sync_without_hidden_counts() {
    let mut r = Reader::default();
    for (n, policy) in [(1, Held), (2, Pending), (3, Held), (4, Allowed)] {
        let mut row = record(n, example(), "非表示");
        row.source.path = "制限/非表示".into();
        insert(&mut r, n, None, policy, row);
    }
    r.prune(id(4)).unwrap();
    r.set_sync_status(Some(example()), true);
    for folder in ["制限", "存在しない"] {
        let q = LogQuery {
            path: Some(folder.into()),
            ..yesterday()
        };
        let response = r.log(&q, &now(), None);
        assert_eq!(response.exit_code(), 0);
        assert!(response.data.items.is_empty() && response.data.overview.unwrap().is_empty());
        assert_eq!(response.coverage.last_cloud_check, Some(example()));
        let mut excluded = BTreeSet::from([Reason::ScanPending, Reason::ContentWithheld]);
        if folder == "制限" {
            excluded.insert(Reason::HistoryPruned);
        }
        assert_eq!(response.coverage.exclusions, excluded);
        assert_eq!(
            response.coverage.issues,
            [Issue {
                code: Reason::SyncUnverified,
                request_index: None
            }]
        );
    }
    insert(&mut r, 5, None, Failed, record(5, example(), "判定失敗"));
    let response = r.log(&yesterday(), &now(), None);
    assert_eq!(response.exit_code(), 8);
    assert!(response.data.items.is_empty());
    assert_eq!(response.coverage.issues.len(), 2);
    assert!(response.coverage.issues.contains(&Issue {
        code: Reason::Unreadable,
        request_index: None
    }));
    assert_eq!(r.show(Show::One(id(5))).error, Some(QueryError::IoError));
    assert_eq!(
        r.show(Show::One(id(2)))
            .coverage
            .issues
            .last()
            .unwrap()
            .code,
        Reason::ScanPending
    );
}

#[test]
fn missing_source_does_not_infer_a_remote_cause_or_fall_back_to_an_old_head() {
    let mut r = Reader::default();
    r.set_sync_status(None, true);
    assert_eq!(
        r.show(Show::One(id(99))).error,
        Some(QueryError::RefNotFound)
    );
    let empty = r.log(&yesterday(), &now(), None);
    assert_eq!(empty.exit_code(), 0);
    assert_eq!(empty.coverage.issues.len(), 1);
    assert_eq!(empty.coverage.issues[0].code, Reason::SyncUnverified);
    insert(&mut r, 1, None, Allowed, record(1, example(), "古い"));
    let mut missing = record(1, example(), "");
    missing.body = Body::NotDownloaded;
    insert(&mut r, 2, Some(1), Allowed, missing);
    assert_eq!(
        r.show(Show::One(id(2))).error,
        Some(QueryError::NotDownloaded)
    );
    let row = r.show(Show::One(id(1))).data.pop().unwrap();
    assert!(row.item.current_refs.is_empty() && row.next_refs.is_empty());
    assert_eq!(
        r.show(Show::Compare(id(1), Compare::Current)).error,
        Some(QueryError::NotDownloaded)
    );
}

#[test]
fn show_lines_keeps_source_line_numbers_and_internal_line_endings() {
    let mut r = Reader::default();
    let text = "最初\r\n\r\n三行目\r\n四行目\r\n";
    insert(&mut r, 1, None, Allowed, record(1, example(), text));
    assert_eq!(r.show(Show::One(id(1))).data[0].text, Some(text));
    let rows = r.show(Show::Lines(id(1), 2..=3));
    let row = &rows.data[0];
    assert_eq!(
        (row.text, row.start_line, row.next_line),
        (Some("\r\n三行目"), 2, Some(4))
    );
    let rest = r.show(Show::Lines(id(1), 4..=usize::MAX));
    assert_eq!(
        (rest.data[0].text, rest.data[0].next_line),
        (Some("四行目"), None)
    );
    for (start, end) in [(0, 1), (3, 2), (5, 5)] {
        assert_eq!(
            r.show(Show::Lines(id(1), start..=end)).error,
            Some(QueryError::InvalidArgument)
        );
    }
    assert_eq!(r.show(Show::Many(&[])).exit_code(), 2);
}

fn assert_excerpt(old: &str, new: &str, expected: Option<(&str, bool)>) {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), old));
    insert(&mut r, 2, Some(1), Allowed, record(1, example(), new));
    let page = r.log(&yesterday(), &now(), None).data;
    assert_eq!(log_ids(&page), [id(1), id(2)]);
    let actual = page.items[1].excerpt.as_ref().map(|e| (e.text, e.removed));
    assert_eq!(actual, expected, "{old:?} -> {new:?}");
    let shown = r.show(Show::Many(&[id(1), id(2)]));
    assert_eq!(shown.data[0].text, Some(old));
    assert_eq!(shown.data[1].text, Some(new));
}

#[test]
fn excerpt_finds_append_after_unterminated_line() {
    assert_excerpt("離れた二稿", "離れた二稿\n補記", Some(("補記", false)));
}

#[test]
fn excerpt_finds_crlf_append_and_preserves_whitespace() {
    assert_excerpt("起案", "起案\r\n追記", Some(("追記", false)));
    assert_excerpt("起案", "  起案", Some(("  起案", false)));
    assert_excerpt(
        "見出し\n旧稿",
        "見出し\r\n\t 新稿  \r\n",
        Some(("\t 新稿  ", false)),
    );
}

#[test]
fn excerpt_ignores_line_ending_changes_only() {
    assert_excerpt("", "\r\n", None);
    assert_excerpt("起案", "起案\n", None);
    assert_excerpt("起案\r\n", "起案", None);
    assert_excerpt("一\n二\n", "一\r\n二\r\n", None);
}

#[test]
fn excerpt_reports_removed_last_line_without_repeating_retained_line() {
    assert_excerpt("起案\r\n  補記", "起案", Some(("  補記", true)));
}

#[test]
fn direct_excerpt_and_conflicted_current_only_use_authorized_branches() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "原文\n"));
    insert(
        &mut r,
        2,
        Some(1),
        Pending,
        record(1, example(), "判定待ち"),
    );
    insert(
        &mut r,
        3,
        Some(1),
        Allowed,
        record(1, example(), "原文\n追加\n"),
    );
    let page = r.log(&yesterday(), &now(), None).data;
    let excerpt = page.items[1].excerpt.as_ref().unwrap();
    assert_eq!((excerpt.text, excerpt.removed), ("追加", false));
    let compared = r.show(Show::Compare(id(1), Compare::Current));
    assert_eq!(compared.data.len(), 2);
    assert!(compared.data[0].item.conflicted);
    assert_eq!(compared.data[0].item.current_refs, [id(3)]);
    assert_eq!(compared.data[0].next_refs, [id(3)]);
    assert_eq!(compared.data[1].item.id, id(3));
    r.set_policy(id(2), Allowed).unwrap();
    assert_eq!(r.show(Show::Compare(id(1), Compare::Current)).data.len(), 3);
    let mut gap = version(4, None, Allowed);
    gap.parents.insert(id(3), ParentEdge::Gap);
    r.insert(gap, record(1, example(), "途中が不明")).unwrap();
    let page = r.log(&yesterday(), &now(), None).data;
    assert!(page.items.last().unwrap().excerpt.is_none());
    assert!(r.show(Show::One(id(4))).data[0].previous_refs.is_empty());
}

#[test]
fn deleted_and_media_records_keep_their_own_source_and_attachment_status() {
    let mut r = Reader::default();
    let mut image = record(1, example(), "");
    image.source.path = "図.png".into();
    image.body = Body::Image(Location::NotDownloaded);
    image.attachments.push(Attachment {
        name: "添付".into(),
        location: Location::BrokenLink,
    });
    insert(&mut r, 1, None, Allowed, image);
    let mut removed = record(1, example(), "");
    removed.change = Change::Deleted;
    removed.body = Body::Deleted;
    r.insert(version(2, Some(1), Allowed), removed).unwrap();
    let report = r.show(Show::Many(&[id(2), id(1)]));
    assert_eq!(report.exit_code(), 0);
    assert_eq!(report.data[0].item.kind, Kind::Deleted);
    assert_eq!(report.data[0].previous_refs, [id(1)]);
    assert!(report.data[0].text.is_none());
    assert_eq!(report.data[1].item.source.path, "図.png");
    assert!(matches!(
        report.data[1].location,
        Some(Location::NotDownloaded)
    ));
    assert!(matches!(
        report.data[1].attachments[0].location,
        Location::BrokenLink
    ));
    assert_eq!(r.show(Show::Lines(id(1), 1..=1)).exit_code(), 2);
}

#[test]
fn last_active_day_stops_before_older_unreadable_days() {
    let mut r = small_reader();
    insert(
        &mut r,
        4,
        None,
        Failed,
        record(4, time("2026-12-01T09:00+09:00"), "昔の読み取り失敗"),
    );
    let q = LogQuery {
        day: Day::LastActiveDay,
        ..Default::default()
    };
    let page = r.log(&q, &now(), None);
    assert_eq!(page.exit_code(), 0);
    assert!(page.coverage.issues.is_empty());
}

#[test]
fn compare_current_reports_an_unreadable_branch_as_partial() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "元"));
    insert(&mut r, 2, Some(1), Allowed, record(1, example(), "分岐"));
    insert(&mut r, 3, Some(1), Failed, record(1, example(), "失敗"));
    let compared = r.show(Show::Compare(id(1), Compare::Current));
    assert_eq!(compared.error, Some(QueryError::PartialResult));
    assert_eq!(compared.data.len(), 2);
    assert_eq!(compared.data[1].item.id, id(2));
    assert_eq!(
        compared.coverage.issues,
        [Issue {
            code: Reason::Unreadable,
            request_index: None
        }]
    );
}

fn branches(order: &[u32]) -> Reader {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "元"));
    for &n in order {
        let mut branch = record(1, example(), "同じ結果\n");
        branch.source.device = format!("PC{n}");
        insert(&mut r, n, Some(1), Allowed, branch);
    }
    r
}

#[test]
fn identical_heads_keep_each_original_and_choose_the_smallest_id() {
    for order in [[256, 2], [2, 256]] {
        let mut r = branches(&order);
        let file = r.records[&id(1)].file;
        assert_eq!(r.files[&file].heads(), &BTreeSet::from([id(2), id(256)]));
        let page = r.log(&yesterday(), &now(), None).data;
        assert_eq!(log_ids(&page), [id(1), id(2), id(256)]);
        for row in page.items {
            assert_eq!(row.item.current_refs, [id(2)]);
            assert_eq!(row.item.is_current(), row.item.id == id(2));
            assert!(!row.item.conflicted);
        }
        let shown = r.show(Show::Many(&[id(1), id(256), id(2)]));
        assert_eq!(shown.data[0].next_refs, [id(2), id(256)]);
        for row in &shown.data[1..] {
            assert_eq!(row.previous_refs, [id(1)]);
            assert_eq!(row.text, Some("同じ結果\n"));
            assert_eq!(row.item.current_refs, [id(2)]);
            assert!(!row.item.conflicted);
        }
        let compared = r.show(Show::Compare(id(256), Compare::Current));
        assert_eq!(compared.data.len(), 2);
        assert_eq!(compared.data[0].item.id, id(256));
        assert_eq!(compared.data[1].item.id, id(2));
    }
}

#[test]
fn merging_requires_matching_path_kind_bytes_and_verified_attachments() {
    let mut different_path = record(1, example(), "同じ結果\n");
    different_path.source.path = "移動先.md".into();
    let mut with_attachment = record(1, example(), "同じ結果\n");
    with_attachment.attachments.push(Attachment {
        name: "図".into(),
        location: Location::Local("図.png".into()),
    });
    let mut image = record(1, example(), "");
    image.body = Body::Image(Location::NotDownloaded);
    for other in [
        different_path,
        with_attachment,
        image,
        record(1, example(), "\u{feff}同じ結果\n"),
        record(1, example(), "同じ結果\r\n"),
        record(1, example(), "同じ結果"),
        record(1, example(), "同じ結果 \n"),
    ] {
        let mut r = branches(&[2]);
        insert(&mut r, 3, Some(1), Allowed, other);
        let shown = r.show(Show::One(id(1)));
        assert!(shown.data[0].item.conflicted);
        assert_eq!(shown.data[0].item.current_refs, [id(2), id(3)]);
    }
}

#[test]
fn matching_media_or_attachment_metadata_is_not_byte_verification() {
    for media in [true, false] {
        let mut r = branches(&[]);
        for n in [2, 3] {
            let mut row = record(1, example(), "本文");
            if media {
                row.body = Body::Pdf(Location::Local("同じ場所.pdf".into()));
            } else {
                row.attachments.push(Attachment {
                    name: "添付".into(),
                    location: Location::Local("同じ場所.pdf".into()),
                });
            }
            insert(&mut r, n, Some(1), Allowed, row);
        }
        let shown = r.show(Show::One(id(1)));
        assert!(shown.data[0].item.conflicted);
        assert_eq!(shown.data[0].item.current_refs, [id(2), id(3)]);
    }
}

#[test]
fn a_third_unverified_or_different_head_keeps_all_branches_separate() {
    for (policy, body, readable) in [
        (Held, Body::Text("同じ結果\n".into()), false),
        (Held, Body::Text("異なる結果".into()), false),
        (Pending, Body::Text("同じ結果\n".into()), false),
        (Failed, Body::Text("同じ結果\n".into()), false),
        (Allowed, Body::NotDownloaded, false),
        (Allowed, Body::Unreadable, false),
        (Allowed, Body::Pruned, false),
        (Allowed, Body::Text("異なる結果".into()), true),
    ] {
        let mut r = branches(&[4, 3]);
        let mut third = record(1, example(), "");
        third.body = body;
        insert(&mut r, 2, Some(1), policy, third);
        let visible = if readable {
            vec![id(2), id(3), id(4)]
        } else {
            vec![id(3), id(4)]
        };
        let shown = r.show(Show::Compare(id(1), Compare::Current));
        assert!(shown.data[0].item.conflicted);
        assert_eq!(shown.data[0].item.current_refs, visible);
        assert_eq!(
            shown.data[1..]
                .iter()
                .map(|s| s.item.id)
                .collect::<Vec<_>>(),
            visible
        );
    }
}

#[test]
fn one_branch_edit_conflicts_but_a_successor_of_both_resolves_it() {
    for merge in [false, true] {
        let mut r = branches(&[3, 2]);
        let mut child = version(4, Some(3), Allowed);
        if merge {
            child.parents.insert(id(2), ParentEdge::Direct);
        }
        r.insert(child, record(1, example(), "その後の編集"))
            .unwrap();
        let shown = r.show(Show::One(id(4)));
        let row = &shown.data[0];
        if merge {
            assert_eq!(row.previous_refs, [id(2), id(3)]);
            assert_eq!(row.item.current_refs, [id(4)]);
            assert!(!row.item.conflicted);
        } else {
            assert_eq!(row.previous_refs, [id(3)]);
            assert_eq!(row.item.current_refs, [id(2), id(4)]);
            assert!(row.item.conflicted);
        }
    }
}

#[test]
fn late_smaller_head_changes_only_the_next_query() {
    let mut r = branches(&[4, 3]);
    let key = first_cursor(&mut r);
    insert(
        &mut r,
        2,
        Some(1),
        Allowed,
        record(1, example(), "同じ結果\n"),
    );
    let old = r.log(&limited(), &now(), Some(key)).data;
    assert_eq!(old.items[0].item.current_refs, [id(3)]);
    let new = r.log(&yesterday(), &now(), None).data;
    assert_eq!(new.items[0].item.current_refs, [id(2)]);
    assert!(!new.items[0].item.conflicted);
}

#[test]
fn a_held_id_cannot_be_reopened_and_a_corrected_child_needs_its_own_id() {
    let mut r = branches(&[2]);
    let cursor = first_cursor(&mut r);
    r.set_policy(id(2), Held).unwrap();
    assert_eq!(
        r.log(&limited(), &now(), Some(cursor)).error,
        Some(QueryError::InvalidCursor)
    );
    for state in [Pending, Allowed, Failed] {
        assert_eq!(r.set_policy(id(2), state), Err(ReadError::Held));
        let denied = r.show(Show::One(id(2)));
        assert_eq!(denied.error, Some(QueryError::ContentWithheld));
        assert!(denied.data.is_empty());
        assert_eq!(denied.coverage.issues[0].code, Reason::ContentWithheld);
    }
    insert(&mut r, 3, Some(2), Allowed, record(1, example(), "修正後"));
    let shown = r.show(Show::One(id(3)));
    assert_eq!(shown.data[0].text, Some("修正後"));
    assert!(shown.data[0].previous_refs.is_empty());
    assert_eq!(
        r.show(Show::Compare(id(3), Compare::Version(id(2))))
            .exit_code(),
        4
    );
    assert_eq!(
        log_ids(&r.log(&yesterday(), &now(), None).data),
        [id(1), id(3)]
    );
}

#[test]
fn representative_follows_current_permission_not_recording_time() {
    let mut r = branches(&[3]);
    let earlier = time("2026-12-28T16:30+09:00");
    insert(
        &mut r,
        2,
        Some(1),
        Pending,
        record(1, earlier, "同じ結果\n"),
    );
    let pending = r.show(Show::One(id(3)));
    assert!(pending.data[0].item.conflicted);
    assert_eq!(pending.data[0].item.current_refs, [id(3)]);

    r.set_policy(id(2), Allowed).unwrap();
    let permitted = r.show(Show::One(id(3)));
    assert!(!permitted.data[0].item.conflicted);
    assert_eq!(permitted.data[0].item.current_refs, [id(2)]);
    assert!(!permitted.data[0].item.is_current());

    let cursor = first_cursor(&mut r);
    r.set_policy(id(2), Held).unwrap();
    assert_eq!(
        r.log(&limited(), &now(), Some(cursor)).error,
        Some(QueryError::InvalidCursor)
    );
    let held = r.show(Show::One(id(3)));
    assert!(held.data[0].item.conflicted);
    assert_eq!(held.data[0].item.current_refs, [id(3)]);
}

#[test]
fn log_only_counts_body_problems_within_the_authorized_path_and_device() {
    let mut r = Reader::default();
    for (n, body) in [
        (1, Body::Unreadable),
        (2, Body::NotDownloaded),
        (3, Body::Pruned),
    ] {
        let mut row = record(n, example(), "");
        row.body = body;
        insert(&mut r, n, None, Allowed, row);
    }
    for (folder, device, included) in [
        ("仕事", "外出先", false),
        ("別件", "自宅", false),
        ("仕事", "自宅", true),
    ] {
        let q = LogQuery {
            path: Some(folder.into()),
            device: Some(device.into()),
            ..yesterday()
        };
        let out = r.log(&q, &now(), None);
        assert_eq!(out.exit_code(), if included { 8 } else { 0 });
        assert!(out.data.items.is_empty());
        assert_eq!(
            out.coverage.exclusions.contains(&Reason::HistoryPruned),
            included
        );
        for code in [Reason::Unreadable, Reason::NotDownloaded] {
            assert_eq!(
                out.coverage.issues.contains(&Issue {
                    code,
                    request_index: None
                }),
                included
            );
        }
    }
}

#[test]
fn forbidden_metadata_never_filters_a_policy_reason_in_log_or_search() {
    let mut r = Reader::default();
    for (n, policy) in [(1, Held), (2, Pending), (3, Failed)] {
        insert(&mut r, n, None, policy, record(n, example(), "風向"));
    }
    for (folder, device) in [("仕事", "自宅"), ("別件", "自宅"), ("仕事", "外出先")] {
        let log = LogQuery {
            path: Some(folder.into()),
            device: Some(device.into()),
            ..yesterday()
        };
        let out = r.log(&log, &now(), None);
        assert_eq!(out.exit_code(), 8);
        assert!(out.data.items.is_empty());
        assert_eq!(
            out.coverage.exclusions,
            BTreeSet::from([Reason::ContentWithheld, Reason::ScanPending])
        );
        assert_eq!(
            out.coverage.issues,
            [Issue {
                code: Reason::Unreadable,
                request_index: None
            }]
        );
        let expected = out.coverage;
        for history in [false, true] {
            let search = SearchQuery {
                path: Some(folder.into()),
                terms: vec!["風向".into()],
                history,
                ..Default::default()
            };
            let out = r.search(&search, None);
            assert_eq!(out.exit_code(), 8);
            assert!(out.data.items.is_empty());
            assert_eq!(out.coverage.exclusions, expected.exclusions);
            assert_eq!(out.coverage.issues, expected.issues);
        }
    }
}
