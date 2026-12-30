//! 固定した朝の架空の入力。ファイルシステムや実際の時計にはアクセスしない。
mod ids;
mod scenarios;
mod status;

use jiff::{
    Timestamp, Zoned,
    tz::{TimeZone, offset},
};
use kakikake::{
    history::{ParentEdge, Version, VersionId},
    policy::ScanState,
    query::{Body, Change, FileId, Location, Reader, Record, Source},
};
use std::time::Duration;

pub use ids::{id, label, lookup, record_bound};
use status::Fixture;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scenario {
    Standard,
    Missing,
    History,
    Withheld,
    Pending,
    Partial,
    Unverified,
    Locked,
    Conflict,
    Unrecorded,
    Recorded,
    // 既存のデモ用カーソルが使う識別順を保つため末尾に追加する。
    Quota,
    Practice,
}

pub fn local(time: Timestamp) -> Zoned {
    time.to_zoned(TimeZone::fixed(offset(9)))
}

pub fn morning() -> Zoned {
    local("2026-12-29T09:00:00+09:00".parse().unwrap())
}

fn afternoon() -> Timestamp {
    "2026-12-28T17:00:00+09:00".parse().unwrap()
}

pub fn reader(scenario: Scenario) -> Reader {
    fixture(scenario, None).reader
}

pub fn fixture(scenario: Scenario, path: Option<&str>) -> Fixture {
    let mut input = Fixture::new(path);
    if scenario != Scenario::Practice {
        input.reader.set_sync_status(
            Some("2026-12-29T08:31:00+09:00".parse().unwrap()),
            scenario == Scenario::Unverified,
        );
    }
    match scenario {
        Scenario::Standard | Scenario::Unverified => morning_records(&mut input, true),
        Scenario::Missing => morning_records(&mut input, false),
        Scenario::History => scenarios::history(&mut input),
        Scenario::Withheld | Scenario::Pending | Scenario::Partial => {
            scenarios::restricted(&mut input, scenario)
        }
        Scenario::Locked => input.reader.set_locked(true),
        Scenario::Conflict => scenarios::conflict(&mut input),
        Scenario::Recorded | Scenario::Unrecorded | Scenario::Quota => {
            status::bakery(&mut input, scenario)
        }
        Scenario::Practice => scenarios::practice(&mut input),
    }
    input.health(scenario);
    input
}

fn add_record(
    reader: &mut Fixture,
    id: VersionId,
    parent: Option<VersionId>,
    policy: ScanState,
    record: Record,
) {
    let version = Version {
        id,
        parents: parent
            .into_iter()
            .map(|p| (p, ParentEdge::Direct))
            .collect(),
        policy,
    };
    reader.insert(version, record);
}

fn morning_records(reader: &mut Fixture, include_draft: bool) {
    let received = "2026-12-29T08:30:00+09:00".parse().unwrap();
    let start = afternoon();
    let mut add = |n, parent: Option<u32>, seconds, path: String, body, change| {
        let file = if n <= 25 { 0 } else { n };
        let record = Record {
            file: FileId(u128::from(file).to_be_bytes()),
            source: Source {
                path,
                device: "自宅".into(),
                saved_at: None,
                recorded_at: start + Duration::from_secs(seconds),
                received_at: Some(received),
            },
            body,
            change,
            attachments: vec![],
        };
        add_record(reader, id(n), parent.map(id), ScanState::Allowed, record);
    };
    let path = "作業中.md";
    let mut parent = None;
    if include_draft {
        add(
            0,
            None,
            10 * 60,
            path.into(),
            Body::Text(
                "くるみパンの注文画面\nスマホで値段が見えない。商品名を短くしてみよう".into(),
            ),
            Change::Created,
        );
        parent = Some(0);
    }
    let mut review = String::new();
    for (n, line) in REVIEW.lines().enumerate() {
        let n = n as u32 + 1;
        let change = match (n, parent) {
            (1, None) => Change::Created,
            (1, Some(_)) => Change::Modified,
            _ => Change::Appended,
        };
        if !review.is_empty() {
            review.push('\n');
        }
        review.push_str(line);
        add(
            n,
            parent,
            (20 + u64::from(n)) * 60,
            path.into(),
            Body::Text(review.clone()),
            change,
        );
        parent = Some(n);
    }
    for n in 1..=1000 {
        add(
            25 + n,
            None,
            3600 + u64::from(n - 1) * 3600 / 1000,
            format!("別件/{n}.png"),
            Body::Image(Location::NotDownloaded),
            Change::Created,
        );
    }
}

const REVIEW: &str = "レビューの下書き
『水辺を歩く』を読む
この本の地図には、最短の道が描かれていない。
川に沿って、寄り道の順に町を紹介している。
最初の見開きは駅前の小さな橋。
次のページには階段の絵がある。
降りると川の音が近づく、と短く添えてある。
写真の大半は人の目の高さから撮られている。
見上げたときの空が広い。
朝の章では、橋の下に光が反射する。
昼の章では、同じ橋に自転車の影が伸びる。
夕方の写真には対岸の窓だけが光る。
一日の違いを同じ場所で見比べられる。
欄外のスケッチにも触れたい。
ベンチの向きまで小さく描き込まれている。
木陰で休める場所を探すときに役立ちそうだ。
一方で、縮尺の違う地図が続く。
歩く距離は少しつかみにくい。
巻末には駅からの所要時間がまとまっている。
この表は最初に案内してもよさそうだ。
紹介する写真は橋の見開きから選ぶ。
引用に使うページ番号は要確認。
見出し案は『同じ橋を三度見る』。
結びでは寄り道の楽しさに戻る。
次の稿では朝の描写をもう少し短くする。";
