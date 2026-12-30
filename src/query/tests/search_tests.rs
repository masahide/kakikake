use super::*;

fn query(terms: &[&str]) -> SearchQuery {
    SearchQuery {
        terms: terms.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn history(term: &str) -> SearchQuery {
    SearchQuery {
        history: true,
        ..query(&[term])
    }
}

fn ids(page: &SearchPage<'_>) -> Vec<VersionId> {
    page.items.iter().map(|hit| hit.item.id).collect()
}

fn groups(page: &SearchPage<'_>) -> Vec<(VersionId, VersionId, usize)> {
    page.items
        .iter()
        .map(|hit| (hit.first_ref, hit.item.id, hit.version_count))
        .collect()
}

fn delete(r: &mut Reader, file: u32, n: u32, parent: u32, edge: ParentEdge) {
    let mut row = record(file, example(), "");
    row.change = Change::Deleted;
    row.body = Body::Deleted;
    let mut v = version(n, None, Allowed);
    v.parents.insert(id(parent), edge);
    r.insert(v, row).unwrap();
}

#[test]
fn search_requires_all_terms_in_one_version_and_only_the_basename() {
    let mut r = Reader::default();
    let mut note = record(1, example(), "導入\r\n商品名を短く\r\n値段は未定");
    note.source.path = "パン屋\\棚\\調査.md".into();
    insert(&mut r, 1, None, Allowed, note);
    insert(&mut r, 2, None, Allowed, record(2, example(), "商品名"));
    insert(&mut r, 3, Some(2), Allowed, record(2, example(), "値段"));
    for (n, body) in [
        (4, Body::Image(Location::Local("商品名".into()))),
        (5, Body::Pdf(Location::NotDownloaded)),
    ] {
        let mut row = record(n, example(), "");
        row.body = body;
        row.source.path = format!("パン屋/資料{n}.{}", if n == 4 { "png" } else { "pdf" });
        insert(&mut r, n, None, Allowed, row);
    }
    let q = SearchQuery {
        path: Some("パン屋/棚".into()),
        ..query(&["査.md", "商品", "値段"])
    };
    let out = r.search(&q, None);
    assert_eq!(ids(&out.data), [id(1)]);
    let lines: Vec<_> = out.data.items[0]
        .matches
        .iter()
        .map(|m| (m.field, m.line, m.excerpt))
        .collect();
    assert_eq!(
        lines,
        [
            (MatchField::Name, None, "調査.md"),
            (MatchField::Body, Some(2), "商品名を短く"),
            (MatchField::Body, Some(3), "値段は未定")
        ]
    );
    assert!(r.search(&history("パン屋"), None).data.items.is_empty());
    let q = SearchQuery {
        history: true,
        ..query(&["商品名", "値段"])
    };
    assert_eq!(ids(&r.search(&q, None).data), [id(1)]);
    assert_eq!(ids(&r.search(&query(&["資料"]), None).data), [id(5), id(4)]);
    assert_eq!(ids(&r.search(&query(&["商品名"]), None).data), [id(1)]);
}

#[test]
fn rejects_missing_terms_and_zero_limit() {
    let mut r = small_reader();
    for q in [
        query(&[]),
        query(&[""]),
        query(&["本文", ""]),
        SearchQuery {
            limit: 0,
            ..query(&["本文"])
        },
    ] {
        assert_eq!(r.search(&q, None).error, Some(QueryError::InvalidArgument));
    }
}

#[test]
fn hidden_terms_and_absent_terms_have_the_same_coverage_without_promotion() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "以前"));
    let mut hidden = record(1, example(), "秘密の語");
    hidden.source.path = "非表示の名前.md".into();
    insert(&mut r, 2, Some(1), Held, hidden);
    insert(&mut r, 3, None, Pending, record(3, example(), "秘密の語"));
    insert(&mut r, 4, None, Allowed, record(4, example(), "秘密の語"));
    r.prune(id(4)).unwrap();
    assert!(r.search(&query(&["以前"]), None).data.items.is_empty());
    assert_eq!(ids(&r.search(&history("以前"), None).data), [id(1)]);
    r.set_sync_status(None, true);
    for failed in [false, true] {
        if failed {
            insert(&mut r, 5, None, Failed, record(5, example(), "秘密の語"));
        }
        for term in ["秘密の語", "非表示の名前", "存在しない語"] {
            let out = r.search(&history(term), None);
            assert_eq!(out.exit_code(), if failed { 8 } else { 0 });
            assert!(out.data.items.is_empty() && out.data.next_cursor.is_none());
            assert_eq!(
                out.coverage.exclusions,
                BTreeSet::from([
                    Reason::ContentWithheld,
                    Reason::ScanPending,
                    Reason::HistoryPruned
                ])
            );
            let mut expected = vec![Issue {
                code: Reason::SyncUnverified,
                request_index: None,
            }];
            if failed {
                expected.push(Issue {
                    code: Reason::Unreadable,
                    request_index: None,
                });
            }
            assert_eq!(out.coverage.issues, expected);
        }
    }
}

