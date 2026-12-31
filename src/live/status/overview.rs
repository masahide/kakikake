use super::super::storage::Remote;
use super::*;
use std::collections::{BTreeMap, BTreeSet};

// Never return raw reason strings from the ledger or external commands.
pub(super) fn reason(code: &str) -> &'static str {
    match code {
        "identity_unknown" => "identity_unknown",
        "identity_conflict" => "identity_conflict",
        "deletion_pending" => "deletion_pending",
        "write_in_doubt" => "write_in_doubt",
        "conflict" => "conflict",
        "path_occupied" => "path_occupied",
        "remote_move" => "remote_move",
        "local_edit" => "local_edit",
        "pending_download" => "pending_download",
        _ => "unverifiable",
    }
}

pub(super) fn explain(code: &str) -> &'static str {
    match code {
        "identity_unknown" => "同名ファイルの置き換えを確認してください",
        "identity_changed" => "ファイルの実体が変わりました",
        "identity_conflict" => "名前と実体が別々のファイルに一致しました",
        "deletion_pending" => "削除を保留しています",
        "write_in_doubt" => "書き込み結果が未確定です。追記を繰り返さないでください",
        "conflict" => "複数のバージョンが競合しています",
        "path_occupied" | "ambiguous_path" => "同じパスに別のファイルがあります",
        "remote_move" => "別のPCでの移動を確認してください",
        "local_edit" => "このPCでの変更を確認してください",
        "pending_download" | "not_downloaded" => {
            "このPCにまだダウンロードされていないバージョンがあります"
        }
        "scope_excluded" => "このPCの同期対象外です",
        "excluded_parent" => "元のバージョンが同期対象外のため、ダウンロードできません",
        "version_changed" => "作業ファイルと履歴のバージョンが異なります",
        "resaving" => "保存中か、安定して読み取れません",
        "access_denied" => "読み取りを拒否されました",
        "scan_failed" => "表示できないバージョンがあります",
        "auth_expired" => "認証切れまたは権限不足",
        "cloud_full" => "同期先の空き容量不足または利用制限",
        "sync_unavailable" => "同期先を確認できません",
        "sync_paused" => "同期を一時停止しています",
        "verification_failed" => "同期先の内容を検証できません",
        _ => "確認できません",
    }
}

fn stop(s: &State) -> Option<(&'static str, Option<String>)> {
    if s.settings.paused {
        return Some(("sync_paused", None));
    }
    let (at, code) = s.sync.failed.as_ref()?;
    let code = match code.as_str() {
        "auth_expired" => "auth_expired",
        "quota_exceeded" | "cloud_full" => "cloud_full",
        "sync_paused" => "sync_paused",
        "verification_failed" => "verification_failed",
        _ => "sync_unavailable",
    };
    Some((code, Some(stamp(*at))))
}

fn stop_steps(code: &str) -> Vec<&'static str> {
    match code {
        "auth_expired" => vec![
            "同期先の権限を確認し、再認証してください。",
            "kakikake sync で再試行してください。",
        ],
        "cloud_full" => vec![
            "同期先の空き容量を確保し、利用制限を確認してください。",
            "kakikake sync で送信を再試行してください。",
        ],
        "sync_paused" => vec!["同期範囲を確認し、kakikake sync resume で再開できます。"],
        "verification_failed" => {
            vec!["同期先とキーを確認してください。既存の保存先は初期化しないでください。"]
        }
        _ => vec!["接続と同期先を確認し、kakikake sync で再試行してください。"],
    }
}

