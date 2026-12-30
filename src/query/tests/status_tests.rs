use super::*;

const PATH: &str = "仕事/1.md";
const ORIGINAL: InstanceId = InstanceId([7; 16]);

fn stable(text: &str) -> DiskState<'_> {
    DiskState::Stable {
        instance: ORIGINAL,
        bytes: text.as_bytes(),
    }
}

fn check<'a>(
    r: &'a Reader,
    expected: Option<u32>,
    disk: DiskState<'_>,
) -> StatusReport<PathCheck<'a>> {
    r.status_path(
        PATH,
        Observation {
            expected: expected.map(id),
            checked_at: Some(now().timestamp()),
            disk,
        },
    )
}

fn sent() -> Transfer {
    Transfer {
        cloud: Cloud::Sent(Some(example())),
        peers: vec![],
    }
}

fn saved() -> Reader {
    let mut r = Reader::default();
    insert(&mut r, 2, None, Allowed, record(1, example(), "風向\n東"));
    r.bind_instance(id(2), ORIGINAL).unwrap();
    r.set_transfer(id(2), sent()).unwrap();
    r
}

#[test]
fn only_an_exact_stable_match_can_carry_the_current_delivery() {
    let r = saved();
    let matched = check(&r, Some(2), stable("風向\n東"));
    assert_eq!(matched.exit_code(), 0);
    let checked = matched.data.unwrap();
    assert_eq!(checked.checked_at, Some(now().timestamp()));
    let version = checked.state.current().unwrap();
    assert_eq!(version.id, id(2));
    assert_eq!(version.cloud, Cloud::Sent(Some(example())));
    assert_eq!(version.local.at, Some(example()));
    for text in ["風向\n西", "風向\r\n東", "\u{feff}風向\n東", "風向\n東 "] {
        let changed = check(&r, Some(2), stable(text));
        assert_eq!(changed.exit_code(), 0);
        assert_eq!(changed.data.as_ref().unwrap().path, Some(PATH));
        let state = changed.data.unwrap().state;
        assert!(state.current().is_none());
        assert_eq!(state.last_recorded_ref(), Some(id(2)));
        assert!(matches!(
            state,
            PathStatus::Unrecorded {
                reason: UnrecordedReason::Modified,
                ..
            }
        ));
    }
    assert_eq!(
        r.status_version(id(2)).data.unwrap().cloud,
        Cloud::Sent(Some(example()))
    );
}

#[test]
fn another_instance_or_a_late_version_makes_the_old_observation_unusable() {
    let mut r = saved();
    let replacement = DiskState::Stable {
        instance: InstanceId([8; 16]),
        bytes: "風向\n東".as_bytes(),
    };
    let problem = check(&r, Some(2), replacement);
    assert_eq!(problem.exit_code(), 1);
    assert!(matches!(
        problem.data.unwrap().state,
        PathStatus::Unverifiable {
            reason: CheckFailure::IdentityChanged,
            ..
        }
    ));
    insert(
        &mut r,
        4,
        Some(2),
        Allowed,
        record(1, example(), "風向\n西"),
    );
    r.bind_instance(id(4), ORIGINAL).unwrap();
    let stale = check(&r, Some(2), stable("風向\n西"));
    assert_eq!(stale.exit_code(), 1);
    assert!(matches!(
        stale.data.unwrap().state,
        PathStatus::Unverifiable {
            reason: CheckFailure::VersionChanged,
            ..
        }
    ));
    let old = check(&r, Some(4), stable("風向\n東"));
    assert!(old.data.unwrap().state.current().is_none());
    let fresh = check(&r, Some(4), stable("風向\n西")).data.unwrap();
    assert_eq!(fresh.state.current().unwrap().cloud, Cloud::Unconfirmed);
    assert_eq!(
        r.status_version(id(2)).data.unwrap().cloud,
        Cloud::Sent(Some(example()))
    );
}