#[test]
fn deletion_flags_select_only_requested_versions_and_never_search_the_tombstone() {
    let mut r = Reader::default();
    for (file, n) in [(1, 1), (2, 3)] {
        insert(&mut r, n, None, Allowed, record(file, example(), "語 以前"));
        insert(
            &mut r,
            n + 1,
            Some(n),
            Allowed,
            record(file, example(), "語 現在"),
        );
    }
    delete(&mut r, 2, 5, 4, ParentEdge::Direct);
    for (past, deleted, expected) in [
        (false, false, vec![2]),
        (true, false, vec![2, 1]),
        (false, true, vec![4, 2]),
        (true, true, vec![4, 3, 2, 1]),
    ] {
        let q = SearchQuery {
            history: past,
            deleted,
            ..query(&["語"])
        };
        let page = r.search(&q, None).data;
        assert_eq!(ids(&page), expected.into_iter().map(id).collect::<Vec<_>>());
        for hit in page.items {
            assert_eq!(hit.is_deleted, hit.item.id >= id(3));
            assert_eq!(hit.item.is_current(), hit.item.id == id(2));
        }
    }
    let q = SearchQuery {
        deleted: true,
        ..history("2.md")
    };
    assert_eq!(groups(&r.search(&q, None).data), [(id(3), id(4), 2)]);
}

#[test]
fn inaccessible_or_indirect_predecessor_is_never_replaced_with_an_ancestor() {
    for (policy, edge) in [(Held, ParentEdge::Direct), (Allowed, ParentEdge::Gap)] {
        let mut r = Reader::default();
        insert(&mut r, 1, None, Allowed, record(1, example(), "探す"));
        insert(&mut r, 2, Some(1), policy, record(1, example(), "探す直前"));
        delete(&mut r, 1, 3, 2, edge);
        let mut q = SearchQuery {
            deleted: true,
            ..query(&["探す"])
        };
        let report = r.search(&q, None);
        assert!(report.data.items.is_empty());
        if policy == Held {
            assert!(
                report
                    .coverage
                    .exclusions
                    .contains(&Reason::ContentWithheld)
            );
        }
        q.history = true;
        assert!(ids(&r.search(&q, None).data).contains(&id(1)));
    }
}

#[test]
fn delete_edit_conflict_remains_live_and_matching_one_branch_reports_conflict() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "語 古い"));
    delete(&mut r, 1, 2, 1, ParentEdge::Direct);
    insert(&mut r, 3, Some(1), Allowed, record(1, example(), "語 編集"));
    for deleted in [false, true] {
        let q = SearchQuery {
            deleted,
            ..query(&["語"])
        };
        let page = r.search(&q, None).data;
        assert_eq!(ids(&page), [id(3)]);
        let hit = &page.items[0];
        assert!(hit.item.conflicted && hit.item.is_current() && !hit.is_deleted);
    }
    insert(
        &mut r,
        4,
        Some(1),
        Allowed,
        record(1, example(), "別の分岐"),
    );
    let page = r.search(&query(&["編集"]), None).data;
    assert_eq!(ids(&page), [id(3)]);
    assert!(page.items[0].item.conflicted);
}

