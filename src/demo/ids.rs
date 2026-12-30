//! 固定デモの短い名前とReaderのIDの対応。既存の r2, v1..v25, x1..x1000 の番号を保つ。
use kakikake::history::VersionId;

const SERIES: &[(char, u32, u32)] = &[
    ('r', 2, 2),
    ('v', 1, 25),
    ('x', 1, 1000),
    ('h', 1, 20),
    ('r', 0, 1),
    ('d', 1, 3),
    ('s', 1, 2),
    ('t', 1, 1),
    ('c', 0, 2),
    ('r', 4, 5),
    ('a', 1, 2),
    ('m', 1, 1),
    ('p', 1, 5),
];

pub fn id(n: u32) -> VersionId {
    VersionId(u128::from(n).to_be_bytes())
}

pub fn label(id: VersionId) -> String {
    let mut position = u128::from_be_bytes(id.0);
    for &(prefix, first, last) in SERIES {
        let count = u128::from(last - first + 1);
        if position < count {
            return format!("{prefix}{}", u128::from(first) + position);
        }
        position -= count;
    }
    unreachable!("デモに未登録のIDです")
}

pub fn lookup(name: &str) -> VersionId {
    let mut base = 0;
    for &(prefix, first, last) in SERIES {
        if let Some(n) = name
            .strip_prefix(prefix)
            .and_then(|s| s.parse::<u32>().ok())
            && (first..=last).contains(&n)
        {
            let key = id(base + (n - first));
            if label(key) == name {
                return key;
            }
        }
        base += last - first + 1;
    }
    // 未知の名前はReaderの未発見・部分成功の判定に渡す。原入力は返さない。
    id(u32::MAX)
}

pub fn record_bound() -> u32 {
    SERIES
        .iter()
        .map(|&(_, first, last)| last - first + 1)
        .sum()
}

#[test]
fn demo_names_and_ids_are_unique_and_round_trip() {
    for n in 0..record_bound() {
        assert_eq!(lookup(&label(id(n))), id(n));
    }
    for invalid in ["r3", "v0", "x1001", "h01", "d+1", "s0", "t2", "c3", ""] {
        assert_eq!(lookup(invalid), id(u32::MAX));
    }
}