#[test]
fn positive_absence_is_distinct_from_io_failure_new_and_recorded_deletion() {
    let mut r = Reader::default();
    let missing = check(&r, None, DiskState::Absent);
    assert_eq!(missing.exit_code(), 3);
    assert_eq!(missing.error, Some(StatusError::PathNotFound));
    let created = check(&r, None, stable("新規")).data.unwrap();
    assert!(created.path.is_none());
    assert!(matches!(
        created.state,
        PathStatus::Unrecorded {
            reason: UnrecordedReason::Created,
            ..
        }
    ));
    assert_eq!(created.state.last_recorded_ref(), None);
    insert(&mut r, 2, None, Allowed, record(1, example(), "風向"));
    let deleted = check(&r, Some(2), DiskState::Absent).data.unwrap();
    assert!(matches!(
        deleted.state,
        PathStatus::Unrecorded {
            reason: UnrecordedReason::Deleted,
            ..
        }
    ));
    let mut row = record(1, example(), "");
    row.change = Change::Deleted;
    row.body = Body::Deleted;
    r.insert(version(3, Some(2), Allowed), row).unwrap();
    let tombstone = check(&r, Some(3), DiskState::Absent).data.unwrap();
    assert!(matches!(
        tombstone.state,
        PathStatus::Matched { deleted: true, .. }
    ));
    assert_eq!(tombstone.state.current().unwrap().id, id(3));
    for (reason, code) in [
        (CheckFailure::Resaving, 1),
        (CheckFailure::Unavailable, 1),
        (CheckFailure::AccessDenied, 4),
    ] {
        let failed = check(&r, Some(3), DiskState::Unverifiable(reason));
        assert_eq!(failed.exit_code(), code);
        assert!(failed.data.unwrap().state.current().is_none());
    }
}

#[test]
fn all_heads_decide_conflict_but_only_permitted_ids_are_shown() {
    let mut r = branches(&[256, 2]);
    r.bind_instance(id(2), ORIGINAL).unwrap();
    let equal = r
        .status_path(
            PATH,
            Observation {
                expected: [id(256), id(2)],
                checked_at: Some(now().timestamp()),
                disk: stable("同じ結果\n"),
            },
        )
        .data
        .unwrap();
    assert_eq!(equal.state.current().unwrap().id, id(2));
    r.set_policy(id(256), Held).unwrap();
    let report = check(&r, Some(2), stable("同じ結果\n"));
    assert_eq!(report.exit_code(), 0);
    let state = report.data.unwrap().state;
    assert_eq!(state.last_recorded_ref(), None);
    let PathStatus::Conflict(conflict) = state else {
        panic!("競合が消えた")
    };
    assert_eq!(conflict.current_refs, [id(2)]);
    assert_eq!(r.status().data.unwrap().conflicts, [conflict]);
}

#[test]
fn competing_files_and_a_missing_binding_never_authorize_a_match() {
    let mut r = Reader::default();
    insert(&mut r, 2, None, Allowed, record(1, example(), "同名"));
    r.set_transfer(id(2), sent()).unwrap();
    assert_eq!(check(&r, Some(2), stable("同名")).exit_code(), 1);
    r.bind_instance(id(2), ORIGINAL).unwrap();
    let mut other = record(2, example(), "同名");
    other.source.path = "仕事\\1.md".into();
    insert(&mut r, 3, None, Allowed, other);
    let result = check(&r, Some(2), stable("同名"));
    assert_eq!(result.exit_code(), 1);
    let state = result.data.unwrap().state;
    assert_eq!(state.last_recorded_ref(), None);
    assert!(matches!(
        state,
        PathStatus::Unverifiable {
            reason: CheckFailure::AmbiguousPath,
            ..
        }
    ));
}

