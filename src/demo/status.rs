//! デモの照合入力。指定したパスだけ、版の登録と別に作業中の内容を用意する。
use super::*;
use kakikake::query::{
    Capacity, CheckFailure, Cloud, Detection, DetectionKind, DiskState, Hold, HoldId, HoldReason,
    InstanceId, Observation, PathCheck, Peer, PeerScope, Quarantine, Receipt, RecordingError,
    RecordingFailure, StatusReport, Storage, SyncScope, SyncStop, SyncStopReason, Transfer,
    VaultHealth,
};
use scenarios::{note, put};

const NOTE: &str = "パン屋/調査メモ.md";
const EDIT: &str = "注文画面の幅を広げる";

pub struct Fixture {
    pub reader: Reader,
    path: Option<String>,
    expected: Vec<VersionId>,
    disk: Sample,
    checked_at: Timestamp,
}

enum Sample {
    Present(InstanceId, Vec<u8>),
    Absent,
    Failed(CheckFailure),
}

fn today(hour: u8, minute: u8) -> Timestamp {
    morning()
        .date()
        .at(hour as i8, minute as i8, 0, 0)
        .to_zoned(TimeZone::fixed(offset(9)))
        .unwrap()
        .timestamp()
}

impl Fixture {
    pub(super) fn new(path: Option<&str>) -> Self {
        Self {
            reader: Reader::default(),
            path: path.map(|s| s.replace('\\', "/")),
            expected: vec![],
            disk: Sample::Absent,
            checked_at: morning().timestamp(),
        }
    }

    pub(super) fn insert(&mut self, version: Version, record: Record) {
        let id = version.id;
        let selected = self.path.as_deref() == Some(&record.source.path);
        // デモでは親から順に登録。改名前の親だけを外し、並行する枝を残す。
        self.expected
            .retain(|old| !version.parents.contains_key(old));
        if selected {
            self.expected.push(id);
            self.disk = match &record.body {
                Body::Text(text) => {
                    // 架空の実体番号。版を保存し直しても同じファイルなら同じ番号になる。
                    let mut instance = record.file.0;
                    instance[0] = 0xa1;
                    Sample::Present(InstanceId(instance), text.as_bytes().to_vec())
                }
                Body::Deleted
                | Body::NotDownloaded
                | Body::Image(Location::NotDownloaded)
                | Body::Pdf(Location::NotDownloaded) => Sample::Absent,
                _ => Sample::Failed(CheckFailure::Unavailable),
            };
        } else if self.expected.is_empty() {
            self.disk = Sample::Absent;
        }
        self.reader
            .insert(version, record)
            .expect("固定デモの履歴が不正です");
        if selected && let Sample::Present(instance, _) = self.disk {
            self.reader.bind_instance(id, instance).unwrap();
        }
    }

