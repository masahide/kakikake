mod apply;
pub(super) mod catalog;
mod transfer;
use super::{
    super::Output,
    Error, Result,
    crypto::Key,
    error::success,
    ledger::{self, Vault},
    model::*,
    resolve, scan,
    storage::{Backend, Head, Remote},
};
use catalog::Catalog;
use serde_json::json;
use std::{path::Path, sync::atomic::AtomicBool, time::Duration};

#[derive(clap::Args)]
pub struct Sync {
    #[command(subcommand)]
    action: Option<Action>,
}
#[derive(clap::Subcommand)]
enum Action {
    Pause,
    Resume,
    Resolve(resolve::Options),
}
impl Sync {
    pub fn needs_stdin(&self) -> bool {
        matches!(&self.action,Some(Action::Resolve(r)) if r.stdin)
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Stats {
    received: usize,
    sent: usize,
    applied: usize,
    conflicts: usize,
    pub(super) incomplete: bool,
    // 以前のバージョンの sync_finished には内訳がない。未集計を 0 件として表示しない。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unsent: Option<Unsent>,
}

// 照合で新たに検出した件数とは別に、送受信後も残る保留を数える。
// 同じ文書で複数の理由が併存し得るため、合計は出さない。
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Unsent {
    identity_unknown: usize,
    identity_conflict: usize,
    content_withheld: usize,
}

impl Unsent {
    pub(super) fn from_state(s: &State) -> Self {
        Self {
            identity_unknown: s.candidates.keys().filter(|f| !s.suppressed(f)).count(),
            identity_conflict: s
                .holds
                .iter()
                .filter(|(f, why)| !s.suppressed(f) && *why == "identity_conflict")
                .count(),
            content_withheld: s
                .versions
                .iter()
                .filter(|e| e.sent.is_none() && e.detection.is_some() && !s.suppressed(&e.h.file))
                .count(),
        }
    }

    fn reasons(&self) -> impl Iterator<Item = (&'static str, usize)> {
        [
            (
                "同名ファイルの置き換え（identity_unknown）",
                self.identity_unknown,
            ),
            (
                "名前と実体の不一致（identity_conflict）",
                self.identity_conflict,
            ),
            ("内容の検出（content_withheld）", self.content_withheld),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
    }

    pub(super) fn summary(&self) -> Option<String> {
        let reasons = self
            .reasons()
            .map(|(reason, n)| format!("{reason} {n}件"))
            .collect::<Vec<_>>();
        (!reasons.is_empty()).then(|| format!("保留のため未送信　{}", reasons.join("　")))
    }
}

impl Stats {
    pub(super) fn next_step(&self) -> Option<&'static str> {
        self.unsent
            .as_ref()?
            .reasons()
            .next()
            .map(|_| "kakikake status")
    }

    pub(super) fn summary(&self) -> String {
        let mut msg = format!(
            "送信 {}件　受信 {}件　反映 {}件　競合 {}件",
            self.sent, self.received, self.applied, self.conflicts
        );
        if let Some(held) = self.unsent.as_ref().and_then(Unsent::summary) {
            msg.push_str(&format!("　{held}　kakikake status で確認してください"));
        }
        msg
    }
}

pub fn command(
    root: &Path,
    args: Sync,
    input: Option<&str>,
    json: bool,
    gap: &AtomicBool,
) -> Result<Output> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::from_secs(10))?;
    if let Some(Action::Resolve(opts)) = args.action {
        return resolve::run(root, opts, input, json);
    }
    if let Some(action) = args.action {
        let mut v = Vault::open(root)?;
        if v.state.initializing.is_some() {
            return Err(Error::NotReady);
        }
        if v.state.settings.remote.is_none() {
            return Err(Error::NeedInput);
        }
        let pause = matches!(action, Action::Pause);
        if v.state.settings.paused != pause {
            v.state.settings.paused = pause;
            v.state.settings.generation += 1;
            v.state.epoch = id()?;
            v.save()?;
        }
        if pause {
            return Ok(success(
                "sync",
                json,
                json!({"paused":true}),
                "同期を停止しました。ローカルでの記録は続けられます。\n".to_string(),
            ));
        }
    }
    let stats = sync_locked(root, false, gap, |_| {})?;
    let msg = format!("{}\n", stats.summary());
    let mut payload = json!({"sent":stats.sent,"received":stats.received,"applied":stats.applied,"conflicts":stats.conflicts,"paused":false,"unsent":stats.unsent});
    if let Some(step) = stats.next_step() {
        payload["next_step"] = json!(step);
    }
    if stats.incomplete {
        let (code, key, note) = Error::Partial.info();
        payload["error"] = json!({"code":key,"message":note});
        let mut out = success("sync", json, payload, msg);
        out.code = code;
        if !json {
            out.stderr = format!("{note}\n");
        }
        return Ok(out);
    }
    Ok(success("sync", json, payload, msg))
}
pub(super) fn background(
    root: &Path,
    gap: &AtomicBool,
    on_scan: impl FnOnce(scan::Stats),
) -> Result<Stats> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::ZERO)?;
    sync_locked(root, false, gap, on_scan)
}
pub fn start(root: &Path) -> Result<()> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::ZERO)?;
    sync_locked(root, true, &AtomicBool::new(true), |_| {}).map(|_| ())
}
pub fn verify_join(home: &Path, remote: &Remote, vault: &str, key: &Key) -> Result<()> {
    let cache = home.join("join").join(vault);
    ledger::private_tree(&cache)?;
    let mut backend = remote.open(&cache)?;
    let head = backend.head()?.ok_or(Error::NotFound)?;
    let cat = Catalog::decode(vault, key, &head)?;
    cat.verify(&mut backend, &head, None)
}