#[test]
fn sync_events_can_change_or_clear_without_changing_the_cloud_check() {
    let mut r = saved();
    let check_at = time("2026-12-29T08:31+09:00");
    let success = time("2026-12-29T08:30+09:00");
    r.set_sync_status(Some(check_at), true);
    let initial = r.status().data.unwrap();
    assert_eq!(initial.last_sync_success, None);
    assert_eq!(initial.sync_stop, None);

    let stop = SyncStop {
        reason: SyncStopReason::AuthExpired,
        at: None,
    };
    r.set_sync_stop(Some(stop));
    let stopped = r.status().data.unwrap();
    assert_eq!(stopped.sync_stop, Some(stop));
    assert_eq!(stopped.last_sync_success, None);
    assert_eq!(
        stopped.next_steps,
        [NextStep::Reauthenticate, NextStep::RecheckCloud]
    );

    r.set_last_sync_success(Some(success));
    r.set_health(VaultHealth::default());
    r.set_locked(true);
    let locked = r.status();
    assert_eq!(locked.exit_code(), 4);
    assert!(locked.data.is_none() && locked.coverage.last_cloud_check.is_none());
    assert!(locked.coverage.issues.is_empty());
    r.set_locked(false);
    let restored = r.status();
    assert_eq!(restored.coverage.last_cloud_check, Some(check_at));
    assert_eq!(restored.coverage.issues[0].code, Reason::SyncUnverified);
    let overview = restored.data.unwrap();
    assert_eq!(overview.last_sync_success, Some(success));
    assert_eq!(overview.sync_stop, Some(stop));
    r.set_sync_stop(None);
    let resumed = r.status().data.unwrap();
    assert_eq!(resumed.last_sync_success, Some(success));
    assert_eq!(resumed.sync_stop, None);
    assert_eq!(resumed.next_steps, [NextStep::RecheckCloud]);
    r.set_last_sync_success(None);
    let cleared = r.status().data.unwrap();
    assert_eq!(cleared.last_sync_success, None);
    assert_eq!(cleared.sync_stop, None);
}

#[test]
fn sync_stop_and_available_space_are_independent_inputs() {
    let mut r = saved();
    r.set_sync_stop(Some(SyncStop {
        reason: SyncStopReason::CloudFull,
        at: Some(example()),
    }));
    r.set_sync_status(None, false);
    let stopped = r.status().data.unwrap();
    assert_eq!(stopped.health.storage.cloud.available_bytes, None);
    assert_eq!(
        stopped.next_steps,
        [NextStep::FreeCloudSpace, NextStep::RetrySync]
    );
    assert_eq!(stopped.sync_stop.unwrap().at, Some(example()));
    r.set_sync_stop(None);
    let mut health = VaultHealth::default();
    health.storage.cloud.available_bytes = Some(0);
    r.set_health(health);
    let no_space = r.status().data.unwrap();
    assert_eq!(no_space.sync_stop, None);
    assert_eq!(no_space.last_sync_success, None);
    assert_eq!(no_space.next_steps, [NextStep::FreeCloudSpace]);
}

#[test]
fn a_branch_arriving_during_comparison_invalidates_even_an_unchanged_representative() {
    let mut r = branches(&[2]);
    r.bind_instance(id(2), ORIGINAL).unwrap();
    r.set_transfer(id(2), sent()).unwrap();
    let disk = stable("同じ結果\n");
    insert(
        &mut r,
        256,
        Some(1),
        Allowed,
        record(1, example(), "同じ結果\n"),
    );
    let out = check(&r, Some(2), disk);
    assert_eq!(out.exit_code(), 1);
    assert!(matches!(
        out.data.unwrap().state,
        PathStatus::Unverifiable {
            reason: CheckFailure::VersionChanged,
            ..
        }
    ));
}

