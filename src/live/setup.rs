//! 登録と参加。作業フォルダ、同期キーのファイル、送信先は別の領域とする。
mod one_password;

use super::{
    super::Output,
    Error, Result,
    crypto::Key,
    error::{safe, success},
    fs,
    ledger::{self, Vault},
    model::*,
    op, scan,
    storage::Remote,
    sync,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(clap::Args)]
pub struct Setup {
    #[command(subcommand)]
    action: Operation,
}
#[derive(clap::Subcommand)]
enum Operation {
    Init(Register),
    Join(Register),
    Retry(one_password::Retry),
    KeyUpload(one_password::Upload),
    Export(super::recovery::Export),
    Prune(super::retention::Prune),
    Scope {
        #[arg(long)]
        default: Option<String>,
        #[arg(long)]
        exclude: Vec<String>,
        #[arg(long)]
        include: Vec<String>,
        #[arg(long, conflicts_with_all = ["default", "include", "exclude"])]
        send_current: Option<String>,
        #[arg(long, conflicts_with = "confirm")]
        preview: bool,
        #[arg(long)]
        confirm: Option<String>,
    },
    Purge {
        #[arg(long)]
        file: String,
        #[arg(long, conflicts_with = "confirm")]
        preview: bool,
        #[arg(long)]
        confirm: Option<String>,
    },
}
#[derive(clap::Args)]
struct Register {
    root: PathBuf,
    #[arg(long)]
    device: String,
    #[arg(long, conflicts_with = "gcs")]
    git: Option<String>,
    #[arg(long)]
    gcs: Option<String>,
    #[arg(long, requires = "gcs")]
    gcs_emulator: Option<String>,
    #[arg(long, requires = "git")]
    private: bool,
    #[arg(long)]
    key_file: Option<PathBuf>,
    #[command(flatten)]
    op: op::Options,
    #[arg(long)]
    default: Option<String>,
    #[arg(long)]
    include_existing: bool,
    #[arg(long)]
    exclude: Vec<String>,
}

fn permitted(name: &str) -> Result<String> {
    let p = fs::relative(name)?;
    if scan::detect_text(&p).is_some() {
        return Err(Error::Withheld);
    }
    Ok(p)
}
fn default_note(p: &str) -> Result<String> {
    let path = permitted(p)?;
    scan::check_text(&path, b"")?;
    Ok(path)
}
fn abs(p: &Path) -> Result<PathBuf> {
    if p.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(Error::Invalid);
    }
    Ok(std::path::absolute(p)?)
}