fn sync_locked(
    root: &Path,
    initial: bool,
    gap: &AtomicBool,
    on_scan: impl FnOnce(scan::Stats),
) -> Result<Stats> {
    let (remote, dir, key, init, vault, device, scan) = {
        let mut v = Vault::open(root)?;
        if v.state.settings.paused {
            return Err(Error::Paused);
        }
        let init = v.state.initializing;
        if initial != init.is_some() {
            return Err(if initial {
                Error::Invalid
            } else {
                Error::NotReady
            });
        }
        let remote = v.state.settings.remote.clone().ok_or(Error::NeedInput)?;
        v.recover()?;
        let stats = v.scan_checked(gap)?;
        (
            remote,
            v.dir,
            v.shared,
            init,
            v.state.vault,
            v.state.device,
            stats,
        )
    };
    let incomplete = scan.incomplete;
    on_scan(scan);
    let run = || -> Result<Stats> {
        let mut backend = remote.open(&dir)?;
        let mut stats = Stats {
            incomplete,
            ..Stats::default()
        };
        for _ in 0..4 {
            let mut cycle = Cycle {
                backend: &mut backend,
                key: &key,
                vault: &vault,
                device: &device,
                initial: init,
            };
            match cycle.perform(root, &mut stats) {
                Err(Error::Raced) => continue,
                Err(e) => return Err(e),
                Ok(()) => return Ok(stats),
            }
        }
        Err(Error::Raced)
    };
    let result = run();
    if let Err(e) = &result
        && let Ok(mut v) = Vault::open(root)
    {
        v.state.sync.failed = Some((now(), e.info().1.into()));
        v.save()?;
    }
    result
}