fn purges(s: &State, report: &mut Report) -> Result<()> {
    let git = matches!(&s.settings.remote, Some(Remote::Git(_)));
    // A successful remote check can confirm a stop during local recovery.
    // Count an ID in both sets only once, using the confirmed state.
    let stopping = s.sync.stopping.difference(&s.sync.retired);
    let mut entries = Vec::new();
    let mut pending = 0usize;
    for id in stopping {
        if !valid_id(id) {
            return Err(Error::Corrupt);
        }
        entries.push(
            json!({"file_id":id,"state":"stopping","erased":false,"reason":"stop_unconfirmed"}),
        );
        pending += 1;
    }
    let reason = if git {
        "git_history_retained"
    } else {
        "erasure_unverified"
    };
    let mut quarantines = Vec::new();
    let waiting = s.quarantines();
    for id in &s.sync.retired {
        if !valid_id(id) {
            return Err(Error::Corrupt);
        }
        entries.push(json!({"file_id":id,"state":"retired","erased":false,"reason":reason}));
        if waiting.contains(id.as_str()) {
            quarantines.push(json!({
                "quarantine_id":id, "device":device(s, &s.device), "reason":"local_changes_after_stop"
            }));
            writeln!(report.text, "  隔離中  {id}  未送信の変更または保留があります。sync resolve {id} --preview で選択肢を確認できます。").unwrap();
        }
    }
    report.data["quarantines"] = json!(quarantines);
    report.data["erasure"] = super::erasure(s);
    let retired = s.sync.retired.len();
    if !entries.is_empty() {
        writeln!(
            report.text,
            "配布停止処理中 {pending}件  配布停止済み {retired}件  完全削除は未完了です。"
        )
        .unwrap();
        for id in s.sync.stopping.difference(&s.sync.retired) {
            writeln!(report.text, "  処理中  {id}  登録結果は未確認").unwrap();
        }
        for id in &s.sync.retired {
            writeln!(report.text, "  配布停止済み  {id}").unwrap();
        }
        report.text.push_str(if git {
            "各PCの作業ファイルやGitの過去のコミットに記録が残ります。\n"
        } else {
            "各PCの作業ファイルや同期先の旧世代、保持中のデータの消去は未確認です。\n"
        });
    }
    report.data["purge_counts"] = json!({"stopping":pending,"retired":retired});
    report.data["purges"] = json!(entries);
    Ok(())
}

fn queue(s: &State, report: &mut Report) {
    let mut pending = Vec::new();
    let mut held = Vec::new();
    let mut unconfirmed = Vec::new();
    let mut scans = Vec::new();
    for e in &s.versions {
        if suppressed(s, &e.h.file) {
            continue;
        }
        let id = &e.h.id;
        match cloud(s, e) {
            "pending" => pending.push(id),
            "held" => held.push(id),
            "unconfirmed" => unconfirmed.push(id),
            _ => {}
        }
        if let Some(d) = &e.detection {
            let (mut scan, label) = notice(d);
            scan["ref"] = json!(id);
            scans.push(scan);
            writeln!(report.text, "送信保留  {id}  {label}").unwrap();
        }
    }
    for (label, ids) in [("送信待ち", &pending), ("送信未確認", &unconfirmed)] {
        for id in ids {
            writeln!(report.text, "{label}  {id}").unwrap();
        }
    }
    report.data["pending"] = json!(pending);
    report.data["held_transfers"] = json!(held);
    report.data["unconfirmed"] = json!(unconfirmed);
    report.data["scans"] = json!(scans);
}

fn conflicts(v: &Vault, report: &mut Report) -> Result<Vec<Value>> {
    // Compute all frontier sets once, not one full history scan per file.
    let s = &v.state;
    let mut by_file = BTreeMap::<&str, BTreeSet<&String>>::new();
    for e in &s.versions {
        let set = by_file.entry(&e.h.file).or_default();
        for parent in e.h.parents.keys() {
            set.remove(parent);
        }
        if s.visible(e) && !suppressed(s, &e.h.file) {
            set.insert(&e.h.id);
        }
    }
    let mut conflicts = Vec::new();
    for (file, ids) in by_file {
        if ids.len() < 2 {
            continue;
        }
        let refs: Vec<_> = ids.into_iter().cloned().collect();
        match v.representative(&refs) {
            Ok(_) => continue,
            Err(Error::Conflict) => {}
            Err(e) => return Err(e),
        }
        writeln!(report.text, "競合中  {file}").unwrap();
        let mut versions = Vec::new();
        for id in &refs {
            let h = &s.entry(id).ok_or(Error::Corrupt)?.h;
            let name = device(s, &h.author);
            let at = stamp(h.at);
            writeln!(report.text, "  {id}  {name}  {at}").unwrap();
            versions.push(json!({"ref":id,"device":name,"at":at}));
        }
        let step = review::next(s, file, "conflict");
        if !s.holds.get(file).is_some_and(|code| code == "conflict") {
            writeln!(report.text, "  {step}").unwrap();
        }
        conflicts.push(
            json!({"conflict_id":file,"current_refs":refs,"versions":versions,"next_step":step}),
        );
    }
    Ok(conflicts)
}

