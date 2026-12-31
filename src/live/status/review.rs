//! 同じファイルに複数の保留があっても、最後に見つけた理由で上書きしない。
use super::super::model::Step;
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const SCOPE: &str = "kakikake vault scope で同期範囲を確認してください。";

pub(super) fn next(s: &State, file: &str, code: &str) -> String {
    let resolve = format!("kakikake sync resolve {file}");
    match code {
        "identity_unknown" => format!(
            "同じファイルの続きなら {resolve} --same --preview\n  別ファイルとして残すなら {resolve} --separate --preview\n  元のファイルも置換候補もなく、候補の保留を取り下げるなら {resolve} --cancel --preview"
        ),
        "identity_conflict" => "原本を別々の名前で保全し、kakikake scan で照合し直してください。".into(),
        "path_occupied" if s.bindings.contains_key(file) => {
            "このPCで原本を別名に移して kakikake scan を実行するか、もう一方の未反映の版を別名で保存してください。".into()
        }
        "path_occupied" => format!(
            "同名の原本を残し、未使用の相対パスを指定して {resolve} --as <相対パス> --preview"
        ),
        "remote_move" => format!(
            "別のPCでの移動を確認し、このPCの作業版を残すなら {resolve} --keep-local --preview"
        ),
        "deletion_pending" if s.missing.contains(file) => format!(
            "このPCで削除したファイルを確認し、削除を記録するなら {resolve} --delete --preview"
        ),
        "local_edit" | "conflict" if s.bindings.get(file).is_some_and(|b| b.absent) => {
            format!("削除済みの場所に版を選んで作り直すなら {resolve} --use <版ID> --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview")
        }
        "deletion_pending" | "local_edit" => {
            format!("このPCの作業版を残すなら {resolve} --keep-local --preview")
        }
        "write_in_doubt" => format!(
            "現在の内容を残すなら {resolve} --keep-local --preview\n  ファイルが存在せず、書き込みを取り消すなら {resolve} --cancel --preview"
        ),
        "conflict" => format!(
            "一つの版を選ぶなら {resolve} --use <版ID> --preview\n  手元の内容を残すなら {resolve} --keep-local --preview\n  統合した本文を標準入力で渡すなら {resolve} --stdin --preview"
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
    for w in s.writes.values() {
        if matches!(w.step, Step::Prepared | Step::Writing | Step::Blocked) {
            entries.insert(
                (&w.h.file, "write_in_doubt"),
                (!w.incoming).then_some(w.h.at),
            );
        }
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
        writeln!(report.text, "本文の未取得  受信待ち {}件  同期対象外 {excluded}件  対象外の親を待つ版 {excluded_parent}件", pending.len()).unwrap();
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