#[cfg(windows)]
fn check_management_path(root: &Path, remote: Option<&Remote>) -> Result<()> {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Foundation::MAX_PATH;

    // 履歴データベースを WAL に切り替える前に -journal を作る。登録先のハッシュは
    // 作業フォルダの実在確認で表記が変わっても固定長。
    let journal = ledger::directory(root)?.join("ledger.db-journal");
    let Some(Component::Prefix(prefix)) = journal.components().next() else {
        return Err(Error::Invalid);
    };
    let path = journal.to_str().ok_or(Error::Invalid)?;
    let ordinary = match prefix.kind() {
        Prefix::Disk(_) => path,
        // Git の作業場所 cache.git は ledger.db と同じ長さ。拡張表記で
        // 履歴データベースだけを作れても、Git には通常表記で同じ余裕が必要。
        Prefix::VerbatimDisk(_) if matches!(remote, Some(Remote::Git(_))) => {
            path.strip_prefix(r"\\?\").ok_or(Error::Invalid)?
        }
        _ => return Ok(()),
    };
    if ordinary.encode_utf16().count() >= MAX_PATH as usize {
        return Err(Error::ManagementPathTooLong);
    }
    Ok(())
}

fn register(args: Register, join: bool, json: bool) -> Result<Output> {
    if !valid_device(&args.device) {
        return Err(Error::Invalid);
    }
    let mut locations = Vec::new();
    let remote = if let Some(url) = args.git {
        if Path::new(&url).is_absolute() {
            locations.push(PathBuf::from(&url));
        } else if !args.private {
            return Err(Error::Scope);
        }
        Some(Remote::Git(url))
    } else {
        args.gcs.map(|url| Remote::Gcs {
            url,
            emulator: args.gcs_emulator,
        })
    };
    if let Some(r) = &remote {
        r.validate()?;
    }
    let use_op = args.op.is_set();
    if use_op {
        if args.key_file.is_some() {
            return Err(Error::Invalid);
        }
        if join {
            args.op.validate_read()?;
        } else {
            args.op.validate_create()?;
        }
        args.op.check_executable()?;
    }
    if (remote.is_some() && args.key_file.is_none() && !use_op) || (remote.is_none() && join) {
        return Err(Error::NeedInput);
    }
    let key_file = args.key_file.as_deref().map(abs).transpose()?;
    if let Some(p) = &key_file {
        if !join && p.try_exists()? {
            return Err(Error::Exists);
        }
        locations.push(p.clone());
    }
    let mut excluded = args
        .exclude
        .iter()
        .map(|n| permitted(n))
        .collect::<Result<Vec<_>>>()?;
    excluded.sort();
    excluded.dedup();
    let settings = Settings {
        remote,
        default_path: args.default.as_deref().map(default_note).transpose()?,
        excluded,
        paused: false,
        generation: 0,
    };
    let p = abs(&args.root)?;
    let home = ledger::home()?;
    if !join && let Some(path) = key_file.as_deref() {
        ledger::ensure_separate(home.parent().ok_or(Error::Invalid)?, path)?;
    }
    ledger::ensure_separate(&home, &p)?;
    #[cfg(windows)]
    check_management_path(&p, settings.remote.as_ref())?;
    ledger::private_tree(&home)?;
    let _registry = ledger::lease(&home, "registry.lock", Duration::from_secs(2))?;
    ledger::validate_layout(
        &p,
        &locations.iter().map(|v| v.as_path()).collect::<Vec<_>>(),
    )?;
    let (vault, key) = if join {
        let (vault, key) = if use_op {
            args.op.load()?
        } else {
            Key::import(key_file.as_deref().ok_or(Error::NeedInput)?)?
        };
        // 誤ったキーでローカル設定も既存の一覧も変えない。
        sync::verify_join(
            &home,
            settings.remote.as_ref().ok_or(Error::NeedInput)?,
            &vault,
            &key,
        )?;
        (vault, key)
    } else {
        (id()?, Key::generate()?)
    };
    if !p.try_exists()? {
        let parent = fs::root(p.parent().ok_or(Error::Invalid)?)?;
        let leaf = fs::relative(
            p.file_name()
                .and_then(|v| v.to_str())
                .ok_or(Error::Invalid)?,
        )?;
        #[cfg(unix)]
        super::crypto::create_private_dir(&parent.join(leaf))?;
        #[cfg(not(unix))]
        std::fs::create_dir(parent.join(leaf))?;
    }
    let root = fs::root(&p)?;
    let listing = fs::list(&root)?;
    if listing.incomplete {
        return Err(Error::Io);
    }
    if !args.include_existing && listing.paths.iter().any(|s| scan::supported(s)) {
        return Err(Error::Scope);
    }
    ledger::validate_layout(
        &root,
        &locations.iter().map(|v| v.as_path()).collect::<Vec<_>>(),
    )?;
    if !join && let Some(p) = &key_file {
        key.export(p, &vault)?;
    }
    let device = id()?;
    let state = State {
        format: State::FORMAT,
        vault,
        root: root.to_str().ok_or(Error::Invalid)?.to_string(),
        root_id: fs::root_identity(&root)?,
        initializing: (settings.remote.is_some() || use_op).then_some(join),
        op_registration: use_op.then(|| args.op.registration()).transpose()?,
        device: device.clone(),
        devices: [(device, args.device)].into(),
        settings,
        versions: vec![],
        bindings: Default::default(),
        writes: Default::default(),
        candidates: Default::default(),
        replacement_holds: Default::default(),
        withdrawn: Default::default(),
        missing: Default::default(),
        holds: Default::default(),
        incomplete: false,
        sync: Default::default(),
        local_seals: 0,
        shared_seals: 0,
        epoch: id()?,
        index: Default::default(),
    };
    let mut v = Vault::create(root.clone(), state, key)?;
    if use_op {
        drop(_registry);
        return one_password::initialize(v, args.op, json);
    }
    let stats = v.scan()?;
    let configured = v.state.settings.remote.is_some();
    drop(v);
    drop(_registry);
    if stats.incomplete {
        return Err(Error::Partial);
    }
    if configured {
        sync::start(&root)?;
    }
    registered(&root, json)
}
fn registered(root: &Path, json: bool) -> Result<Output> {
    let v = Vault::open(root)?;
    let s = &v.state;
    let kind = s
        .settings
        .remote
        .as_ref()
        .map(Remote::kind)
        .unwrap_or("local");
    Ok(success(
        "vault",
        json,
        json!({"vault_id":s.vault,"device":s.device_name(),"recorded":s.versions.len(),"backend":kind,"watching":false}),
        format!(
            "{} に登録しました（{kind}）。記録 {}件\n自動記録を始めるには kakikake watch start を実行してください。\n",
            safe(s.device_name()),
            s.versions.len()
        ),
    ))
}
pub fn run(selected: Option<PathBuf>, setup: Setup, json: bool) -> Result<Output> {
    match setup.action {
        Operation::Init(args) if selected.is_none() => register(args, false, json),
        Operation::Join(args) if selected.is_none() => register(args, true, json),
        Operation::Export(args) => super::recovery::export(selected.as_deref(), args, json),
        Operation::Prune(args) => {
            super::retention::run(&ledger::select(selected.as_deref())?, args, json)
        }
        Operation::Retry(args) => one_password::retry(selected.as_deref(), args, json),
        Operation::KeyUpload(args) => one_password::upload(selected.as_deref(), args, json),
        Operation::Scope {
            default,
            exclude,
            include,
            send_current,
            preview,
            confirm,
        } => {
            let root = ledger::select(selected.as_deref())?;
            let dir = ledger::directory(&root)?;
            let _network = ledger::lease(&dir, "sync.lock", Duration::from_secs(2))?;
            let mut v = Vault::open(&root)?;
            if let Some(reference) = send_current {
                return allow_current(&mut v, &reference, preview, confirm.as_deref(), json);
            }
            let mut next = v.state.settings.clone();
            if let Some(p) = default {
                next.default_path = Some(default_note(&p)?);
            }
            for e in exclude {
                let p = permitted(&e)?;
                if !next.excluded.iter().any(|n| same_path(n, &p)) {
                    next.excluded.push(p);
                }
            }
            for e in include {
                let p = permitted(&e)?;
                next.excluded.retain(|n| !same_path(n, &p));
            }
            next.excluded.sort();
            let mut ticket = None;
            if next != v.state.settings {
                let hash = digest(&serde_json::to_vec(&next)?);
                if preview {
                    v.reserve_ticket()?;
                    ticket = Some(v.preview("scope", &hash)?);
                } else {
                    v.confirm("scope", &hash, confirm.as_deref().ok_or(Error::Confirm)?)?;
                    // 除外中の未記録の編集を、範囲を広げる前に旧設定で保存する。
                    if v.state.settings.excluded.iter().any(|x| next.in_scope(x)) {
                        v.recover()?;
                        // 常駐の通知状態を共有しない設定変更では置換を保留する。
                        if v.scan_checked(&std::sync::atomic::AtomicBool::new(true))?
                            .incomplete
                        {
                            return Err(Error::Partial);
                        }
                    }
                    next.generation += 1;
                    v.state.settings = next.clone();
                    // いったん対象外になった未送信の原文は、保留解決や範囲の再変更でも
                    // 自動で公開しない。新しいバージョンだけを新しい範囲で判断する。
                    for e in &mut v.state.versions {
                        e.private |= e.sent.is_none() && !next.in_scope(&e.h.path);
                    }
                    for c in v.state.candidates.values_mut().flatten() {
                        c.private |= !next.in_scope(&c.path);
                    }
                    for w in v.state.writes.values_mut() {
                        w.private |= !next.in_scope(&w.h.path);
                    }
                    v.state.epoch = id()?;
                    v.save()?;
                }
            }
            let message =
                format!(
                    "デフォルトのメモ  {}\n同期対象外  {}\n同期対象に戻しても、除外中のバージョンは自動送信しません。現在のバージョンを送るには kakikake vault scope --send-current <バージョンID> --preview を使います。\n{}\n",
                    safe(next.default_path.as_deref().unwrap_or("未設定")),
                    safe(&next.excluded.join("、")),
                    ticket
                        .as_ref()
                        .map(|s| format!("確認ID  {s}"))
                        .unwrap_or_else(
                            || "除外前に送信したバージョンは同期先に残ります。".to_string()
                        )
                );
            Ok(success(
                "vault",
                json,
                json!({"default":next.default_path,"excluded":next.excluded,"paused":next.paused,"send_excluded_history":false,"confirmation_id":ticket}),
                message,
            ))
        }
        Operation::Purge {
            file,
            preview,
            confirm,
        } => sync::purge(
            &ledger::select(selected.as_deref())?,
            &file,
            preview,
            confirm.as_deref(),
            json,
        ),
        _ => Err(Error::Invalid),
    }
}

// --include は後から加わるバージョンの設定。除外した内容の持ち出しは別に確認し、
// 確認時点でも手元の原本と一致する、指定された現在のバージョンだけを送信待ちにする。
fn allow_current(
    v: &mut Vault,
    reference: &str,
    preview: bool,
    confirm: Option<&str>,
    json: bool,
) -> Result<Output> {
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    let backend = v
        .state
        .settings
        .remote
        .as_ref()
        .ok_or(Error::NeedInput)?
        .kind();
    let h = v.visible_header(reference)?.clone();
    let file = &h.file;
    let entry = v.state.entry(reference).ok_or(Error::NotFound)?;
    if !entry.private
        || entry.sent.is_some()
        || !v.state.in_scope(&h.path)
        || h.change == Change::Deleted
    {
        return Err(Error::Scope);
    }
    if v.state.pending(file)
        || v.state.candidates.contains_key(file)
        || v.state.holds.contains_key(file)
        || v.state.missing.contains(file)
    {
        return Err(Error::Conflict);
    }
    let heads = v.head_set(file)?;
    let base = v.state.bindings.get(file).ok_or(Error::Stale)?;
    if v.state.waiting(file)
        || heads != [reference]
        || heads != base.bases
        || h.path != base.path
        || v.check_binding(base)? != v.bytes(&h)?
    {
        return Err(Error::Stale);
    }
    let binding = digest(&serde_json::to_vec(&(
        &h,
        base,
        &v.state.settings,
        &v.state.devices,
    ))?);
    if preview {
        v.reserve_ticket()?;
        let ticket = v.preview("send-current", &binding)?;
        let msg = format!(
            "除外していた {} の現在のバージョン {reference}（{} バイト）だけを {backend} への送信対象に戻します。過去のバージョンは送信しません。\n確認ID  {ticket}\n",
            safe(&h.path),
            h.size
        );
        return Ok(success(
            "vault",
            json,
            json!({"ref": reference, "path":h.path,"size":h.size,"backend":backend,
            "send_excluded_history":false,"confirmation_id":ticket}),
            msg,
        ));
    }
    v.confirm("send-current", &binding, confirm.ok_or(Error::Confirm)?)?;
    let index = *v.state.index.get(reference).ok_or(Error::Corrupt)?;
    v.state.versions[index].private = false;
    v.state.epoch = id()?;
    v.save()?;
    Ok(success(
        "vault",
        json,
        json!({"ref":reference, "cloud":{"state":"pending"},"paused":v.state.settings.paused}),
        format!("{reference} を送信待ちにしました。到着は status で確認できます。\n"),
    ))
}
