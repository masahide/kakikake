use super::super::text::{reason_name, safe};
use super::overview::{Bytes, Summary};
use super::*;
use std::fmt::Write;

pub(super) fn render<T>(reply: Reply<T>, code: u8, write: fn(&mut String, &T)) -> Output {
    let mut out = Output {
        code,
        stdout: String::new(),
        stderr: String::new(),
    };
    let banner = "【架空のデモ】日本時間（UTC+09:00）\n";
    if let Some(error) = reply.error {
        if reply.data.is_none() {
            out.stderr.push_str(banner);
        }
        writeln!(out.stderr, "{}  {}", error.code, error.message).unwrap();
    }
    if let Some(data) = reply.data {
        let text = &mut out.stdout;
        text.push_str(banner);
        write(text, &data);
        writeln!(
            text,
            "\nクラウドの最終照合  {}",
            when(&reply.coverage.last_cloud_check)
        )
        .unwrap();
        for issue in reply.coverage.issues {
            writeln!(text, "{}（{}）", reason_name(issue.code), issue.code).unwrap();
        }
    }
    out
}

fn when(stamp: &Option<String>) -> String {
    stamp.as_ref().map_or_else(
        || "未確認".into(),
        |s| format!("{} {}", &s[..10], &s[11..19]),
    )
}

fn scope(code: &str) -> &'static str {
    match code {
        "all" => "全体",
        "selected" => "選択した範囲",
        "included" => "対象",
        "excluded" => "対象外",
        _ => "未確認",
    }
}

fn notice(text: &mut String, id: &str, scan: &Scan) {
    let title = match scan.state {
        "held" => "検出により送信保留",
        "pending" => "スキャン中・送信保留",
        _ => "判定失敗",
    };
    write!(text, "  {id}  {title}").unwrap();
    if let Some(kind) = scan.kind {
        let description = match kind {
            "credential" => "認証情報",
            "personal_information" => "個人情報",
            _ => "その他",
        };
        write!(text, "  {description}").unwrap();
    }
    if let Some(line) = scan.line {
        write!(text, "  {line}行目").unwrap();
    }
    text.push('\n');
}

fn conflict(text: &mut String, c: &Branches) {
    writeln!(
        text,
        "競合中  {}  表示可能な版  {}",
        c.conflict_id,
        c.current_refs.join("  ")
    )
    .unwrap();
}

fn capacity(text: &mut String, name: &str, space: &Bytes) {
    if [
        space.used_bytes,
        space.history_bytes,
        space.available_bytes,
        space.reclaimable_bytes,
    ]
    .iter()
    .all(Option::is_none)
    {
        writeln!(text, "{name}の容量  未確認").unwrap();
        return;
    }
    let bytes = |n: Option<u64>| n.map_or_else(|| "未確認".to_string(), |n| format!("{n}バイト"));
    writeln!(
        text,
        "{name}  使用量 {}  履歴 {}  空き {}  整理可能 {}",
        bytes(space.used_bytes),
        bytes(space.history_bytes),
        bytes(space.available_bytes),
        bytes(space.reclaimable_bytes)
    )
    .unwrap();
}

pub(super) fn summary(text: &mut String, s: &Summary) {
    writeln!(
        text,
        "記録済みの状況  作業中のファイルは再照合していません。"
    )
    .unwrap();
    write!(text, "同期範囲  {}", scope(s.scope)).unwrap();
    if s.scope_at.is_some() {
        write!(text, "（設定確認 {}）", when(&s.scope_at)).unwrap();
    }
    text.push('\n');
    writeln!(text, "同期の最終成功時刻  {}", when(&s.last_sync_success)).unwrap();
    if let Some(stop) = &s.sync_stop {
        writeln!(
            text,
            "同期の停止理由  {}（{}）  停止時刻  {}",
            explain(stop.reason),
            stop.reason,
            when(&stop.at)
        )
        .unwrap();
    } else {
        text.push_str("同期の停止理由  未確認\n");
    }
    for (name, refs) in [
        ("送信待ち", &s.pending),
        ("送信保留", &s.held_transfers),
        ("送信未確認", &s.unconfirmed),
    ] {
        if !refs.is_empty() {
            writeln!(text, "{name}  {}", refs.join("  ")).unwrap();
        }
    }
    for hold in &s.holds {
        writeln!(
            text,
            "保留  {}  {}（{}）  {}\n  {}",
            hold.hold_id,
            explain(hold.reason),
            hold.reason,
            when(&hold.since),
            hold.next_step
        )
        .unwrap();
    }
    for n in &s.scans {
        notice(text, &n.id, &n.scan);
    }
    if s.scan_failed {
        text.push_str("判定に失敗した記録があります。\n");
    }
    for c in &s.conflicts {
        conflict(text, c);
    }
    for q in &s.quarantines {
        writeln!(text, "隔離  {}  {}", q.quarantine_id, when(&q.at)).unwrap();
    }
    for f in &s.recording_failures {
        writeln!(
            text,
            "記録失敗  {}（{}）  {}",
            explain(f.reason),
            f.reason,
            when(&f.at)
        )
        .unwrap();
    }
    capacity(text, "このPC", &s.storage.local);
    capacity(text, "クラウド", &s.storage.cloud);
    for step in &s.next_steps {
        if !s.holds.iter().any(|h| h.next_step == *step) {
            writeln!(text, "次の操作  {step}").unwrap();
        }
    }
}

