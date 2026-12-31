//! 履歴の整理は明示操作のみ。日数を数え始めるのは、そのバージョンを更新した子の保存時刻。
use super::{
    super::Output,
    Error, Result,
    crypto::Key,
    error::{safe, success},
    fs,
    ledger::{self, Vault},
    model::*,
    scan,
    storage::Remote,
    sync::{self, catalog::Catalog},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};

const DAY: i64 = 86_400_000;

#[cfg(test)]
mod tests;

#[derive(clap::Args)]
pub struct Prune {
    #[arg(long, default_value_t = 180)]
    text_days: u32,
    #[arg(long, default_value_t = 30)]
    attachment_days: u32,
    #[arg(long)]
    shared: bool,
    #[arg(long, conflicts_with = "confirm")]
    preview: bool,
    #[arg(long)]
    confirm: Option<String>,
}

#[derive(Serialize)]
struct Candidate<'a> {
    #[serde(rename = "ref")]
    id: &'a str,
    path: &'a str,
    size: usize,
    superseded_at: String,
}

fn acknowledged(s: &State, e: &Entry) -> bool {
    if s.settings.remote.is_none() {
        return true;
    }
    e.sent.is_some()
        && s.devices.keys().all(|device| {
            device == &e.h.author
                || s.sync
                    .receipts
                    .get(&e.h.id)
                    .is_some_and(|seen| seen.contains_key(device))
        })
}

fn protected(s: &State) -> BTreeSet<&str> {
    let mut blocked = BTreeSet::new();
    let mut heads = BTreeMap::<&str, BTreeSet<&str>>::new();
    for e in &s.versions {
        let h = &e.h;
        let current = heads.entry(&h.file).or_default();
        for parent in h.parents.keys() {
            current.remove(parent.as_str());
        }
        current.insert(&h.id);
        if s.suppressed(&h.file)
            || e.detection.is_some()
            || e.private
            || !s.in_scope(&h.path)
            || (!s.sync.pruned.contains(&h.id) && !acknowledged(s, e))
            || s.sync.reservations.contains_key(&h.id)
        {
            blocked.insert(h.file.as_str());
        }
    }
    for (file, current) in heads {
        if current.len() != 1
            || s.bindings
                .get(file)
                .is_none_or(|b| b.bases.len() != 1 || !current.contains(b.bases[0].as_str()))
        {
            blocked.insert(file);
        }
    }
    blocked.extend(s.missing.iter().map(String::as_str));
    blocked.extend(s.holds.keys().map(String::as_str));
    blocked.extend(s.candidates.keys().map(String::as_str));
    blocked.extend(s.sync.awaiting.values().map(|h| h.file.as_str()));
    blocked.extend(s.pending_writes().map(|w| w.h.file.as_str()));
    blocked
}

fn select(s: &State, text_days: u32, attachment_days: u32, at: i64) -> Vec<Candidate<'_>> {
    if s.incomplete || s.initializing.is_some() {
        return vec![];
    }
    let blocked = protected(s);
    let mut superseded = BTreeMap::<&str, Option<i64>>::new();
    for e in &s.versions {
        let when = if s.settings.remote.is_some() {
            e.sent
        } else {
            Some(e.h.at)
        };
        for parent in e.h.parents.keys() {
            superseded
                .entry(parent)
                .and_modify(|old| {
                    *old = old.zip(when).map(|(a, b)| a.max(b));
                })
                .or_insert(when);
        }
    }
    s.versions
        .iter()
        .filter_map(|e| {
            let h = &e.h;
            if blocked.contains(h.file.as_str())
                || s.sync.pruned.contains(&h.id)
                || h.change == Change::Deleted
                || !s.visible(e)
            {
                return None;
            }
            let start = (*superseded.get(h.id.as_str())?)?;
            let days = match scan::format(&h.path)? {
                scan::Format::Text => text_days,
                _ => attachment_days,
            };
            if start <= 0 || start > at || at.saturating_sub(start) < i64::from(days) * DAY {
                return None;
            }
            Some(Candidate {
                id: &h.id,
                path: &h.path,
                size: h.size,
                superseded_at: stamp(start),
            })
        })
        .collect()
}

pub fn storage(v: &Vault) -> Result<Value> {
    let s = &v.state;
    let history = s
        .versions
        .iter()
        .flat_map(|e| e.h.parents.keys())
        .collect::<BTreeSet<_>>();
    let history_bytes: usize = s
        .versions
        .iter()
        .filter(|e| s.visible(e) && history.contains(&e.h.id))
        .map(|e| e.h.size)
        .sum();
    let reclaimable: usize = select(s, 180, 30, now()).iter().map(|e| e.size).sum();
    let mut used = 0u64;
    for name in ["ledger.db", "ledger.db-wal", "ledger.db-shm"] {
        match std::fs::symlink_metadata(v.dir.join(name)) {
            Ok(m) if m.is_file() => used += m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && name != "ledger.db" => (),
            _ => return Err(Error::Io),
        }
    }
    Ok(json!({
        "local":{"used_bytes":used, "history_bytes":history_bytes,"available_bytes":fs::available_bytes(&v.dir),
            "reclaimable_bytes":reclaimable, "used_scope":"ledger_wal_shm",
            "reclaimable_scope":"eligible_plaintext", "physical_reclaimable_bytes":null},
        "cloud":{"used_bytes":null,"history_bytes":null,"available_bytes":null,"reclaimable_bytes":null,
          "reason": match &s.settings.remote {
             Some(Remote::Git(_))=>"git_history_retained",
             Some(Remote::Gcs{..})=>"gcs_retention_unverified",
             None=>"local_only"
          }}
    }))
}

