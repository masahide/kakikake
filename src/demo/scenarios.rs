//! 検索範囲・閲覧方針を試す架空の記録。時刻は日本時間、スキャン結果は入力として与える。
use super::*;

pub(super) fn note(first: &str, path: &str, recorded_at: Timestamp, text: &str) -> Record {
    Record {
        file: FileId(lookup(first).0),
        source: Source {
            path: path.into(),
            device: "自宅".into(),
            saved_at: None,
            recorded_at,
            received_at: None,
        },
        change: Change::Created,
        body: Body::Text(text.into()),
        attachments: vec![],
    }
}

pub(super) fn put(reader: &mut Fixture, name: &str, parent: Option<&str>, mut record: Record) {
    if parent.is_some() && record.change == Change::Created {
        record.change = Change::Modified;
    }
    add_record(
        reader,
        lookup(name),
        parent.map(lookup),
        ScanState::Allowed,
        record,
    );
}

pub(super) fn history(reader: &mut Fixture) {
    let september: Timestamp = "2026-09-28T15:00:00+09:00".parse().unwrap();
    let older = |at, text| note("r0", "通販/調査.md", at, text);
    put(
        reader,
        "r0",
        None,
        older(september, "商品名が2行になると、値段が枠の下に隠れた"),
    );
    put(
        reader,
        "r1",
        Some("r0"),
        older(
            september + Duration::from_secs(3600),
            "枠の高さと行間を再検討する",
        ),
    );

    let mut parent = None;
    for n in 1..=20 {
        let name = format!("h{n}");
        let text = format!("画面案 第{n}稿\n商品名と値段を一緒に表示する");
        let at = afternoon() + Duration::from_secs(n * 60);
        put(
            reader,
            &name,
            parent.as_deref(),
            note("h1", "パン屋/調査メモ.md", at, &text),
        );
        parent = Some(name);
    }

    let delivery = |minute: u64, text| {
        note(
            "d1",
            "記録/引き渡し.md",
            afternoon() + Duration::from_secs(minute * 60),
            text,
        )
    };
    put(reader, "d1", None, delivery(30, "納品は金曜日の予定"));
    put(reader, "d2", Some("d1"), delivery(35, "納品は木曜日に変更"));
    let mut deleted = delivery(40, "");
    deleted.body = Body::Deleted;
    deleted.change = Change::Deleted;
    put(reader, "d3", Some("d2"), deleted);
}

pub(super) fn restricted(reader: &mut Fixture, scenario: Scenario) {
    let mut original = note(
        "s1",
        "内海/波音.md",
        afternoon(),
        "見出しの余白を確認する\n灯台のしおり",
    );
    original.source.device = "浜辺端末".into();
    let policy = if scenario == Scenario::Pending {
        ScanState::Pending
    } else {
        ScanState::Held
    };
    add_record(reader, lookup("s1"), None, policy, original);
    if scenario == Scenario::Pending {
        return;
    }
    let revised = note(
        "s1",
        "編集/レイアウト.md",
        afternoon() + Duration::from_secs(300),
        "見出しの余白を確認する",
    );
    put(reader, "s2", Some("s1"), revised);
    if scenario == Scenario::Partial {
        let mut failed = note(
            "t1",
            "別件/資料.md",
            afternoon() + Duration::from_secs(600),
            "",
        );
        failed.body = Body::Unreadable;
        put(reader, "t1", None, failed);
    }
}

pub(super) fn conflict(reader: &mut Fixture) {
    let draft = |seconds, text| {
        note(
            "c0",
            "航路/観測.md",
            afternoon() + Duration::from_secs(seconds),
            text,
        )
    };
    put(reader, "c0", None, draft(0, "朝の風向を確認する"));
    put(reader, "c1", Some("c0"), draft(60, "朝は南風"));
    let mut other = draft(60, "朝は北風");
    other.source.device = "外出先".into();
    put(reader, "c2", Some("c0"), other);
}

pub(super) fn practice(reader: &mut Fixture) {
    use Change::{Appended, Created, Modified};
    let start: Timestamp = "2026-12-28T15:00:00+09:00".parse().unwrap();
    let mut text = String::new();
    let mut parent = None;
    for (id, minute, change, edit) in [
        (
            "p1",
            6,
            Created,
            "野外録音の下見\n橋の下で風切り音が入った。",
        ),
        (
            "p2",
            11,
            Appended,
            "風防を付けて同じ場所で30秒録り直してみよう。",
        ),
        (
            "p3",
            20,
            Modified,
            "読書会の案内図\n試し刷りで地図の凡例が端で切れた。",
        ),
        (
            "p4",
            24,
            Appended,
            "余白を12ミリに広げると凡例まで印刷できた。",
        ),
        (
            "p5",
            32,
            Appended,
            "次は駅の北口から矢印だけで会場に着けるか、現地で確認する。",
        ),
    ] {
        if change == Appended {
            text.push('\n');
        } else {
            text.clear();
        }
        text.push_str(edit);
        let at = start + Duration::from_secs(minute * 60);
        let mut row = note("p1", "メモ.md", at, &text);
        row.change = change;
        put(reader, id, parent, row);
        parent = Some(id);
    }

    let images = start + Duration::from_secs(3600);
    for n in 1..=28 {
        let id = format!("x{n}");
        let at = images + Duration::from_secs((n - 1) * 60);
        let mut row = note(&id, &format!("別件/{n}.png"), at, "");
        row.body = Body::Image(Location::NotDownloaded);
        put(reader, &id, None, row);
    }
}