fn explain(code: &str) -> &'static str {
    match code {
        "modified" => "変更",
        "created" => "新規",
        "deleted" => "削除",
        "access_denied" => "アクセス拒否",
        "not_downloaded" => "このPCに未取得",
        "resaving" => "再保存中",
        "identity_changed" => "ファイルの実体が変更",
        "identity_unknown" => "置き換え元が未確定",
        "write_in_doubt" => "書き込み結果が未確定",
        "version_changed" => "照合中に版が変更",
        "ambiguous_path" => "同じ場所に複数の候補",
        "unavailable" => "読み取り不能",
        "scan_failed" => "判定失敗",
        "history_pruned" => "履歴整理済み",
        "no_space" => "容量不足",
        "auth_expired" => "認証切れ",
        "cloud_full" => "クラウド容量不足",
        "read_failed" => "読み取り失敗",
        "write_failed" => "書き込み失敗",
        "no_comparison" => "原本と比較できません",
        _ => "未確認",
    }
}

pub(super) fn details(text: &mut String, d: &Details<'_>) {
    if let Some(path) = d.path {
        writeln!(text, "{}", safe(path)).unwrap();
    }
    if let Some(work) = &d.working_copy {
        let at = when(&work.checked_at);
        match work.state {
            "matched" => {
                let kind = if work.reason == Some("deleted") {
                    "削除の記録"
                } else {
                    "現在の内容"
                };
                writeln!(
                    text,
                    "{kind}  {} と一致（{at} 照合）",
                    d.id.as_deref().unwrap()
                )
                .unwrap();
            }
            "unrecorded" => {
                writeln!(
                    text,
                    "現在の内容  未記録（{}、{at} 照合）",
                    explain(work.reason.unwrap())
                )
                .unwrap();
                if let Some(id) = &work.last_recorded_ref {
                    writeln!(text, "直前の記録  {id}").unwrap();
                }
                text.push_str(
                    "この変更の送信は確認できません。記録後にもう一度確認してください。\n",
                );
            }
            "conflict" => {
                conflict(text, work.conflict.as_ref().unwrap());
                writeln!(text, "照合時刻  {at}").unwrap();
            }
            _ => {
                let reason = work.reason.unwrap_or("unknown");
                writeln!(text, "照合不能  {}（{reason}）  {at}", explain(reason)).unwrap();
                if let Some(id) = &work.last_recorded_ref {
                    writeln!(text, "直前の記録  {id}").unwrap();
                }
            }
        }
    } else if let Some(id) = &d.id {
        writeln!(
            text,
            "記録済みの版  {id}  現在のファイルは照合していません。"
        )
        .unwrap();
    }
    if let (Some(id), Some(local), Some(cloud), Some(peers)) = (&d.id, &d.local, &d.cloud, &d.peers)
    {
        delivery(text, id, local, cloud, peers);
        if let Some(scan) = &d.scan {
            notice(text, id, scan);
        }
    }
    for a in d.attachments.iter().flatten() {
        writeln!(text, "添付  {}  {}", a.id, safe(a.name)).unwrap();
        delivery(text, &a.id, &a.local, &a.cloud, &a.peers);
    }
}

fn delivery(
    text: &mut String,
    id: &str,
    local: &Local<'_>,
    cloud: &Timed,
    peers: &[Destination<'_>],
) {
    let local_state = match local.status.state {
        "saved" => "記録済み",
        "not_downloaded" => "未取得",
        "history_pruned" => "整理済み",
        "broken_link" => "リンク切れ",
        _ => "未確認",
    };
    writeln!(
        text,
        "ローカル  {}  {local_state}  {}",
        local
            .device
            .map(safe)
            .unwrap_or_else(|| "端末名は非表示".into()),
        when(&local.status.at)
    )
    .unwrap();
    let sent = match cloud.state {
        "sent" => "送信済み",
        "pending" => "送信待ち",
        "held" => "送信保留",
        "excluded" => "対象外",
        _ => "送信未確認",
    };
    write!(text, "クラウド  {id}  {sent}").unwrap();
    if cloud.at.is_some() {
        write!(text, "  {}", when(&cloud.at)).unwrap();
    }
    text.push('\n');
    if peers.is_empty() {
        text.push_str("別のPCでの受信は未確認です。\n");
    }
    for peer in peers {
        write!(text, "{}  ", safe(peer.device)).unwrap();
        if peer.scope_at.is_some() {
            write!(
                text,
                "{}（{} 時点の設定）  ",
                scope(peer.scope),
                when(&peer.scope_at)
            )
            .unwrap();
        } else if peer.scope == "unknown" {
            text.push_str("設定は未確認  ");
        } else {
            write!(text, "{}（設定時刻は未確認）  ", scope(peer.scope)).unwrap();
        }
        if peer.status.state == "received" {
            writeln!(text, "受信確認  {}", when(&peer.status.at)).unwrap();
        } else {
            text.push_str("受信は未確認\n");
        }
    }
}