struct Cycle<'a> {
    backend: &'a mut Backend,
    key: &'a Key,
    vault: &'a str,
    device: &'a str,
    initial: Option<bool>,
}
impl Cycle<'_> {
    fn perform(&mut self, root: &Path, stats: &mut Stats) -> Result<()> {
        let mut current = self.backend.head()?;
        let mut c = if let Some(ref head) = current {
            let c = Catalog::decode(self.vault, self.key, head)?;
            if self.initial == Some(false) && !c.devices.contains_key(self.device) {
                return Err(Error::Exists);
            }
            let mut v = Vault::open(root)?;
            c.verify(self.backend, head, Some(&v.state))?;
            c.note(&mut v.state, head)?;
            v.save()?;
            c
        } else {
            if self.initial != Some(false) || Vault::open(root)?.state.sync.revision.is_some() {
                return Err(Error::Corrupt);
            }
            Catalog::empty(self.vault.into())
        };
        let mut changed = false;
        if !c.devices.contains_key(self.device) {
            let v = Vault::open(root)?;
            c.devices
                .insert(self.device.to_string(), v.state.device_name().to_owned());
            changed = true;
        }
        if current.is_none() && matches!(self.backend, Backend::Gcs(_)) {
            // 予約オブジェクトを作成する前に一覧の初期世代を条件付きで確保する。
            Vault::open(root)?.reserve_shared(1)?;
            current = Some(publish(self.backend, &mut c, self.key, None)?);
            let mut v = Vault::open(root)?;
            c.note(&mut v.state, current.as_ref().unwrap())?;
            v.save()?;
            changed = false;
        }
        if let Some(ref head) = current {
            stats.received += transfer::receive(root, self.backend, &c, head)?;
        }
        {
            let v = Vault::open(root)?;
            changed |= transfer::collect_receipts(&v, &mut c)?;
            // 応答を失った配布停止の公開を失効させてから書き込みを再開する。
            // ここで状態を読むだけでは、以前の条件付き更新がまだ成功し得る。
            changed |= !v.state.sync.stopping.is_empty();
            changed |= !v.state.sync.reservations.is_empty();
        }
        let sent = transfer::send(root, self.backend, &mut c, current.as_ref())?;
        if changed || sent != 0 {
            {
                let v = Vault::open(root)?;
                v.check_root()?;
                for o in c.entries.iter().rev().take(sent) {
                    let e = v.state.entry(&o.h.id).ok_or(Error::Corrupt)?;
                    if !transfer::eligible(&v.state, e) {
                        return Err(Error::Raced);
                    }
                }
            }
            let next = publish(self.backend, &mut c, self.key, current.as_ref())?;
            stats.sent += sent;
            let mut v = Vault::open(root)?;
            c.note(&mut v.state, &next)?;
            v.state.sync.stopping.clear();
            v.save()?;
        }
        transfer::cancel_unused(root, self.backend, &c)?;
        let mut v = Vault::open(root)?;
        v.recover()?;
        apply::run(&mut v, stats)?;
        super::retention::apply_pending(&mut v)?;
        stats.unsent = Some(Unsent::from_state(&v.state));
        v.state.initializing = None;
        v.state.sync.last_success = Some(now());
        v.state.sync.failed = None;
        v.save()
    }
}

pub(super) fn publish(
    backend: &mut Backend,
    c: &mut Catalog,
    key: &Key,
    base: Option<&Head>,
) -> Result<Head> {
    c.sequence += 1;
    c.parent = base.map(|h| h.revision.clone());
    let data = c.encode(key)?;
    let revision = backend.publish(c.parent.as_deref(), &data, &c.objects())?;
    if let Backend::Gcs(g) = backend {
        let stored = g.read("head", &revision)?;
        if data != stored {
            return Err(Error::Corrupt);
        }
    }
    Ok(Head { revision, data })
}

