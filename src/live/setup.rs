//! 登録と参加。作業フォルダ、同期キーのファイル、送信先は別の領域とする。
pub(super) mod guided;
mod join_command;
mod one_password;

use super::{
    super::Output,
    Error, Result,
    crypto::Key,
    error::{safe, success},
    fs, ignore,
    ledger::{self, Vault},
    model::*,
    op, scan,
    storage::Remote,
    sync,
};
use crate::cli::i18n::{common, setup as msg};
use serde_json::json;
use std::{
    fmt::Write,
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
    JoinCommand(join_command::JoinCommand),
    List,
    Current,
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
        #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
        sync_ignore: Option<bool>,
        #[arg(long, conflicts_with_all = ["default", "include", "exclude", "sync_ignore"])]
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
    sync_ignore: bool,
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

fn register(args: Register, join: bool, json: bool, intent: Option<SetupIntent>) -> Result<Output> {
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
    // Guided setup already verified the selected server through gh. Direct
    // vault init/join must also check it before creating or loading a key.
    if intent.is_none()
        && let Some(Remote::Git(url)) = &remote
        && !Path::new(url).is_absolute()
    {
        let url = url.split_once('#').map_or(url.as_str(), |(url, _)| url);
        let repo = super::github::Repository::from_clone_url(url)?;
        super::github::require_login(&repo.host)?;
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
        sync_ignore: args.sync_ignore,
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
    let ignore = ignore::Rules::load(&root, settings.sync_ignore)?;
    if let Some(path) = &settings.default_path {
        ignore.require_tracked(path)?;
    }
    let listing = ignore.list(&root)?;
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
        setup: intent,
        recovery_path: key_file,
        device: device.clone(),
        devices: [(device, args.device)].into(),
        settings,
        ignore,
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
        msg::registered(safe(s.device_name()), kind, s.versions.len()),
    ))
}

#[derive(serde::Serialize)]
struct VaultInfo {
    root: String,
    vault_id: String,
    device: String,
    backend: &'static str,
}

impl From<&State> for VaultInfo {
    fn from(s: &State) -> Self {
        Self {
            root: safe(&s.root),
            vault_id: s.vault.clone(),
            device: safe(s.device_name()),
            backend: s.settings.remote.as_ref().map_or("local", Remote::kind),
        }
    }
}

fn list(json: bool) -> Result<Output> {
    let mut items = Vec::new();
    let mut unreadable = 0;
    for dir in ledger::registered_dirs()? {
        match ledger::registered_state(&dir) {
            Ok(s) => items.push(VaultInfo::from(&s)),
            Err(_) => unreadable += 1,
        }
    }
    items.sort_by(|a, b| a.root.cmp(&b.root));
    let mut text = String::new();
    for item in &items {
        text.push_str(&item.root);
        text.push('\n');
    }
    if items.is_empty() && unreadable == 0 {
        text.push_str(msg::no_folders());
    }
    let mut data = json!({"items":items, "unreadable":unreadable});
    if unreadable != 0 {
        data["error"] = json!({"code":"partial_result", "message":msg::unreadable_folders()});
    }
    let mut out = success("vault", json, data, text);
    if unreadable != 0 {
        out.code = 8;
        if !json {
            out.stderr = msg::unreadable_count(unreadable);
        }
    }
    Ok(out)
}

pub fn run(selected: Option<PathBuf>, setup: Setup, json: bool) -> Result<Output> {
    match setup.action {
        Operation::List if selected.is_none() => list(json),
        Operation::Current => {
            let v = Vault::open_history(&ledger::select(selected.as_deref())?)?;
            let info = VaultInfo::from(&v.state);
            Ok(success(
                "vault",
                json,
                json!(info),
                format!("{}\n", info.root),
            ))
        }
        Operation::Init(args) if selected.is_none() => register(args, false, json, None),
        Operation::Join(args) if selected.is_none() => register(args, true, json, None),
        Operation::JoinCommand(args) => join_command::run(selected.as_deref(), args, json),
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
            sync_ignore,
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
            if let Some(enabled) = sync_ignore {
                next.sync_ignore = enabled;
            }
            if let Some(p) = default {
                let path = default_note(&p)?;
                v.state.ignore.require_tracked(&path)?;
                next.default_path = Some(path);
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
            let rules = v.state.ignore.custom_count();
            let excluded = if next.excluded.is_empty() {
                msg::none().to_string()
            } else {
                safe(&next.excluded.join(common::list_separator()))
            };
            let mut message = msg::scope(
                safe(next.default_path.as_deref().unwrap_or(msg::not_set())),
                ignore::DIRECTORIES.join(common::list_separator()),
                rules,
                if next.sync_ignore {
                    msg::on()
                } else {
                    msg::off()
                },
                excluded,
            );
            if next.remote.is_some() {
                message.push_str(msg::scope_history());
            }
            if let Some(id) = &ticket {
                writeln!(message, "{}", common::confirmation(id)).unwrap();
            }
            Ok(success(
                "vault",
                json,
                json!({"default":next.default_path,"excluded":next.excluded,"paused":next.paused,
                    "ignore":{"rules":rules,"default_directories":ignore::DIRECTORIES,"default_files":ignore::FILES,"dot_names":true,"sync_file":next.sync_ignore},
                    "send_excluded_history":false,"confirmation_id":ticket}),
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
        let message = msg::send_current(safe(&h.path), reference, h.size, backend, &ticket);
        return Ok(success(
            "vault",
            json,
            json!({"ref": reference, "path":h.path,"size":h.size,"backend":backend,
            "send_excluded_history":false,"confirmation_id":ticket}),
            message,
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
        msg::queued(reference),
    ))
}
