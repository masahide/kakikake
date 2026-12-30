use super::*;
use kakikake::{
    history::Version,
    policy::ScanState,
    query::{Body, Change, FileId, Reader, Record, Source},
};

fn reader(text: &str) -> Reader {
    let mut reader = Reader::default();
    let version = Version {
        id: demo::id(0),
        parents: Default::default(),
        policy: ScanState::Allowed,
    };
    let record = Record {
        file: FileId([0; 16]),
        source: Source {
            path: "行番号.md".into(),
            device: "自宅".into(),
            recorded_at: demo::morning().timestamp(),
            saved_at: None,
            received_at: None,
        },
        change: Change::Created,
        body: Body::Text(text.into()),
        attachments: vec![],
    };
    reader.insert(version, record).unwrap();
    reader
}

fn check_view(
    reader: &Reader,
    range: Option<(usize, usize)>,
    lines: &[&str],
    raw: &str,
    next: Option<usize>,
) {
    let start = range.map_or(1, |(start, _)| start);
    let render = |json| {
        let query = match range {
            None => Show::One(demo::id(0)),
            Some((first, last)) => Show::Lines(demo::id(0), first..=last),
        };
        let out = output::show(reader.show(query), false, json);
        assert_eq!(out.code, 0);
        assert!(out.stderr.is_empty());
        out.stdout
    };
    let page: Value = serde_json::from_str(&render(true)).unwrap();
    let item = &page["items"][0];
    assert_eq!(item["text"], raw);
    assert_eq!(item["start_line"], start);
    assert_eq!(item["next_line"], json!(next));
    assert!(item.get("is_excerpt").is_none());

    let plain = render(false);
    let numbered: Vec<_> = plain
        .lines()
        .filter_map(|s| {
            let (number, value) = s.split_once("  ")?;
            Some((number.parse::<usize>().ok()?, value))
        })
        .collect();
    let expected: Vec<_> = (start..).zip(lines.iter().copied()).collect();
    assert_eq!(numbered, expected, "range={range:?}, text={raw:?}");
    let continuation = plain.lines().find(|line| line.contains("続きは"));
    let expected = next.map(|n| format!("  続きは{n}行目から"));
    assert_eq!(continuation, expected.as_deref());
}

#[test]
fn selected_empty_line_before_more_text_has_its_own_number() {
    let r = reader("A\n\nC\n");
    check_view(&r, Some((1, 2)), &["A", ""], "A\n", Some(3));
    let mixed = reader("先頭\r\nA\r\n\nC");
    check_view(&mixed, Some((2, 3)), &["A", ""], "A\r\n", Some(4));
}

#[test]
fn the_same_text_can_be_a_complete_line_or_an_excerpt_ending_in_an_empty_line() {
    check_view(&reader(""), None, &[""], "", None);
    for sep in ["\n", "\r\n"] {
        let single = format!("A{sep}");
        check_view(&reader(&single), None, &["A"], &single, None);
        let double = format!("A{sep}{sep}");
        check_view(
            &reader(&double),
            Some((1, usize::MAX)),
            &["A", ""],
            &single,
            None,
        );
    }
}

#[test]
fn complete_and_selected_lines_keep_empty_rows_and_original_separators() {
    for sep in ["\n", "\r\n"] {
        for lines in [
            &[""][..],
            &["", "", ""][..],
            &["A", "", "C"][..],
            &["", "B", "", "", "E"][..],
            &["前", "後", "", ""][..],
            &["末尾"][..],
        ] {
            for trailing in [false, true] {
                if !trailing && lines.last() == Some(&"") {
                    continue;
                }
                let mut text = lines.join(sep);
                if trailing {
                    text.push_str(sep);
                }
                let r = reader(&text);
                check_view(&r, None, lines, &text, None);
                for first in 1..=lines.len() {
                    for last in first..=lines.len() + 1 {
                        let selected = &lines[first - 1..last.min(lines.len())];
                        let next = (last < lines.len()).then_some(last + 1);
                        check_view(&r, Some((first, last)), selected, &selected.join(sep), next);
                    }
                }
            }
        }
    }
}