#[test]
fn sent_scope_and_receipt_are_independent_even_when_scope_changed_after_receipt() {
    let mut r = saved();
    let sent_at = time("2026-12-29T08:00+09:00");
    let received = time("2026-12-29T08:10+09:00");
    let scope_at = time("2026-12-29T08:31+09:00");
    r.set_sync_status(Some(scope_at), false);
    let peers = vec![
        Peer {
            device: "未確認".into(),
            scope: PeerScope::Excluded,
            scope_at: Some(scope_at),
            receipt: Receipt::Unconfirmed,
        },
        Peer {
            device: "旧端末".into(),
            scope: PeerScope::Excluded,
            scope_at: Some(scope_at),
            receipt: Receipt::Received(Some(received)),
        },
        Peer {
            device: "別端末".into(),
            scope: PeerScope::Unknown,
            scope_at: None,
            receipt: Receipt::Unconfirmed,
        },
    ];
    r.set_transfer(
        id(2),
        Transfer {
            cloud: Cloud::Sent(Some(sent_at)),
            peers,
        },
    )
    .unwrap();
    let out = check(&r, Some(2), stable("風向\n東"));
    assert_eq!(out.coverage.last_cloud_check, Some(scope_at));
    let state = out.data.unwrap().state;
    let current = state.current().unwrap();
    assert_eq!(current.cloud, Cloud::Sent(Some(sent_at)));
    assert_eq!(current.peers[0].scope, PeerScope::Excluded);
    assert_eq!(current.peers[0].receipt, Receipt::Unconfirmed);
    assert_eq!(current.peers[1].scope_at, Some(scope_at));
    assert_eq!(current.peers[1].receipt, Receipt::Received(Some(received)));
    assert_eq!(current.peers[2].scope_at, None);
    assert_eq!(current.peers[2].scope, PeerScope::Unknown);
    r.set_transfer(id(2), Transfer::default()).unwrap();
    assert_eq!(
        r.status_version(id(2)).data.unwrap().cloud,
        Cloud::Unconfirmed
    );
    assert!(
        r.status()
            .data
            .unwrap()
            .next_steps
            .contains(&NextStep::RecheckCloud)
    );
}

#[test]
fn explicit_scan_notice_does_not_reveal_names_or_old_success() {
    for policy in [Pending, Held, Failed] {
        let mut r = saved();
        r.set_policy(id(2), policy).unwrap();
        let detection = Detection {
            kind: DetectionKind::Credential,
            line: std::num::NonZeroUsize::new(2),
        };
        if policy == Held {
            r.set_detection(id(2), detection).unwrap();
        }
        let out = check(&r, Some(2), stable("風向\n東"));
        assert!(out.data.as_ref().unwrap().path.is_none());
        if policy == Failed {
            assert_eq!(out.exit_code(), 1);
            assert!(matches!(
                out.data.unwrap().state,
                PathStatus::Unverifiable {
                    reason: CheckFailure::ScanFailed,
                    ..
                }
            ));
            assert_eq!(r.status_version(id(2)).exit_code(), 1);
            assert!(r.status().data.unwrap().scans.is_empty());
            assert!(r.status().data.unwrap().scan_failed);
            continue;
        }
        assert_eq!(out.exit_code(), 0);
        let state = out.data.unwrap().state;
        let direct = r.status_version(id(2)).data.unwrap();
        let expected = if policy == Pending {
            ScanNotice::Pending
        } else {
            ScanNotice::Held(Some(detection))
        };
        for v in [state.current().unwrap(), &direct] {
            assert_eq!(v.id, id(2));
            assert_eq!(v.cloud, Cloud::Held(None));
            assert_eq!(v.scan, Some(expected));
            assert!(
                v.path.is_none()
                    && v.local.device.is_none()
                    && v.peers.is_empty()
                    && v.attachments.is_empty()
            );
        }
        assert_eq!(r.status().data.unwrap().scans, [(id(2), expected)]);
        assert_eq!(
            check(&r, Some(2), stable("別の内容"))
                .data
                .unwrap()
                .state
                .last_recorded_ref(),
            None
        );
    }
}