    pub fn check(&self) -> StatusReport<PathCheck<'_>> {
        let disk = match &self.disk {
            Sample::Present(instance, bytes) => DiskState::Stable {
                instance: *instance,
                bytes,
            },
            Sample::Absent => DiskState::Absent,
            Sample::Failed(reason) => DiskState::Unverifiable(*reason),
        };
        self.reader.status_path(
            self.path.as_deref().unwrap_or_default(),
            Observation {
                expected: self.expected.iter().copied(),
                checked_at: Some(self.checked_at),
                disk,
            },
        )
    }

    pub(super) fn health(&mut self, scenario: Scenario) {
        let mut health = VaultHealth::default();
        if matches!(
            scenario,
            Scenario::Standard
                | Scenario::Missing
                | Scenario::Unverified
                | Scenario::Unrecorded
                | Scenario::Recorded
                | Scenario::Quota
        ) {
            health.device = Some("ノートPC".into());
        }
        match scenario {
            Scenario::Unverified => {
                self.reader.set_last_sync_success(Some(today(8, 30)));
                self.reader.set_sync_stop(Some(SyncStop {
                    reason: SyncStopReason::AuthExpired,
                    at: Some(today(8, 45)),
                }));
            }
            Scenario::Recorded | Scenario::Quota => {
                self.reader.set_last_sync_success(Some(today(8, 31)));
                if scenario == Scenario::Quota {
                    health.storage.cloud.available_bytes = Some(0);
                    self.reader.set_sync_stop(Some(SyncStop {
                        reason: SyncStopReason::CloudFull,
                        at: Some(today(9, 13)),
                    }));
                }
            }
            _ => {}
        }
        if matches!(scenario, Scenario::Withheld | Scenario::Partial) {
            self.reader
                .set_detection(
                    lookup("s1"),
                    Detection {
                        kind: DetectionKind::Other,
                        line: std::num::NonZeroUsize::new(2),
                    },
                )
                .unwrap();
        }
        if scenario == Scenario::Partial {
            health.scope = SyncScope::Selected;
            health.scope_at = Some(today(8, 31));
            health.storage = Storage {
                local: Capacity {
                    used_bytes: Some(4096),
                    history_bytes: Some(512),
                    available_bytes: Some(0),
                    reclaimable_bytes: Some(0),
                },
                cloud: Capacity::default(),
            };
            health.quarantines.push(Quarantine {
                id: 1,
                at: Some(today(8, 20)),
            });
            health.recording_failures.push(RecordingFailure {
                at: Some(today(8, 25)),
                reason: RecordingError::NoSpace,
            });
            self.reader
                .set_transfer(
                    lookup("s2"),
                    Transfer {
                        cloud: Cloud::Pending(None),
                        peers: vec![],
                    },
                )
                .unwrap();
        }
        self.reader.set_health(health);
    }
}

pub(super) fn bakery(input: &mut Fixture, scenario: Scenario) {
    let recorded = matches!(scenario, Scenario::Recorded | Scenario::Quota);
    input.checked_at = if recorded { today(9, 13) } else { today(9, 10) };
    let mut old = note(
        "r2",
        NOTE,
        afternoon() + Duration::from_secs(600),
        "注文画面の幅を縮める",
    );
    old.source.received_at = Some(today(8, 30));
    put(input, "r2", None, old);
    input
        .reader
        .set_transfer(
            lookup("r2"),
            Transfer {
                cloud: Cloud::Sent(Some(afternoon() + Duration::from_secs(720))),
                peers: vec![],
            },
        )
        .unwrap();
    if !recorded {
        before_recording(input);
        return;
    }
    let mut saved = note("r2", NOTE, today(9, 10), EDIT);
    saved.source.device = "ノートPC".into();
    put(input, "r4", Some("r2"), saved);
    input.reader.set_sync_status(Some(today(9, 12)), false);
    input
        .reader
        .set_transfer(
            lookup("r4"),
            Transfer {
                cloud: Cloud::Sent(Some(today(9, 12))),
                peers: vec![Peer {
                    device: "自宅".into(),
                    scope: PeerScope::Excluded,
                    scope_at: Some(today(8, 31)),
                    receipt: Receipt::Unconfirmed,
                }],
            },
        )
        .unwrap();

    // 資料はメモに関連付けない。関連が確認済みの別の原稿と画像も用意する。
    image(
        input,
        "r5",
        "パン屋/資料.png",
        today(9, 11),
        ScanState::Pending,
        vec![],
    );
    illustration(input);
}

fn illustration(input: &mut Fixture) {
    let mut draft = note("a1", "図版/案内.md", today(8, 50), "案内板の図版を確認する");
    draft.source.device = "ノートPC".into();
    draft.attachments.push(kakikake::query::Attachment {
        name: "見本.png".into(),
        location: Location::Local("図版/見本.png".into()),
    });
    put(input, "a1", None, draft);
    image(
        input,
        "a2",
        "図版/見本.png",
        today(8, 55),
        ScanState::Allowed,
        vec![Peer {
            device: "作業室".into(),
            scope: PeerScope::Unknown,
            scope_at: None,
            receipt: Receipt::Unconfirmed,
        }],
    );
    input
        .reader
        .link_attachment(lookup("a1"), 0, lookup("a2"))
        .unwrap();
    input
        .reader
        .set_transfer(
            lookup("a1"),
            Transfer {
                cloud: Cloud::Sent(Some(today(9, 0))),
                peers: vec![Peer {
                    device: "作業室".into(),
                    scope: PeerScope::Excluded,
                    scope_at: Some(today(9, 8)),
                    receipt: Receipt::Received(Some(today(9, 3))),
                }],
            },
        )
        .unwrap();
}

