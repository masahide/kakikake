//! CLI仕様「試作で比べる探し方」の7配置で、概要と詳細の両方を確認する。
use jiff::Zoned;
use kakikake::{
    history::{ParentEdge, Version, VersionId},
    policy::ScanState,
    query::{Body, Change, Day, FileId, Location, LogQuery, Reader, Record, Show, Source},
};
use std::collections::BTreeSet;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
enum Layout {
    Standard,
    OneFolder,
    FirstImageAt16,
    ManyFolders,
    FirstImageAt1746,
    NoteOnly,
    ReuseNote,
}

// r1..r3, v1..v25, x1..x1000 の順に連番を割り当てる。
fn id(n: u32) -> VersionId {
    VersionId(u128::from(n).to_be_bytes())
}

fn yesterday(layout: Layout) -> Reader {
    use Layout::*;
    let mut reader = Reader::default();
    let start = "2026-12-28T16:00:00+09:00"
        .parse::<jiff::Timestamp>()
        .unwrap();
    let reuse = matches!(layout, ReuseNote);
    let mut insert = |n, parent: Option<u32>, file: u32, seconds, mut path: String, body| {
        if matches!(layout, OneFolder | FirstImageAt16) {
            path = format!("仕事/{}", path.rsplit('/').next().unwrap());
        }
        let version = Version {
            id: id(n),
            parents: parent
                .into_iter()
                .map(|p| (id(p), ParentEdge::Direct))
                .collect(),
            policy: ScanState::Allowed,
        };
        let record = Record {
            file: FileId(u128::from(file).to_be_bytes()),
            source: Source {
                path,
                device: "自宅".into(),
                saved_at: None,
                recorded_at: start + Duration::from_secs(seconds),
                received_at: None,
            },
            change: if parent.is_some() {
                Change::Modified
            } else {
                Change::Created
            },
            body,
            attachments: Vec::new(),
        };
        reader.insert(version, record).unwrap();
    };
    if !matches!(layout, NoteOnly | ReuseNote) {
        insert(
            1,
            None,
            1,
            40 * 60,
            "パン屋/商品一覧.png".into(),
            Body::Image(Location::NotDownloaded),
        );
        insert(
            3,
            None,
            3,
            80 * 60,
            "作業日誌.md".into(),
            Body::Text("急ぎのレビューに移る".into()),
        );
    }
    let path = if reuse {
        "作業中.md"
    } else {
        "パン屋/調査メモ.md"
    };
    insert(
        2,
        None,
        2,
        70 * 60,
        path.into(),
        Body::Text("商品名を短くしてみよう".into()),
    );
    let path = if reuse {
        "作業中.md"
    } else {
        "レビュー/下書き.md"
    };
    let mut parent = reuse.then_some(2);
    for n in 1..=25 {
        insert(
            3 + n,
            parent,
            if reuse { 2 } else { 4 },
            (80 + u64::from(n)) * 60,
            path.into(),
            Body::Text(format!("下書き 第{n}稿")),
        );
        parent = Some(3 + n);
    }
    for n in 1..=1000 {
        let seconds = match (layout, n) {
            (FirstImageAt16, 1) => 0,
            (FirstImageAt1746, 1) => 106 * 60,
            _ => 7200 + u64::from(n - 1) * 3600 / 1000,
        };
        let path = if matches!(layout, ManyFolders) {
            format!("別件{n}/画像.png")
        } else {
            format!("別件/{n}.png")
        };
        insert(
            28 + n,
            None,
            28 + n,
            seconds,
            path,
            Body::Image(Location::NotDownloaded),
        );
    }
    reader
}

fn morning() -> Zoned {
    "2026-12-29T09:00:00+09:00"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(9)))
}

#[test]
fn changes_outside_the_hourly_samples_remain_in_the_details() {
    use Layout::*;
    for (layout, samples) in [
        (Standard, vec![1, 2, 3]),
        (OneFolder, vec![1, 2, 3]),
        (FirstImageAt16, vec![1, 2, 3]),
        (ManyFolders, vec![1, 2, 3]),
        (FirstImageAt1746, vec![1, 3]),
        (NoteOnly, vec![2]),
        (ReuseNote, vec![]),
    ] {
        let mut reader = yesterday(layout);
        let q = LogQuery {
            day: Day::Yesterday,
            ..Default::default()
        };
        let now = morning();
        let count = if matches!(layout, NoteOnly | ReuseNote) {
            1026
        } else {
            1028
        };
        let mut seen = BTreeSet::new();
        let mut next = None;
        for page in 1..=52 {
            let result = reader.log(&q, &now, next.take());
            assert_eq!(result.exit_code(), 0, "{layout:?}");
            let data = result.data;
            if page == 1 {
                let hours = data.overview.unwrap();
                assert_eq!(hours.iter().map(|h| h.count).sum::<usize>(), count);
                let notes = hours
                    .iter()
                    .flat_map(|hour| {
                        assert!(hour.samples.len() <= 3);
                        hour.samples.iter().map(|s| s.id)
                    })
                    .filter(|key| *key <= id(3))
                    .collect::<Vec<_>>();
                assert_eq!(
                    notes,
                    samples.iter().copied().map(id).collect::<Vec<_>>(),
                    "{layout:?}"
                );
            } else {
                assert!(data.overview.is_none());
            }
            assert_eq!(
                data.items.len(),
                if page == 52 { count - 51 * 20 } else { 20 }
            );
            for entry in data.items {
                assert!(seen.insert(entry.item.id));
                if entry.item.id == id(2) {
                    assert_eq!(page, 52);
                }
            }
            next = data.next_cursor;
            assert_eq!(next.is_some(), page < 52);
        }
        assert_eq!(seen.len(), count);
        assert!(seen.contains(&id(2)));
        let opened = reader.show(Show::One(id(2)));
        assert_eq!(opened.exit_code(), 0);
        assert_eq!(opened.data[0].text, Some("商品名を短くしてみよう"));
    }
}

#[test]
fn one_more_save_displaces_one_more_clue_from_the_first_page() {
    let mut reader = yesterday(Layout::Standard);
    for (edits, expected) in [(18, vec![id(2), id(3)]), (19, vec![id(3)]), (20, vec![])] {
        let q = LogQuery {
            day: Day::Yesterday,
            // v19 の直前なら日誌 r3 の後に v1..v18 が並ぶ。
            before: Some(id(3 + edits + 1)),
            ..Default::default()
        };
        let result = reader.log(&q, &morning(), None);
        assert_eq!(result.exit_code(), 0);
        assert_eq!(result.data.items.len(), 20);
        let visible = result
            .data
            .items
            .iter()
            .map(|r| r.item.id)
            .filter(|key| *key <= id(3))
            .collect::<Vec<_>>();
        assert_eq!(visible, expected);
    }
}