#[test]
fn media_requires_a_bound_original_and_the_complete_contents() {
    for verified in [false, true] {
        let mut r = Reader::default();
        let mut row = record(1, example(), "");
        row.body = Body::Image(Location::Local("原本名".into()));
        insert(&mut r, 2, None, Pending, row);
        if verified {
            r.bind_media(id(2), ORIGINAL, vec![0, 1, 2]).unwrap();
        } else {
            r.bind_instance(id(2), ORIGINAL).unwrap();
        }
        let inspect = |bytes: &[u8]| {
            check(
                &r,
                Some(2),
                DiskState::Stable {
                    instance: ORIGINAL,
                    bytes,
                },
            )
        };
        let out = inspect(&[0, 1, 2]);
        if verified {
            let current = out.data.unwrap().state;
            let current = current.current().unwrap();
            assert_eq!(current.cloud, Cloud::Held(None));
            assert!(current.path.is_none());
            assert!(inspect(&[0, 1, 3]).data.unwrap().state.current().is_none());
        } else {
            assert_eq!(out.exit_code(), 1);
            assert!(matches!(
                out.data.unwrap().state,
                PathStatus::Unverifiable {
                    reason: CheckFailure::NoComparison,
                    ..
                }
            ));
        }
    }
}

#[test]
fn status_checks_relative_paths_locks_invalid_ids_and_unavailable_contents() {
    let mut r = saved();
    let observation = || Observation {
        expected: Some(id(2)),
        checked_at: None,
        disk: stable("風向\n東"),
    };
    for bad in [
        "",
        ".",
        "C:\\仕事\\1.md",
        "../1.md",
        "/仕事/1.md",
        r"\\server\path",
        "仕事/../1.md",
        "仕事//1.md",
        "仕事/",
        "仕事/1.md:別名",
        "仕事/\n1.md",
    ] {
        assert_eq!(r.status_path(bad, observation()).exit_code(), 2);
    }
    let valid = r.status_path("仕事\\1.md", observation()).data.unwrap();
    assert!(valid.checked_at.is_none() && valid.state.current().is_some());
    assert_eq!(
        r.status_version(id(99)).error,
        Some(StatusError::RefNotFound)
    );
    r.prune(id(2)).unwrap();
    assert!(matches!(
        r.status_path(PATH, observation()).data.unwrap().state,
        PathStatus::Unverifiable {
            reason: CheckFailure::Pruned,
            ..
        }
    ));
    r.set_locked(true);
    assert_eq!(r.status().exit_code(), 4);
    assert_eq!(r.status_version(id(2)).exit_code(), 4);
    let locked = r.status_path(PATH, observation());
    assert_eq!(locked.error, Some(StatusError::VaultLocked));
    assert!(locked.data.is_none());
}

fn illustrated_note() -> Reader {
    let mut r = Reader::default();
    let mut note = record(1, example(), "原稿\n二行目");
    for (n, name) in [(2, "左右.png"), (3, "隠す.png"), (4, "奥.png")] {
        let path = format!("画像/{name}");
        note.attachments.push(Attachment {
            name: name.into(),
            location: Location::Local(path.clone()),
        });
        let mut image = record(n, example(), "");
        image.source.path = path.clone();
        image.body = Body::Image(Location::Local(path));
        insert(&mut r, n, None, Allowed, image);
    }
    insert(&mut r, 1, None, Allowed, note);
    insert(&mut r, 5, Some(1), Allowed, record(1, example(), "次稿"));
    for n in 2..=4 {
        r.link_attachment(id(1), (n - 2) as usize, id(n)).unwrap();
    }
    r
}