#[test]
fn twenty_versions_collapse_before_paging_and_use_the_last_versions_lines_and_time() {
    let mut r = Reader::default();
    for n in (1..=20).rev() {
        let at = if n == 1 {
            time("2026-12-28T09:00Z")
        } else {
            time("2026-12-28T10:00Z")
        };
        let text = format!("{}商品名\n値段\n編集{n}", "\n".repeat(20 - n as usize));
        insert(
            &mut r,
            n,
            (n < 20).then_some(n + 1),
            Allowed,
            record(1, at, &text),
        );
    }
    insert(
        &mut r,
        21,
        None,
        Allowed,
        record(2, time("2026-12-28T09:30Z"), "別件の商品名と値段"),
    );
    let mut q = SearchQuery {
        history: true,
        ..query(&["商品名", "値段"])
    };
    let page = r.search(&q, None).data;
    assert_eq!(groups(&page), [(id(21), id(21), 1), (id(20), id(1), 20)]);
    let hit = &page.items[1];
    assert_eq!(hit.matches[0].line, Some(20));
    assert_eq!(hit.matches[1].line, Some(21));
    assert!(hit.item.is_current());
    q.limit = 1;
    let first = r.search(&q, None).data;
    assert_eq!(ids(&first), [id(21)]);
    let cursor = first.next_cursor.unwrap();
    let second = r.search(&q, Some(cursor)).data;
    assert_eq!(groups(&second), [(id(20), id(1), 20)]);
    assert!(second.next_cursor.is_none());
}

#[test]
fn full_lines_order_multiplicity_and_matching_names_define_a_group() {
    let mut r = Reader::default();
    let prefix = "語".repeat(512);
    for (n, name, text) in [
        (1, "旧.md", format!("{prefix}甲\n語乙")),
        (2, "新.md", format!("前置き\n{prefix}甲\n語乙\n末尾")),
        (3, "新.md", format!("{prefix}丙\n語乙")),
        (4, "新.md", format!("語乙\n{prefix}丙")),
        (5, "新.md", format!("語乙\n{prefix}丙\n語乙")),
        (6, "語A.md", format!("語乙\n{prefix}丙\n語乙")),
        (7, "語B.md", format!("語乙\n{prefix}丙\n語乙")),
        (8, "語B.md", format!("語乙\n無関係\n{prefix}丙\n語乙")),
    ] {
        let mut row = record(1, example(), &text);
        row.source.path = name.into();
        insert(&mut r, n, (n > 1).then_some(n - 1), Allowed, row);
    }
    let page = r.search(&history("語"), None).data;
    assert_eq!(
        groups(&page),
        [
            (id(7), id(8), 2),
            (id(6), id(6), 1),
            (id(5), id(5), 1),
            (id(4), id(4), 1),
            (id(3), id(3), 1),
            (id(1), id(2), 2),
        ]
    );
    let last = &page.items[0];
    assert_eq!(
        last.matches.iter().map(|m| m.line).collect::<Vec<_>>(),
        [None, Some(1), Some(3), Some(4)]
    );
    assert_eq!(last.matches[0].excerpt, "語B.md");
}

#[test]
fn hidden_unmatched_missing_and_out_of_scope_versions_end_a_chain() {
    let mut r = Reader::default();
    for n in 1..=11 {
        let mut row = record(1, example(), "共通");
        let mut v = version(n, (n > 1).then_some(n - 1), Allowed);
        match n {
            2 => v.policy = Held,
            4 => row.body = Body::Text("該当なし".into()),
            6 => row.body = Body::NotDownloaded,
            8 => row.source.path = "仕事外/1.md".into(),
            10 => {
                v.parents.insert(id(9), ParentEdge::Gap);
            }
            _ => {}
        }
        r.insert(v, row).unwrap();
    }
    let q = SearchQuery {
        path: Some("仕事".into()),
        ..history("共通")
    };
    let out = r.search(&q, None);
    assert_eq!(out.exit_code(), 8);
    assert!(out.coverage.exclusions.contains(&Reason::ContentWithheld));
    assert_eq!(
        out.coverage.issues,
        [Issue {
            code: Reason::NotDownloaded,
            request_index: None
        }]
    );
    assert_eq!(
        groups(&out.data),
        [
            (id(10), id(11), 2),
            (id(9), id(9), 1),
            (id(7), id(7), 1),
            (id(5), id(5), 1),
            (id(3), id(3), 1),
            (id(1), id(1), 1),
        ]
    );
}