fn pin_file(v: &Vault, file: &str) -> Result<Option<fs::Guard>> {
    let b = v.state.bindings.get(file).ok_or(Error::Stale)?;
    if b.absent {
        return match fs::pin_read(&v.root, &b.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(Error::Stale),
        };
    }
    let mut guard = fs::pin_read(&v.root, &b.path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::Stale,
        _ => Error::Io,
    })?;
    let snapshot = guard.snapshot()?;
    if scan::detect(&b.path, &snapshot.bytes).is_some() {
        return Err(Error::Withheld);
    }
    if snapshot.identity != b.identity || snapshot.bytes != v.bound_bytes(b)? {
        return Err(Error::Stale);
    }
    Ok(Some(guard))
}

fn verify_records(v: &Vault, ids: &BTreeSet<String>) -> Result<Vec<fs::Guard>> {
    let mut files = BTreeSet::new();
    let mut guards = Vec::new();
    for key in ids {
        let h = &v.state.entry(key).ok_or(Error::Corrupt)?.h;
        if files.insert(&h.file)
            && let Some(guard) = pin_file(v, &h.file)?
        {
            guards.push(guard);
        }
    }
    for e in &v.state.versions {
        if files.contains(&e.h.file) && !v.state.sync.pruned.contains(&e.h.id) {
            let data = v.bytes(&e.h)?;
            if scan::detect(&e.h.path, &data).is_some() {
                return Err(Error::Withheld);
            }
        }
    }
    v.check_root()?;
    Ok(guards)
}

pub fn apply_pending(v: &mut Vault) -> Result<()> {
    let s = &v.state;
    if s.sync.pruned.is_empty() || s.incomplete {
        return Ok(());
    }
    let blocked = protected(s);
    let mut ids = BTreeSet::new();
    for key in &s.sync.pruned {
        if let Some(e) = s.entry(key)
            && !blocked.contains(e.h.file.as_str())
            && v.has_body(key)?
        {
            ids.insert(key.clone());
        }
    }
    if !ids.is_empty() {
        let _guards = verify_records(v, &ids)?;
        v.remove_bodies(&ids.iter().map(String::as_str).collect::<Vec<_>>())?;
    }
    Ok(())
}