#[test]
fn linked_attachments_are_rechecked_in_every_show_and_status_view() {
    for policy in [Held, Pending, Failed, Allowed] {
        let mut r = illustrated_note();
        assert_eq!(r.show(Show::One(id(1))).data[0].attachments.len(), 3);
        if policy == Allowed {
            r.prune(id(3)).unwrap();
        } else {
            r.set_policy(id(3), policy).unwrap();
        }
        let status = r.status_version(id(1)).data.unwrap();
        assert_eq!(
            status.attachments.iter().map(|a| a.id).collect::<Vec<_>>(),
            [id(2), id(4)]
        );
        let ids = [id(1), id(5)];
        for q in [
            Show::One(id(1)),
            Show::Many(&ids),
            Show::Lines(id(1), 1..=1),
            Show::Compare(id(1), Compare::Current),
            Show::Compare(id(5), Compare::Version(id(1))),
        ] {
            let report = r.show(q);
            assert_eq!(report.exit_code(), 0);
            let item = report
                .data
                .iter()
                .find(|item| item.item.id == id(1))
                .unwrap();
            assert!(item.text.unwrap().starts_with("原稿"));
            let names: Vec<&str> = item.attachments.iter().map(|a| a.name).collect();
            assert_eq!(names, ["左右.png", "奥.png"]);
            for a in &item.attachments {
                assert!(!matches!(a.location,Location::Local(p) if p.contains("隠す")));
            }
        }
        r.set_policy(id(1), Held).unwrap();
        assert!(r.show(Show::One(id(1))).data.is_empty());
        assert!(r.status_version(id(1)).data.unwrap().attachments.is_empty());
        r.set_locked(true);
        assert_eq!(r.show(Show::One(id(1))).exit_code(), 4);
        assert_eq!(r.status_version(id(1)).exit_code(), 4);
    }
}

#[test]
fn attachment_delivery_stays_on_the_linked_version_even_with_a_same_name_successor() {
    let mut r = illustrated_note();
    r.set_transfer(id(1), sent()).unwrap();
    r.set_transfer(
        id(2),
        Transfer {
            cloud: Cloud::Pending(None),
            peers: vec![],
        },
    )
    .unwrap();
    let mut revision = record(2, example(), "");
    revision.source.path = "画像/左右.png".into();
    revision.body = Body::Image(Location::Local("画像/左右.png".into()));
    insert(&mut r, 6, Some(2), Allowed, revision);
    r.set_transfer(id(6), sent()).unwrap();
    assert_eq!(
        r.link_attachment(id(1), 0, id(6)),
        Err(StatusError::InvalidArgument)
    );
    let original = r.status_version(id(1)).data.unwrap();
    assert_eq!(original.cloud, Cloud::Sent(Some(example())));
    assert_eq!(original.attachments[0].id, id(2));
    assert_eq!(original.attachments[0].cloud, Cloud::Pending(None));
    assert_eq!(original.attachments[1].cloud, Cloud::Unconfirmed);
    assert!(r.status_version(id(5)).data.unwrap().attachments.is_empty());
    r.set_policy(id(2), Held).unwrap();
    let out = r.show(Show::One(id(1)));
    assert_eq!(out.data[0].attachments.len(), 2);
}

#[test]
fn summary_keeps_local_and_cloud_capacity_independent_and_does_not_probe_files() {
    let mut r = saved();
    r.set_sync_status(None, true);
    r.set_transfer(
        id(2),
        Transfer {
            cloud: Cloud::Pending(None),
            peers: vec![],
        },
    )
    .unwrap();
    for cloud_full in [false, true] {
        let full = Capacity {
            used_bytes: Some(80),
            history_bytes: Some(30),
            available_bytes: Some(0),
            reclaimable_bytes: Some(10),
        };
        let unknown = Capacity::default();
        let storage = if cloud_full {
            Storage {
                local: unknown,
                cloud: full,
            }
        } else {
            Storage {
                local: full,
                cloud: unknown,
            }
        };
        r.set_health(VaultHealth {
            scope: SyncScope::Selected,
            storage,
            quarantines: vec![Quarantine { id: 11, at: None }],
            recording_failures: vec![RecordingFailure {
                reason: RecordingError::ReadFailed,
                at: Some(example()),
            }],
            ..Default::default()
        });
        let report = r.status();
        assert_eq!(report.exit_code(), 0);
        assert_eq!(report.coverage.last_cloud_check, None);
        assert_eq!(
            report.coverage.issues,
            [Issue {
                code: Reason::SyncUnverified,
                request_index: None
            }]
        );
        let overview = report.data.unwrap();
        assert_eq!(overview.health.storage, storage);
        assert_eq!(overview.pending, [id(2)]);
        assert_eq!(
            overview.next_steps.contains(&NextStep::FreeLocalSpace),
            !cloud_full
        );
        assert_eq!(
            overview.next_steps.contains(&NextStep::FreeCloudSpace),
            cloud_full
        );
        assert!(overview.next_steps.contains(&NextStep::RetryRecording));
        assert!(overview.next_steps.contains(&NextStep::ReviewQuarantine));
    }
}