#[test]
fn branches_and_merges_are_boundaries_even_if_a_branch_is_invisible() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "一致"));
    insert(
        &mut r,
        2,
        Some(1),
        Allowed,
        record(1, example(), "一致\n分岐"),
    );
    insert(
        &mut r,
        3,
        Some(1),
        Held,
        record(1, example(), "一致\n非表示"),
    );
    let mut merge = version(4, Some(2), Allowed);
    merge.parents.insert(id(3), ParentEdge::Direct);
    r.insert(merge, record(1, example(), "一致\n統合")).unwrap();
    let out = r.search(&history("一致"), None);
    assert_eq!(
        groups(&out.data),
        [(id(4), id(4), 1), (id(2), id(2), 1), (id(1), id(1), 1)]
    );
    assert_eq!(
        out.coverage.exclusions,
        BTreeSet::from([Reason::ContentWithheld])
    );
}

#[test]
fn identical_branches_have_one_current_representative_and_two_historical_hits() {
    let mut r = branches(&[256, 2]);
    let page = r.search(&query(&["同じ結果"]), None).data;
    assert_eq!(ids(&page), [id(2)]);
    assert!(!page.items[0].item.conflicted);
    let page = r.search(&history("同じ結果"), None).data;
    assert_eq!(ids(&page), [id(256), id(2)]);
    assert!(!page.items[0].item.is_current());
    assert!(page.items[1].item.is_current());
}

#[test]
fn restoring_after_deletion_reopens_the_file_but_not_the_previous_group() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "語"));
    delete(&mut r, 1, 2, 1, ParentEdge::Direct);
    let mut restored = record(1, example(), "語");
    restored.change = Change::Restored;
    r.insert(version(3, Some(2), Allowed), restored).unwrap();
    let page = r.search(&history("語"), None).data;
    assert_eq!(groups(&page), [(id(3), id(3), 1), (id(1), id(1), 1)]);
    assert!(page.items.iter().all(|hit| !hit.is_deleted));
    assert_eq!(ids(&r.search(&query(&["語"]), None).data), [id(3)]);
}

#[test]
fn late_branch_does_not_split_a_pending_group_or_change_its_current_refs() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "一致"));
    insert(
        &mut r,
        2,
        Some(1),
        Allowed,
        record(1, example(), "一致\n追記"),
    );
    insert(&mut r, 3, None, Allowed, record(2, example(), "一致"));
    let q = SearchQuery {
        limit: 1,
        ..history("一致")
    };
    let first = r.search(&q, None).data;
    assert_eq!(ids(&first), [id(3)]);
    let key = first.next_cursor.unwrap();
    insert(
        &mut r,
        4,
        Some(1),
        Allowed,
        record(1, example(), "一致\n分岐"),
    );
    let old = r.search(&q, Some(key)).data;
    assert_eq!(groups(&old), [(id(1), id(2), 2)]);
    assert!(old.next_cursor.is_none() && !old.items[0].item.conflicted);
    assert_eq!(old.items[0].item.current_refs, [id(2)]);
    let new = r.search(&history("一致"), None).data;
    assert_eq!(ids(&new), [id(4), id(3), id(2), id(1)]);
    assert!(new.items[0].item.conflicted);
}

fn next_search(r: &mut Reader, q: &SearchQuery) -> Cursor {
    r.search(q, None).data.next_cursor.unwrap()
}