fn image(
    input: &mut Fixture,
    name: &str,
    path: &str,
    at: Timestamp,
    policy: ScanState,
    peers: Vec<Peer>,
) {
    let mut row = note(name, path, at, "");
    row.source.device = "ノートPC".into();
    row.body = Body::Image(Location::Local(path.into()));
    let id = lookup(name);
    add_record(input, id, None, policy, row);
    let instance = InstanceId(if policy == ScanState::Pending {
        [3; 16]
    } else {
        [4; 16]
    });
    let bytes = vec![0x89, 0x50, 0x4e, 0x47, instance.0[0]];
    if input.path.as_deref() == Some(path) {
        input
            .reader
            .bind_media(id, instance, bytes.clone())
            .unwrap();
        input.disk = Sample::Present(instance, bytes);
    }
    let cloud = if policy == ScanState::Pending {
        Cloud::Held(Some(at))
    } else {
        Cloud::Pending(Some(at))
    };
    input
        .reader
        .set_transfer(id, Transfer { cloud, peers })
        .unwrap();
}

fn before_recording(input: &mut Fixture) {
    let mut missing = note("m1", "パン屋/消失.md", today(8, 45), "印刷用メモ");
    missing.source.device = "ノートPC".into();
    put(input, "m1", None, missing);
    for (id, path, reason) in [
        (1, "パン屋/置換.md", HoldReason::IdentityUnknown),
        (2, "パン屋/書込中.md", HoldReason::WriteInDoubt),
    ] {
        input
            .reader
            .set_hold(
                path,
                Some(Hold {
                    id: HoldId(id),
                    reason,
                    since: Some(today(9, 5)),
                }),
            )
            .unwrap();
    }
    match input.path.as_deref() {
        Some(NOTE) => {
            if let Sample::Present(_, bytes) = &mut input.disk {
                bytes.copy_from_slice(EDIT.as_bytes());
            }
        }
        Some("パン屋/消失.md") => input.disk = Sample::Absent,
        Some("パン屋/新規.md") => {
            input.disk = Sample::Present(InstanceId([6; 16]), b"draft".to_vec())
        }
        Some("パン屋/保存中.md") => input.disk = Sample::Failed(CheckFailure::Resaving),
        Some("パン屋/拒否.md") => input.disk = Sample::Failed(CheckFailure::AccessDenied),
        Some("パン屋/未確認.md") => input.disk = Sample::Failed(CheckFailure::Unavailable),
        Some("パン屋/判定失敗.md") => input.disk = Sample::Failed(CheckFailure::ScanFailed),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kakikake::query::{PathStatus, UnrecordedReason};

    #[test]
    fn the_observation_starts_with_both_branches() {
        let input = fixture(Scenario::Conflict, Some("航路/観測.md"));
        assert_eq!(input.expected, [lookup("c1"), lookup("c2")]);
    }

    #[test]
    fn same_instance_size_and_check_time_do_not_establish_a_match() {
        let mut input = fixture(Scenario::Unrecorded, Some(NOTE));
        let edited = input.check().data.unwrap();
        let checked_at = edited.checked_at;
        assert!(matches!(
            edited.state,
            PathStatus::Unrecorded {
                reason: UnrecordedReason::Modified,
                ..
            }
        ));
        // 実体・バイト数・時刻はそのままで、記録した時の内容だけに戻す。
        let Sample::Present(_, bytes) = &mut input.disk else {
            panic!("照合対象がありません")
        };
        bytes.copy_from_slice("注文画面の幅を縮める".as_bytes());
        let original = input.check().data.unwrap();
        assert_eq!(original.checked_at, checked_at);
        let version = original.state.current().unwrap();
        assert_eq!(version.id, lookup("r2"));
        assert!(matches!(version.cloud, Cloud::Sent(_)));
    }
}
