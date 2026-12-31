//! 同じファイルに複数の保留があっても、最後に見つけた理由で上書きしない。
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const SCOPE: &str = "kakikake vault scope で同期範囲を確認してください。";

pub(super) fn next(s: &State, file: &str, code: &str) -> String {
    // 衝突がある間は resolve が受理されない。置き換え候補も残る場合は衝突を先に案内する。
    if s.holds
        .get(file)
        .is_some_and(|why| why == "identity_conflict")
        || code == "identity_conflict"
    {
        return "それぞれのファイルを別名で保存し、kakikake scan で再スキャンしてください。".into();
    }
    let resolve = format!("kakikake sync resolve {file}");
    match code {
        "identity_unknown" => {
            let mut steps = vec![format!("今回だけ同じファイルの続きとして扱うなら {resolve} --same --preview")];
            if let Some(c) = s.candidates.get(file).and_then(|items| items.last())
                && s.can_remember(file, &c.path)
            {
                steps.push(format!("今後の置換保存も続きとして扱うなら {resolve} --same --remember --preview\n  {}", super::super::replacement::WARNING));
            }
            steps.push(format!("別ファイルとして残すなら {resolve} --separate --preview"));
            steps.push(format!("元のファイルも置換候補もなく、候補の保留を取り下げるなら {resolve} --cancel --preview"));
            steps.join("\n  ")
        }
        "path_occupied" if s.bindings.contains_key(file) => {
            "このPCでファイル名を変更して kakikake scan を実行するか、未反映のバージョンを別名で保存してください。".into()
        }
        "path_occupied" => format!(
            "同名のファイルを残し、未使用の相対パスを指定して {resolve} --as <相対パス> --preview"
        ),
        "remote_move" => format!(
            "別のPCでの移動を確認し、このPCの作業ファイルを残すなら {resolve} --keep-local --preview"
        ),
        "deletion_pending" if s.missing.contains(file) => format!(
            "このPCで削除したファイルを確認し、削除を記録するなら {resolve} --delete --preview"
        ),
        "local_edit" | "conflict" if s.bindings.get(file).is_some_and(|b| b.absent) => {
            format!("バージョンを選んで元の場所に復元するなら {resolve} --use <バージョンID> --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview")
        }
        "deletion_pending" | "local_edit" => {
            format!("このPCの作業ファイルを残すなら {resolve} --keep-local --preview")
        }
        "write_in_doubt" => format!(
            "現在の内容を残すなら {resolve} --keep-local --preview\n  ファイルが存在せず、書き込みを取り消すなら {resolve} --cancel --preview"
        ),
        "conflict" => format!(
            "残すバージョンを選ぶなら {resolve} --use <バージョンID> --preview\n  手元の内容を残すなら {resolve} --keep-local --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview"
        ),
        "pending_download" | "not_downloaded" if s.settings.paused => {
            "同期範囲を確認し、再開するなら kakikake sync resume".into()
        }
        "pending_download" | "not_downloaded" => "接続を確認した後、kakikake sync".into(),
        "scope_excluded" | "excluded_parent" => SCOPE.into(),
        _ => "読み取り権限とファイルの状態を確認し、kakikake scan で再確認してください。".into(),
    }
}

pub(super) fn holds(s: &State, downloads: &BTreeSet<&str>, report: &mut Report) -> Result<()> {
    let mut entries = BTreeMap::<(&str, &str), Option<i64>>::new();
    for file in downloads {
        entries.insert((file, "pending_download"), None);
    }
    for (file, code) in &s.holds {
        if code != "pending_download" {
            entries.insert((file, overview::reason(code)), None);
        }
    }
    for file in &s.missing {
        entries.insert((file, "deletion_pending"), None);
    }
    for (file, candidates) in &s.candidates {
        entries.insert((file, "identity_unknown"), candidates.first().map(|c| c.at));
    }
    for w in s.pending_writes() {
        entries.insert(
            (&w.h.file, "write_in_doubt"),
            (!w.incoming).then_some(w.h.at),
        );
    }
    let mut reviews = vec![];
    for ((file, code), since) in entries {
        if suppressed(s, file) {
            continue;
        }
        if !valid_id(file) {
            return Err(Error::Corrupt);
        }
        let step = next(s, file, code);
        writeln!(
            report.text,
            "保留  {file}  {}（{code}）\n  {step}",
            overview::explain(code)
        )
        .unwrap();
        reviews
            .push(json!({"hold_id":file,"reason":code,"since":since.map(stamp),"next_step":step}));
    }
    report.data["holds"] = json!(reviews);
    Ok(())
}

pub(super) fn downloads<'a>(s: &'a State, report: &mut Report) -> Result<BTreeSet<&'a str>> {
    let blocked = s.blocked_downloads();
    let mut pending = Vec::new();
    let mut files = BTreeSet::new();
    let mut excluded = 0usize;
    let mut excluded_parent = 0usize;
    for (id, h) in &s.sync.awaiting {
        if suppressed(s, &h.file) {
            continue;
        }
        if id != &h.id || !valid_id(id) || !valid_id(&h.file) {
            return Err(Error::Corrupt);
        }
        if !s.in_scope(&h.path) {
            excluded += 1;
        } else if blocked.contains(id) {
            excluded_parent += 1;
        } else {
            pending.push(id);
            files.insert(h.file.as_str());
        }
    }
    if !pending.is_empty() || excluded + excluded_parent > 0 {
        writeln!(report.text, "未ダウンロード  受信待ち {}件  同期対象外 {excluded}件  元のバージョンが同期対象外 {excluded_parent}件", pending.len()).unwrap();
        for id in &pending {
            writeln!(report.text, "  受信待ち  {id}").unwrap();
        }
        if excluded + excluded_parent > 0 {
            writeln!(report.text, "  {SCOPE}").unwrap();
        }
    }
    report.data["downloads"] = json!({
        "pending":pending.len(),"excluded":excluded,"excluded_parent":excluded_parent
    });
    report.data["pending_downloads"] = json!(pending);
    Ok(files)
}
