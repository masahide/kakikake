use super::{Availability, Detail, Output, Reply, Row};
use std::fmt::Write;

// 表示用の改行はここで付ける。原文の制御文字や文字方向の上書きは端末へ渡さない。
pub(super) fn safe(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .collect()
}

pub(super) fn reason_name(code: &str) -> &'static str {
    match code {
        "content_withheld" => "内容は非表示",
        "scan_pending" => "判定待ち",
        "history_pruned" => "履歴を整理済み",
        "unreadable" => "読み取り失敗",
        "not_downloaded" => "このPCに未取得",
        "ref_not_found" => "指定の版をこのPCで確認できません",
        "sync_unverified" => "同期を再確認できませんでした",
        "sync_paused" => "同期を停止しています",
        _ => "未確認",
    }
}

pub(super) fn render(reply: &Reply<'_>) -> Output {
    let mut out = Output {
        stdout: String::new(),
        stderr: String::new(),
        code: reply.exit,
    };
    if let Some(help) = reply.usage {
        out.stdout.push_str(help);
        return out;
    }
    let banner = "【架空のデモ】日本時間（UTC+09:00）\n";
    if let Some(error) = &reply.error {
        // 一部失敗では表示できる項目が0件でも、除外理由と未確認の範囲を伝える。
        let only_error = reply.items.is_empty() && error.code != "partial_result";
        if reply.demo && only_error {
            out.stderr.push_str(banner);
        }
        writeln!(out.stderr, "{}  {}", error.code, error.message).unwrap();
        if only_error {
            return out;
        }
    }
    let text = &mut out.stdout;
    if reply.demo {
        text.push_str(banner);
    }
    if let Some(period) = &reply.range {
        writeln!(text, "対象日  {}", &period.from[..10]).unwrap();
    }
    if let Some(time) = &reply.coverage.last_cloud_check {
        writeln!(
            text,
            "クラウドの最終確認  {} {}{}",
            &time[..10],
            &time[11..16],
            offset(reply.demo, time)
        )
        .unwrap();
    }
    for reason in &reply.coverage.exclusions {
        writeln!(text, "表示対象外  {}（{reason}）", reason_name(reason)).unwrap();
    }
    for issue in &reply.coverage.issues {
        if let Some(index) = issue.request_index {
            writeln!(
                text,
                "指定の{}件目を確認できません  {}（{}）",
                index + 1,
                reason_name(issue.code),
                issue.code
            )
            .unwrap();
        } else {
            writeln!(
                text,
                "未確認  {}（{}）",
                reason_name(issue.code),
                issue.code
            )
            .unwrap();
        }
    }
    if let Some(hours) = &reply.overview {
        let total: usize = hours.iter().map(|h| h.count).sum();
        writeln!(text, "\nこのPCで確認できた変更  {total}件").unwrap();
        for hour in hours {
            write!(
                text,
                "{}時台{}  {}件",
                &hour.hour[11..13],
                offset(reply.demo, &hour.hour),
                hour.count
            )
            .unwrap();
            for sample in &hour.samples {
                write!(text, "   {}  {}", sample.id, safe(sample.path)).unwrap();
            }
            text.push('\n');
        }
    }
    if reply.items.is_empty() {
        text.push_str("このPCで確認できた範囲では、条件に合う記録は0件です。\n");
        return out;
    }
    if reply.command == "log" {
        writeln!(
            text,
            "\n詳細  {}件（このページ内は古い順）",
            reply.items.len()
        )
        .unwrap();
    } else if reply.command == "search" {
        writeln!(text, "\n検索結果  {}件（新しい順）", reply.items.len()).unwrap();
    }
    for row in &reply.items {
        render_row(text, row, reply.demo);
    }
    if let Some(token) = &reply.next_cursor {
        let more = if reply.command == "log" {
            "さらに古い記録があります。"
        } else {
            "続きがあります。"
        };
        writeln!(
            text,
            "\n{more}次の指定を付けてください。すでに指定している場合は前の値を置き換えてください。\n--cursor {token}"
        )
        .unwrap();
    }
    out
}

fn offset(demo: bool, time: &str) -> String {
    if demo {
        String::new()
    } else {
        format!(" (UTC{})", &time[19..])
    }
}