#[test]
fn a_search_cursor_is_bound_to_query_session_and_command() {
    let mut r = small_reader();
    let q = SearchQuery {
        limit: 1,
        ..query(&["本文"])
    };
    let key = next_search(&mut r, &q);
    let log_key = first_cursor(&mut r);
    for changed in [
        SearchQuery {
            terms: vec!["本".into()],
            ..q.clone()
        },
        SearchQuery {
            path: Some("仕事".into()),
            ..q.clone()
        },
        SearchQuery {
            history: true,
            ..q.clone()
        },
        SearchQuery {
            deleted: true,
            ..q.clone()
        },
        SearchQuery {
            limit: 2,
            ..q.clone()
        },
    ] {
        assert_eq!(
            r.search(&changed, Some(key)).error,
            Some(QueryError::InvalidCursor)
        );
    }
    assert_eq!(
        small_reader().search(&q, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(
        r.log(&limited(), &now(), Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(
        r.search(&q, Some(log_key)).error,
        Some(QueryError::InvalidCursor)
    );
    assert_eq!(r.log(&limited(), &now(), Some(log_key)).exit_code(), 0);
    assert_eq!(ids(&r.search(&q, Some(key)).data), [id(2)]);
    assert_eq!(
        r.search(&q, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    let old = next_search(&mut r, &q);
    for _ in 0..16 {
        next_search(&mut r, &q);
    }
    assert_eq!(
        r.search(&q, Some(old)).error,
        Some(QueryError::InvalidCursor)
    );
}

#[test]
fn recheck_pruning_and_locking_revoke_search_results() {
    let mut r = small_reader();
    let q = SearchQuery {
        limit: 1,
        ..query(&["本文"])
    };
    let key = next_search(&mut r, &q);
    r.set_policy(id(2), Held).unwrap();
    assert_eq!(
        r.search(&q, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    let key = next_search(&mut r, &q);
    r.set_locked(true);
    assert_eq!(r.search(&q, None).error, Some(QueryError::VaultLocked));
    r.set_locked(false);
    assert_eq!(
        r.search(&q, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    let key = next_search(&mut r, &q);
    r.prune(id(1)).unwrap();
    assert_eq!(
        r.search(&q, Some(key)).error,
        Some(QueryError::InvalidCursor)
    );
    let out = r.search(&q, None);
    assert_eq!(ids(&out.data), [id(3)]);
    assert_eq!(
        out.coverage.exclusions,
        BTreeSet::from([Reason::HistoryPruned, Reason::ContentWithheld])
    );
}

#[test]
fn default_limit_pages_descending_by_id_at_the_same_timestamp() {
    let mut r = Reader::default();
    for n in 1..=41 {
        insert(&mut r, n, None, Allowed, record(n, example(), "対象"));
    }
    let q = query(&["対象"]);
    let mut cursor = None;
    for range in [22..=41, 2..=21, 1..=1] {
        let page = r.search(&q, cursor).data;
        assert_eq!(ids(&page), range.rev().map(id).collect::<Vec<_>>());
        cursor = page.next_cursor;
    }
    assert!(cursor.is_none());
}

#[test]
fn pasted_phrase_matches_exact_line_endings_and_lists_whole_lines_once() {
    let mut r = Reader::default();
    for (n, sep) in [(1, "\n"), (2, "\r\n")] {
        let text = ["1行目", "注文画面", "スマホで確認", "注意"].join(sep);
        insert(&mut r, n, None, Allowed, record(n, example(), &text));
    }
    for (n, term) in [(1, "画面\nスマホ"), (2, "画面\r\nスマホ")] {
        let page = r.search(&query(&[term]), None).data;
        assert_eq!(ids(&page), [id(n)]);
        let lines: Vec<_> = page.items[0]
            .matches
            .iter()
            .map(|m| (m.line, m.excerpt))
            .collect();
        assert_eq!(lines, [(Some(2), "注文画面"), (Some(3), "スマホで確認")]);

        let q = query(&[term, "スマホ", ".md", "注文"]);
        let page = r.search(&q, None).data;
        assert_eq!(ids(&page), [id(n)]);
        let lines: Vec<_> = page.items[0]
            .matches
            .iter()
            .map(|m| (m.line, m.excerpt))
            .collect();
        assert_eq!(
            lines,
            [
                (None, if n == 1 { "1.md" } else { "2.md" }),
                (Some(2), "注文画面"),
                (Some(3), "スマホで確認")
            ]
        );
    }
}

#[test]
fn a_phrase_with_empty_lines_does_not_include_the_line_after_its_last_newline() {
    let mut r = Reader::default();
    let text = "前\n 甲\r\n\n乙 \n後";
    insert(&mut r, 1, None, Allowed, record(1, example(), text));
    let page = r.search(&query(&["甲\r\n\n乙 \n"]), None).data;
    let lines: Vec<_> = page.items[0]
        .matches
        .iter()
        .map(|m| (m.line, m.excerpt))
        .collect();
    assert_eq!(lines, [(Some(2), " 甲"), (Some(3), ""), (Some(4), "乙 ")]);
}

#[test]
fn overlapping_phrases_keep_all_lines_and_group_by_their_full_contents() {
    let mut r = Reader::default();
    for (n, text) in [
        (1, "語\n語\n語"),
        (2, "移動\n語\n語\n語"),
        (3, "語\n語\n語 尾"),
    ] {
        insert(
            &mut r,
            n,
            (n > 1).then_some(n - 1),
            Allowed,
            record(1, example(), text),
        );
    }
    let page = r.search(&history("語\n語"), None).data;
    assert_eq!(groups(&page), [(id(3), id(3), 1), (id(1), id(2), 2)]);
    let lines: Vec<_> = page.items[1].matches.iter().map(|m| m.line).collect();
    assert_eq!(lines, [Some(2), Some(3), Some(4)]);
}

#[test]
fn phrase_never_crosses_fields_versions_or_a_visibility_boundary() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "注文画面\n"));
    insert(
        &mut r,
        2,
        Some(1),
        Held,
        record(1, example(), "注文画面\nスマホ"),
    );
    insert(&mut r, 3, Some(2), Allowed, record(1, example(), "スマホ"));
    for term in [
        "画面\nスマホ",
        "1.mdスマホ",
        "1.md\nスマホ",
        "画面\nスマホ\n",
    ] {
        let out = r.search(&history(term), None);
        assert!(out.data.items.is_empty());
        assert_eq!(
            out.coverage.exclusions,
            BTreeSet::from([Reason::ContentWithheld])
        );
    }
}

#[test]
fn only_in_scope_body_failures_affect_search_without_promoting_an_older_version() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "風向"));
    for (n, body) in [
        (2, Body::Unreadable),
        (3, Body::NotDownloaded),
        (4, Body::Pruned),
    ] {
        let mut row = record(n - 1, example(), "");
        row.source.path = format!("雑記/{n}.md");
        row.body = body;
        insert(&mut r, n, (n == 2).then_some(1), Allowed, row);
    }
    for past in [false, true] {
        for path in ["作図", "仕事", "雑記"] {
            let q = SearchQuery {
                history: past,
                path: Some(path.into()),
                ..query(&["風向"])
            };
            let out = r.search(&q, None);
            let in_scope = path == "雑記";
            assert_eq!(out.exit_code(), if in_scope { 8 } else { 0 });
            assert_eq!(
                out.coverage.exclusions.contains(&Reason::HistoryPruned),
                in_scope
            );
            for code in [Reason::Unreadable, Reason::NotDownloaded] {
                assert_eq!(
                    out.coverage.issues.contains(&Issue {
                        code,
                        request_index: None
                    }),
                    in_scope
                );
            }
            if past && path == "仕事" {
                assert_eq!(ids(&out.data), [id(1)]);
                assert!(out.data.items[0].item.current_refs.is_empty());
            } else {
                assert!(out.data.items.is_empty());
            }
        }
    }
}

#[test]
fn out_of_scope_branch_still_prevents_collapse_and_an_out_of_scope_ancestor_still_breaks_a_group() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "風向"));
    for n in [2, 3, 4, 5] {
        let mut row = record(1, example(), "風向\n東");
        if n == 2 || n == 5 {
            row.source.path = "雑記/別件.md".into();
            row.body = Body::Unreadable;
        }
        insert(&mut r, n, Some(if n == 2 { 1 } else { 2 }), Allowed, row);
    }
    for past in [false, true] {
        let q = SearchQuery {
            history: past,
            path: Some("仕事".into()),
            ..query(&["風向"])
        };
        let out = r.search(&q, None);
        assert_eq!(out.exit_code(), 0);
        let expected = if past {
            vec![id(4), id(3), id(1)]
        } else {
            vec![id(4), id(3)]
        };
        assert_eq!(ids(&out.data), expected);
        for hit in out.data.items {
            assert!(hit.item.conflicted);
            assert_eq!(hit.item.current_refs, [id(3), id(4)]);
            assert_eq!(hit.version_count, 1);
        }
    }
}

#[test]
fn in_place_restore_keeps_one_group_when_the_matching_lines_are_unchanged() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "風向\n南"));
    insert(
        &mut r,
        2,
        Some(1),
        Allowed,
        record(1, example(), "風向\n北"),
    );
    let mut restored = record(1, example(), "風向\n南");
    restored.change = Change::Restored;
    r.insert(version(3, Some(2), Allowed), restored).unwrap();
    let q = SearchQuery {
        limit: 1,
        ..history("風向")
    };
    let page = r.search(&q, None).data;
    assert_eq!(groups(&page), [(id(1), id(3), 3)]);
    assert!(page.next_cursor.is_none());
    assert_eq!(page.items[0].item.change, Change::Restored);
    assert_eq!(
        groups(&r.search(&history("南"), None).data),
        [(id(3), id(3), 1), (id(1), id(1), 1)]
    );
}