#[test]
fn holds_block_delivery_for_the_path_and_leave_version_history_intact() {
    let mut r = saved();
    for (reason, failure, step) in [
        (
            HoldReason::IdentityUnknown,
            CheckFailure::IdentityUnknown,
            NextStep::ReviewIdentity,
        ),
        (
            HoldReason::WriteInDoubt,
            CheckFailure::WriteInDoubt,
            NextStep::ReviewWrite,
        ),
    ] {
        let hold = Hold {
            id: HoldId(3),
            reason,
            since: Some(example()),
        };
        r.set_hold("仕事\\1.md", Some(hold)).unwrap();
        let overview = r.status().data.unwrap();
        assert_eq!(overview.holds, [hold]);
        assert!(overview.next_steps.contains(&step));
        let out = check(&r, Some(2), stable("風向\n東"));
        assert_eq!(out.error, Some(StatusError::IoError));
        assert!(
            matches!(out.data.unwrap().state,PathStatus::Unverifiable{reason,..} if reason==failure)
        );
        assert_eq!(
            r.status_version(id(2)).data.unwrap().cloud,
            Cloud::Sent(Some(example()))
        );
    }
    r.set_hold(PATH, None).unwrap();
    assert!(
        check(&r, Some(2), stable("風向\n東"))
            .data
            .unwrap()
            .state
            .current()
            .is_some()
    );
}

#[test]
fn never_downloaded_content_is_not_a_confirmed_local_deletion() {
    for body in [
        Body::Image(Location::NotDownloaded),
        Body::Pdf(Location::NotDownloaded),
        Body::NotDownloaded,
    ] {
        let mut r = Reader::default();
        let mut row = record(1, example(), "");
        row.body = body;
        insert(&mut r, 2, None, Allowed, row);
        r.set_transfer(id(2), sent()).unwrap();
        let result = check(&r, Some(2), DiskState::Absent);
        assert_eq!(result.exit_code(), 1);
        assert!(matches!(
            result.data.unwrap().state,
            PathStatus::Unverifiable {
                reason: CheckFailure::NotDownloaded,
                ..
            }
        ));
        assert_eq!(
            r.status_version(id(2)).data.unwrap().local.state,
            LocalState::NotDownloaded
        );
    }
}

#[test]
fn receipt_without_application_to_the_path_is_not_a_local_disappearance() {
    let mut r = Reader::default();
    let mut remote = record(1, example(), "受信済み");
    remote.source.received_at = Some(now().timestamp());
    insert(&mut r, 2, None, Allowed, remote);
    let out = check(&r, Some(2), DiskState::Absent);
    assert_eq!(out.exit_code(), 1);
    assert!(out.data.unwrap().state.current().is_none());
    r.bind_instance(id(2), ORIGINAL).unwrap();
    let out = check(&r, Some(2), DiskState::Absent);
    assert!(matches!(
        out.data.unwrap().state,
        PathStatus::Unrecorded {
            reason: UnrecordedReason::Deleted,
            ..
        }
    ));
}