fn render_row(text: &mut String, row: &Row<'_>, demo: bool) {
    let (time, basis) = match &row.saved_at {
        Some(stamp) => (stamp, "保存時刻"),
        None => (&row.recorded_at, "記録時刻"),
    };
    let change = match row.change {
        "created" => "作成",
        "appended" => "追記",
        "modified" => "変更",
        "merged" => "統合",
        "deleted" => "削除",
        "restored" => "復元",
        _ => "",
    };
    let kind = match row.kind {
        "image" => "  画像",
        "pdf" => "  PDF",
        _ => "",
    };
    writeln!(
        text,
        "{} {}{}  {basis}  {}  {}  {}  {change}{kind}",
        &time[..10],
        &time[11..19],
        offset(demo, time),
        safe(row.device),
        row.id,
        safe(row.path)
    )
    .unwrap();
    if row.conflicted {
        writeln!(text, "  競合中  {}", row.current_refs.join("  ")).unwrap();
    }
    match &row.detail {
        Detail::Log { excerpt, removed } => {
            if let Some(line) = excerpt {
                let mark = if *removed { "−" } else { "＋" };
                writeln!(text, "  {mark}{}", safe(line)).unwrap();
            }
        }
        Detail::Search {
            matches,
            is_current,
            is_deleted,
            history,
        } => {
            let state = if *is_deleted {
                "過去の版（ファイルは削除済み）"
            } else if *is_current {
                "現在の版"
            } else {
                "過去の版"
            };
            write!(text, "  {state}").unwrap();
            if let Some(group) = history {
                write!(
                    text,
                    "  {} → {}（{}版）",
                    group.first_ref, row.id, group.version_count
                )
                .unwrap();
            }
            text.push('\n');
            if !row.conflicted && !*is_current && !row.current_refs.is_empty() {
                let label = if *is_deleted {
                    "削除の記録"
                } else {
                    "現在"
                };
                writeln!(text, "  {label}  {}", row.current_refs.join("  ")).unwrap();
            }
            for m in matches {
                let excerpt = safe(m.excerpt);
                if let Some(line) = m.line {
                    writeln!(text, "  {line}行目  {excerpt}").unwrap();
                } else {
                    writeln!(text, "  ファイル名  {excerpt}").unwrap();
                }
            }
        }
        Detail::Show {
            text: body,
            is_excerpt,
            start_line,
            next_line,
            previous_refs,
            next_refs,
            attachments,
            location,
            compare_ref,
            diff,
        } => {
            if let Some(target) = compare_ref {
                writeln!(text, "  比較  {} → {target}", row.id).unwrap();
                match diff.as_deref() {
                    Some("") => text.push_str("  テキストの差分はありません。\n"),
                    Some(diff) => {
                        for line in diff.lines() {
                            writeln!(text, "{}", safe(line)).unwrap();
                        }
                    }
                    None => text.push_str("  テキストの差分を表示できない形式です。\n"),
                }
            } else if let Some(body) = body {
                // 抜粋の末尾に残る改行は、選択した最後の空行の直前にある。
                let final_empty = body.is_empty() || (*is_excerpt && body.ends_with('\n'));
                for (index, line) in body.lines().chain(final_empty.then_some("")).enumerate() {
                    writeln!(text, "{}  {}", start_line + index, safe(line)).unwrap();
                }
                if let Some(line) = next_line {
                    writeln!(text, "  続きは{line}行目から").unwrap();
                }
            }
            if let Some(location) = location {
                render_location(text, location);
            }
            for attachment in attachments {
                write!(text, "  添付  {}", safe(attachment.name)).unwrap();
                render_location(text, &attachment.location);
            }
            for (name, refs) in [
                ("前の版", previous_refs),
                ("次の版", next_refs),
                ("現在", &row.current_refs),
            ] {
                if !refs.is_empty() {
                    writeln!(text, "  {name}  {}", refs.join("  ")).unwrap();
                }
            }
        }
    }
}

fn render_location(text: &mut String, location: &Availability<'_>) {
    let state = match location.state {
        "local" if location.local_path.is_none() => "このPCの台帳に保存済み",
        "local" => "取得済み",
        "not_downloaded" => "未取得",
        "history_pruned" => "整理済み",
        "broken_link" => "リンク切れ",
        _ => "未確認",
    };
    writeln!(
        text,
        "  {state}  {}",
        safe(location.local_path.unwrap_or_default())
    )
    .unwrap();
}

#[test]
fn terminal_control_characters_are_never_forwarded() {
    let cleaned = safe("表示\u{1b}[31m\r\n\u{9b}\u{202e}名");
    assert!(!cleaned.chars().any(char::is_control));
    assert!(!cleaned.contains('\u{202e}'));
}