// 削除の登録を先に条件付きで行う。Git の過去のコミットや端末の原本の物理消去は別問題。
pub fn purge(
    root: &Path,
    reference: &str,
    preview: bool,
    confirm: Option<&str>,
    json: bool,
) -> Result<Output> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::from_secs(4))?;
    let (remote, file, vault, key) = {
        let v = Vault::open(root)?;
        if v.state.settings.paused {
            return Err(Error::Paused);
        }
        let file = v.visible_header(reference)?.file.clone();
        (
            v.state.settings.remote.ok_or(Error::NeedInput)?,
            file,
            v.state.vault,
            v.shared,
        )
    };
    let mut b = remote.open(&dir)?;
    let head = b.head()?.ok_or(Error::NotFound)?;
    let mut c = Catalog::decode(&vault, &key, &head)?;
    let mut v = Vault::open(root)?;
    c.verify(&mut b, &head, Some(&v.state))?;
    let count = c.entries.iter().filter(|e| e.h.file == file).count();
    if count == 0 {
        return Err(Error::NotFound);
    }
    // 別のPCが公開した未取得のバージョンを、手元で内容を確認する前に配布停止しない。
    if c.entries
        .iter()
        .any(|o| o.h.file == file && v.state.entry(&o.h.id).is_none())
    {
        return Err(if preview {
            Error::Stale
        } else {
            Error::Confirm
        });
    }
    v.recover()?;
    if v.state.pending(&file) || v.state.sync.stopping.contains(&file) {
        return Err(Error::InDoubt);
    }
    if v.state.waiting(&file)
        || v.state.candidates.contains_key(&file)
        || v.state.missing.contains(&file)
        || v.state.holds.contains_key(&file)
        || v.state
            .versions
            .iter()
            .any(|e| e.h.file == file && e.sent.is_none())
    {
        return Err(Error::Conflict);
    }
    // 通知に先行した編集、問題のある置換、未公開の分岐を隠さない。
    let bound = v.state.bindings.get(&file).ok_or(Error::Stale)?;
    let heads = v.head_set(&file)?;
    if heads != bound.bases {
        return Err(Error::Stale);
    }
    if bound.absent {
        match super::fs::read(root, &bound.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(Error::Stale),
        }
    } else {
        v.check_binding(bound)?;
    }
    let binding = digest(&serde_json::to_vec(&(
        &file,
        &head.revision,
        heads,
        bound,
        &v.state.settings,
    ))?);
    if preview {
        v.reserve_ticket()?;
        let token = v.preview("purge", &binding)?;
        let visible = c
            .entries
            .iter()
            .filter(|o| o.h.file == file)
            .filter_map(|o| v.visible_header(&o.h.id).ok().map(|h| &h.id))
            .collect::<Vec<_>>();
        let devices = c.devices.values().collect::<Vec<_>>();
        let why = if matches!(remote, Remote::Git(_)) {
            "過去の Git コミットとキャッシュの消去は確認できません。"
        } else {
            "GCS のオブジェクト・旧世代・保持期間内のデータの消去は確認できません。"
        };
        return Ok(success(
            "vault",
            json,
            json!({"file_id":file,"versions":count,"confirmation_id":token,"erased":false,
            "visible_refs":visible,"devices":devices,"backend":remote.kind(),"device_acks":null,
            "erasure":super::status::erasure_details(&v.state,true),
            "may_require_updated_reader":true,"upgrade_on":["stopped_file_renamed","quarantine_resolved"],
            "action":"stop_distribution","deletes_working_files":false}),
            format!(
                "このファイルの同期済みバージョン（{count}件）の配布を停止します。各PCの作業ファイルと履歴データベースは残ります。\n表示できるバージョン  {}\n登録端末  {}\n{why}\n配布停止後のファイル名変更を記録した端末や、隔離を解除・破棄した端末では、以前のバージョンで履歴データベースを開けなくなります。\n確認ID  {token}\n",
                visible
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                devices
                    .iter()
                    .map(|s| super::error::safe(s))
                    .collect::<Vec<_>>()
                    .join("、")
            ),
        ));
    }
    v.confirm("purge", &binding, confirm.ok_or(Error::Confirm)?)?;
    // 送信中も他のファイルは編集可能。応答を受けるまではこのIDだけを凍結。
    v.state.sync.stopping.insert(file.clone());
    v.state.epoch = id()?;
    v.reserve_shared(1)?;
    drop(v);
    c.retired.insert(file.clone());
    c.entries.retain(|o| {
        if o.h.file == file {
            c.receipts.remove(&o.h.id);
            c.pruned.remove(&o.h.id);
            false
        } else {
            true
        }
    });
    let result = publish(&mut b, &mut c, &key, Some(&head))?;
    let mut v = Vault::open(root)?;
    c.note(&mut v.state, &result)?;
    v.state.sync.stopping.remove(&file);
    v.save()?;
    Ok(success(
        "vault",
        json,
        json!({"file_id":file,"stopped":true,"erased":false,"erasure":super::status::erasure(&v.state)}),
        "配布停止を登録しました。作業ファイルや同期先の履歴は残っており、完全消去は未完了です。\n"
            .into(),
    ))
}