#[test]
fn a_filtered_parent_is_not_replaced_for_excerpts_groups_or_deleted_search() {
    let mut r = Reader::default();
    insert(&mut r, 1, None, Allowed, record(1, example(), "風向\n南"));
    let mut outside = record(1, example(), "");
    outside.source.path = "雑記/別件.md".into();
    outside.source.device = "出先".into();
    outside.body = Body::NotDownloaded;
    insert(&mut r, 2, Some(1), Allowed, outside);
    insert(
        &mut r,
        3,
        Some(2),
        Allowed,
        record(1, example(), "風向\n北"),
    );
    let mut current = record(1, example(), "風向\n西");
    current.source.path = "雑記/別件.md".into();
    current.source.device = "出先".into();
    insert(&mut r, 4, Some(3), Allowed, current);
    let q = LogQuery {
        path: Some("仕事".into()),
        device: Some("自宅".into()),
        ..yesterday()
    };
    let log = r.log(&q, &now(), None);
    assert_eq!(log.exit_code(), 0);
    assert_eq!(log_ids(&log.data), [id(1), id(3)]);
    assert!(log.data.items[1].excerpt.is_none());
    assert_eq!(log.data.items[1].item.current_refs, [id(4)]);

    let mut q = SearchQuery {
        path: Some("仕事".into()),
        ..query(&["風向"])
    };
    assert!(r.search(&q, None).data.items.is_empty());
    q.history = true;
    let history = r.search(&q, None);
    assert_eq!(history.exit_code(), 0);
    assert_eq!(
        groups(&history.data),
        [(id(3), id(3), 1), (id(1), id(1), 1)]
    );
    assert_eq!(history.data.items[0].item.current_refs, [id(4)]);

    r.prune(id(4)).unwrap();
    delete(&mut r, 1, 5, 4, ParentEdge::Direct);
    q.history = false;
    q.deleted = true;
    let deleted = r.search(&q, None);
    assert!(deleted.data.items.is_empty() && deleted.coverage.exclusions.is_empty());
    q.path = Some("雑記".into());
    let deleted = r.search(&q, None);
    assert!(deleted.data.items.is_empty());
    assert_eq!(
        deleted.coverage.exclusions,
        BTreeSet::from([Reason::HistoryPruned])
    );
}