fn fingerprint(s: &State, args: &Prune, items: &[Candidate<'_>]) -> Result<String> {
    Ok(digest(&serde_json::to_vec(&(
        args.text_days,
        args.attachment_days,
        args.shared,
        items,
        &s.settings,
        &s.sync.revision,
        &s.devices,
        s.versions.len(),
        &s.bindings,
    ))?))
}

// 状態と共通キーを取り出し、保管先の本文を照合する間は記録用の排他を解く。
fn for_verification(v: Vault) -> (State, Key) {
    (v.state, v.shared)
}

pub fn run(root: &Path, args: Prune, json: bool) -> Result<Output> {
    use std::fmt::Write;
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::from_secs(5))?;
    let mut v = Vault::open(root)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    if args.shared
        && args.preview
        && !v.state.settings.paused
        && let Some(remote) = v.state.settings.remote.clone()
    {
        // 端末が増えたまま古い端末数と再使用できない確認IDを示さない。
        // 通信中は自動記録を止めず、プレビューだけでは受信・送信しない。
        drop(v);
        let head = remote.open(&dir)?.head()?.ok_or(Error::Raced)?;
        v = Vault::open(root)?;
        if v.state.settings.remote.as_ref() != Some(&remote)
            || v.state.sync.revision.as_ref() != Some(&head.revision)
        {
            return Err(Error::SharedPruneChanged);
        }
    }
    let s = &v.state;
    let remote = s.settings.remote.clone();
    if args.shared && remote.is_none() {
        return Err(Error::Invalid);
    }
    if remote.is_some() && !args.shared {
        return Err(Error::SharedPrune);
    }
    if args.shared && s.settings.paused {
        return Err(Error::Paused);
    }
    let items = select(s, args.text_days, args.attachment_days, now());
    let ids = items
        .iter()
        .map(|i| i.id.to_owned())
        .collect::<BTreeSet<_>>();
    let bytes: usize = items.iter().map(|i| i.size).sum();
    let backend = remote.as_ref().map_or("local", Remote::kind);
    let binding = fingerprint(s, &args, &items)?;
    let mut data = json!({"items":items,"bytes":bytes,"backend":backend,"preview":args.preview,
        "text_days":args.text_days,"attachment_days":args.attachment_days,
        "devices":s.devices.values().collect::<Vec<_>>(),"cloud_reclaimable_bytes":null,
        "physical_reclaimable_bytes":null,"pruned":0,
        "shared":args.shared,"older_clients_can_sync":if args.shared && !items.is_empty() {Some(false)} else {None},
        "sync_on_other_devices":if args.shared {Some("next_connection")} else {None},
        "known_at":s.sync.last_check.map(stamp),
        "older_storage_may_remain":true,"reclaimable_scope":"eligible_plaintext",
        "management_format_after":if items.is_empty() {s.format} else {2},
        "requires_updated_reader":!items.is_empty() || s.format==2});
    let mut message = format!(
        "整理対象のバージョン数 {}  データサイズ {bytes} バイト　空き容量の増加は未確認です。\n",
        items.len()
    );
    for i in items {
        writeln!(
            message,
            "{}  {}  {} バイト  更新日時 {}",
            i.id,
            safe(i.path),
            i.size,
            i.superseded_at
        )
        .unwrap();
    }
    if !ids.is_empty() {
        message.push_str("削除したバージョンの内容は履歴から復元できません。先にバックアップを確認してください。処理後は以前のバージョンで履歴データベースを開けなくなります。\n");
    }
    if args.shared {
        let devices = s
            .devices
            .values()
            .map(|name| safe(name))
            .collect::<Vec<_>>()
            .join("、");
        writeln!(
            message,
            "同期先 {backend} で確認した端末は {} 台です。\n対象端末  {devices}",
            s.devices.len()
        )
        .unwrap();
        if !ids.is_empty() {
            message.push_str("確定すると以前のバージョンでは同期できなくなります。ほかの端末でも次の接続後は、以前のバージョンで履歴データベースを開けません。すべての端末で対応バージョンを使ってください。\n");
        }
        message.push_str("過去のコミット、同期先の旧世代、別に保存したバックアップは残ります。\n");
    }
    if !args.preview && args.confirm.is_none() {
        return Err(Error::Confirm);
    }
    if args.preview {
        if !ids.is_empty() {
            let _guards = verify_records(&v, &ids)?;
            v.reserve_ticket()?;
            let ticket = v.preview("prune", &binding)?;
            data["confirmation_id"] = json!(ticket);
            writeln!(message, "確認ID  {ticket}").unwrap();
        }
        return Ok(success("vault", json, data, message));
    }
    v.confirm(
        "prune",
        &binding,
        args.confirm.as_deref().ok_or(Error::Confirm)?,
    )?;
    if ids.is_empty() {
        return Err(Error::Confirm);
    }
    let guards;
    if let Some(remote) = remote {
        verify_records(&v, &ids)?;
        let (state, key) = for_verification(v);
        let mut b = remote.open(&dir)?;
        let head = b.head()?.ok_or(Error::Raced)?;
        if Some(&head.revision) != state.sync.revision.as_ref() {
            return Err(Error::SharedPruneChanged);
        }
        let mut c = Catalog::decode(&state.vault, &key, &head)?;
        c.verify(&mut b, &head, Some(&state))?;
        let files = state
            .versions
            .iter()
            .filter(|e| ids.contains(&e.h.id))
            .map(|e| e.h.file.as_str())
            .collect::<BTreeSet<_>>();
        for obj in &c.entries {
            if files.contains(obj.h.file.as_str())
                && !ids.contains(&obj.h.id)
                && !c.pruned.contains(&obj.h.id)
            {
                let encrypted = b.read(&obj.name, &obj.oid)?;
                let ctx = sync::catalog::context(&c.vault, &obj.h, &obj.name);
                if !obj.h.matches(&key.open(&ctx, &encrypted)?) {
                    return Err(Error::Corrupt);
                }
            }
        }
        v = Vault::open(root)?;
        let current = select(&v.state, args.text_days, args.attachment_days, now());
        if v.state.vault != state.vault || fingerprint(&v.state, &args, &current)? != binding {
            return Err(Error::Confirm);
        }
        verify_records(&v, &ids)?;
        v.reserve_shared(1)?;
        c.pruned.extend(ids.iter().cloned());
        let updated = sync::publish(&mut b, &mut c, &v.shared, Some(&head))?;
        c.note(&mut v.state, &updated)?;
        // 通信中に外部エディタが保存した場合は本文を消さず、次の照合で再開する。
        guards = match verify_records(&v, &ids) {
            Ok(value) => value,
            Err(e) => {
                v.save()?;
                return Err(e);
            }
        };
    } else {
        guards = verify_records(&v, &ids)?;
        v.state.sync.pruned.extend(ids.iter().cloned());
        v.state.epoch = id()?;
    }
    v.remove_bodies(&ids.iter().map(String::as_str).collect::<Vec<_>>())?;
    drop(guards);
    data["pruned"] = json!(ids.len());
    message.push_str(
        "指定したバージョンの内容を履歴から削除しました。作業ファイルは変更していません。\n",
    );
    Ok(success("vault", json, data, message))
}
