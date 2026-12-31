use super::{Availability, Detail, Output, Reply, Row};
use crate::cli::i18n::{common, history as msg};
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
        "content_withheld" => msg::withheld(),
        "scan_pending" => msg::scan_pending(),
        "history_pruned" => msg::pruned(),
        "unreadable" => msg::unreadable(),
        "not_downloaded" => msg::not_on_device(),
        "ref_not_found" => msg::missing_version(),
        "sync_unverified" => msg::sync_unverified(),
        "sync_paused" => msg::sync_paused(),
        _ => common::unconfirmed(),
    }
}

pub(super) fn render(reply: &Reply<'_>) -> Output {
    let mut out = Output {
        stdout: String::new(),
        stderr: String::new(),
        code: reply.exit,
    };
    if let Some(error) = &reply.error {
        // 一部失敗では表示できる項目が0件でも、除外理由と未確認の範囲を伝える。
        let only_error = reply.items.is_empty() && error.code != "partial_result";
        writeln!(out.stderr, "{}  {}", error.code, error.message).unwrap();
        if only_error {
            return out;
        }
    }
    let text = &mut out.stdout;
    if let Some(period) = &reply.range {
        writeln!(text, "{}", msg::date(&period.from[..10])).unwrap();
    }
    if let Some(time) = &reply.coverage.last_cloud_check {
        writeln!(
            text,
            "{}",
            msg::checked(&time[..10], &time[11..16], offset(time))
        )
        .unwrap();
    }
    for reason in &reply.coverage.exclusions {
        writeln!(text, "{}", msg::excluded(reason_name(reason), reason)).unwrap();
    }
    for issue in &reply.coverage.issues {
        if let Some(index) = issue.request_index {
            writeln!(
                text,
                "{}",
                msg::unavailable_item(index + 1, reason_name(issue.code), issue.code)
            )
            .unwrap();
        } else {
            writeln!(
                text,
                "{}",
                msg::unverified(reason_name(issue.code), issue.code)
            )
            .unwrap();
        }
    }
    if let Some(hours) = &reply.overview {
        let total: usize = hours.iter().map(|h| h.count).sum();
        writeln!(text, "{}", msg::overview(total)).unwrap();
        for hour in hours {
            write!(
                text,
                "{}",
                msg::hour(&hour.hour[11..13], offset(&hour.hour), hour.count)
            )
            .unwrap();
            for sample in &hour.samples {
                write!(text, "   {}  {}", sample.id, safe(sample.path)).unwrap();
            }
            text.push('\n');
        }
    }
    if reply.items.is_empty() {
        text.push_str(msg::empty());
        return out;
    }
    if reply.command == "log" {
        writeln!(text, "{}", msg::log_count(reply.items.len())).unwrap();
    } else if reply.command == "search" {
        writeln!(text, "{}", msg::search_count(reply.items.len())).unwrap();
    }
    for row in &reply.items {
        render_row(text, row);
    }
    if let Some(token) = &reply.next_cursor {
        let more = if reply.command == "log" {
            msg::more_log()
        } else {
            msg::more_search()
        };
        writeln!(text, "{}", msg::cursor(more, token)).unwrap();
    }
    out
}

fn offset(time: &str) -> String {
    format!(" (UTC{})", &time[19..])
}

fn render_row(text: &mut String, row: &Row<'_>) {
    let (time, basis) = match &row.saved_at {
        Some(stamp) => (stamp, msg::saved_at()),
        None => (&row.recorded_at, msg::recorded_at()),
    };
    let change = match row.change {
        "created" => msg::created(),
        "appended" => msg::appended(),
        "modified" => msg::modified(),
        "merged" => msg::merged(),
        "deleted" => msg::deleted(),
        "restored" => msg::restored(),
        _ => "",
    };
    let kind = match row.kind {
        "image" => msg::image(),
        "pdf" => "  PDF",
        _ => "",
    };
    writeln!(
        text,
        "{} {}{}  {basis}  {}  {}  {}  {change}{kind}",
        &time[..10],
        &time[11..19],
        offset(time),
        safe(row.device),
        row.id,
        safe(row.path)
    )
    .unwrap();
    if row.conflicted {
        writeln!(text, "{}", msg::conflict(row.current_refs.join("  "))).unwrap();
    }
    match &row.detail {
        Detail::Log { excerpt, removed } => {
            if let Some(line) = excerpt {
                let mark = if *removed { "−" } else { msg::added_line() };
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
                msg::deleted_version()
            } else if *is_current {
                msg::current_version()
            } else {
                msg::past_version()
            };
            write!(text, "  {state}").unwrap();
            if let Some(group) = history {
                write!(
                    text,
                    "{}",
                    msg::version_group(&group.first_ref, &row.id, group.version_count)
                )
                .unwrap();
            }
            text.push('\n');
            if !row.conflicted && !*is_current && !row.current_refs.is_empty() {
                let label = if *is_deleted {
                    common::deletion_record()
                } else {
                    msg::current()
                };
                writeln!(text, "  {label}  {}", row.current_refs.join("  ")).unwrap();
            }
            for m in matches {
                let excerpt = safe(m.excerpt);
                if let Some(line) = m.line {
                    writeln!(text, "{}", msg::match_line(line, excerpt)).unwrap();
                } else {
                    writeln!(text, "{}", msg::match_name(excerpt)).unwrap();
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
                writeln!(text, "{}", msg::compare(&row.id, target)).unwrap();
                match diff.as_deref() {
                    Some("") => text.push_str(msg::identical()),
                    Some(diff) => {
                        for line in diff.lines() {
                            writeln!(text, "{}", safe(line)).unwrap();
                        }
                    }
                    None => text.push_str(msg::no_diff()),
                }
            } else if let Some(body) = body {
                // 抜粋の末尾に残る改行は、選択した最後の空行の直前にある。
                let final_empty = body.is_empty() || (*is_excerpt && body.ends_with('\n'));
                for (index, line) in body.lines().chain(final_empty.then_some("")).enumerate() {
                    writeln!(text, "{}  {}", start_line + index, safe(line)).unwrap();
                }
                if let Some(line) = next_line {
                    writeln!(text, "{}", msg::continuation(line)).unwrap();
                }
            }
            if let Some(location) = location {
                render_location(text, location);
            }
            for attachment in attachments {
                write!(text, "{}", msg::attachment(safe(attachment.name))).unwrap();
                render_location(text, &attachment.location);
            }
            for (name, refs) in [
                (msg::previous_version(), previous_refs),
                (msg::next_version(), next_refs),
                (msg::current_version(), &row.current_refs),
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
        "local" if location.local_path.is_none() => msg::in_history(),
        "local" => msg::downloaded(),
        "not_downloaded" => msg::not_downloaded(),
        "history_pruned" => msg::location_pruned(),
        "broken_link" => msg::broken_link(),
        _ => common::unconfirmed(),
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