pub(super) fn summary(v: &Vault) -> Result<Report> {
    let mut report = snapshot(&v.state)?;
    let root = safe(&v.state.root);
    report.data["vault_root"] = json!(root);
    report.data["vault_id"] = json!(v.state.vault);
    report
        .text
        .insert_str(0, &format!("対象フォルダ  {root}\n"));
    let storage = super::super::retention::storage(v)?;
    writeln!(
        report.text,
        "履歴データベースと関連ファイル {} バイト　過去のバージョン {} バイト　整理対象 {} バイト",
        storage["local"]["used_bytes"],
        storage["local"]["history_bytes"],
        storage["local"]["reclaimable_bytes"]
    )
    .unwrap();
    if let Some(bytes) = storage["local"]["available_bytes"].as_u64() {
        writeln!(report.text, "データフォルダの空き容量 {bytes} バイト").unwrap();
    } else {
        report
            .text
            .push_str("データフォルダの空き容量は不明です。\n");
    }
    report
        .text
        .push_str("整理対象のサイズは削除前のデータの合計です。実際に増える空き容量は不明です。\n");
    match &v.state.settings.remote {
        Some(Remote::Git(_)) => report
            .text
            .push_str("Gitの過去のコミットには暗号文が残ります。同期先の空きは未確認です。\n"),
        Some(Remote::Gcs { .. }) => report
            .text
            .push_str("GCSの旧世代、保持設定と空きは未確認です。\n"),
        None => (),
    }
    report.data["storage"] = storage;
    report.data["conflicts"] = json!(conflicts(v, &mut report)?);
    Ok(report)
}

pub(super) fn snapshot(s: &State) -> Result<Report> {
    let (scope, label) = if s.settings.remote.is_none() {
        ("local_only", "このPCのみ")
    } else if s.settings.excluded.is_empty() {
        ("all", "記録対象の全体")
    } else {
        ("selected", "選択した範囲")
    };
    let last = s.sync.last_success.map(stamp);
    let unknown = json!({"used_bytes":null,"history_bytes":null,"available_bytes":null,"reclaimable_bytes":null});
    let mut report = Report::new(json!({
        "management_format":s.format,
        "scope":scope, "scope_at":null, "last_sync_success":last, "sync_stop":null,
        "holds":[], "quarantines":[], "recording_failures":[], "scan_failed":false,
        "storage":{"local":unknown,"cloud":unknown}
    }));
    report
        .text
        .push_str("記録済みの情報を表示しています。作業ファイルは再スキャンしていません。\n");
    if !s.replacement_holds.is_empty() {
        report.text.push_str(
            "置換保存を毎回保留する設定があります。対象は kakikake replacement list で確認できます。\n",
        );
    }
    writeln!(report.text, "同期範囲  {label}").unwrap();
    writeln!(
        report.text,
        "同期先との通信が最後に成功した時刻  {}",
        when(&last)
    )
    .unwrap();
    let unsent = super::super::sync::Unsent::from_state(s);
    if let Some(summary) = unsent.summary() {
        writeln!(report.text, "{summary}").unwrap();
    }
    report.data["unsent"] = json!(unsent);
    let mut steps = vec![];
    if let Some((code, at)) = stop(s) {
        report.data["sync_stop"] = json!({"reason":code,"at":at});
        writeln!(
            report.text,
            "同期の停止理由  {}（{code}）  {}",
            explain(code),
            when(&at)
        )
        .unwrap();
        steps.extend(stop_steps(code));
    }
    purges(s, &mut report)?;
    if !s.sync.stopping.is_subset(&s.sync.retired) && !s.settings.paused {
        steps.push("kakikake sync で配布停止の登録結果を再確認してください。");
    }
    queue(s, &mut report);
    let downloads = review::downloads(s, &mut report)?;
    review::holds(s, &downloads, &mut report)?;
    if s.incomplete {
        report.data["recording_failures"] = json!([{"reason":"read_failed","at":null}]);
        report
            .text
            .push_str("前回の記録で確認できないファイルがありました。\n");
        steps.push("作業ファイルを残し、読み取り権限やファイルサイズを確認してください。");
    }
    if !report.data["scans"].as_array().unwrap().is_empty() {
        steps.push("送信が保留された理由をこのPCで確認してください。");
    }
    for step in &steps {
        writeln!(report.text, "次の操作  {step}").unwrap();
    }
    report.data["next_steps"] = json!(steps);
    Ok(report)
}
