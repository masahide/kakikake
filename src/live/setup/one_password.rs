//! 1Password に同期キーを保存する操作と、中断した初回登録の再開。
use super::*;
use crate::cli::i18n::setup as msg;

#[derive(clap::Args)]
pub(super) struct Retry {
    #[arg(long, conflicts_with = "op_create")]
    pub(super) op_document: Option<String>,
    #[arg(long)]
    pub(super) op_create: bool,
    #[arg(long)]
    pub(super) op_exe: Option<PathBuf>,
}

#[derive(clap::Args)]
pub(super) struct Upload {
    #[arg(long)]
    key_file: PathBuf,
    #[command(flatten)]
    op: op::Options,
    #[arg(long, conflicts_with = "confirm")]
    preview: bool,
    #[arg(long)]
    confirm: Option<String>,
}

// 応答が失われた場合でも、利用者が目的の Document を探せる情報だけを返す。
fn pending(v: &Vault, options: &op::Options, error: Error, json: bool) -> Result<Output> {
    let mut out = error.output("vault", json);
    let title = format!("Kakikake Sync {}", v.state.vault);
    let next = if v.state.initializing.is_some() {
        msg::op_pending_init()
    } else {
        msg::op_pending_upload()
    };
    if json {
        let mut data: serde_json::Value = serde_json::from_str(&out.stdout)?;
        data["vault_id"] = json!(v.state.vault);
        data["op_account"] = json!(options.op_account);
        data["op_vault"] = json!(options.op_vault);
        data["op_title"] = json!(title);
        data["error"]["next"] = json!(next);
        out.stdout = format!("{data}\n");
    } else {
        out.stderr
            .push_str(&format!("1Password  {title}\n{next}\n"));
    }
    Ok(out)
}

struct JoinNote {
    command: String,
    saved: bool,
}

impl JoinNote {
    fn prepare(v: &Vault, options: &op::Options, created: bool) -> Option<Self> {
        let note = join_command::document_note(v.state.settings.remote.as_ref(), options, &v.root)?;
        // A recovered create response may refer to a Document the user has
        // since edited. Only write when this call created and verified it.
        let saved = created && options.write_join_note(&note.markdown).is_ok();
        Some(Self {
            command: note.command,
            saved,
        })
    }
}

pub(super) fn note_message(saved: bool, command: Option<&str>) -> String {
    if saved {
        msg::op_note_saved().to_owned()
    } else {
        command.map(msg::op_note_manual).unwrap_or_default()
    }
}

fn report(
    options: &op::Options,
    out: Output,
    note: Option<JoinNote>,
    json: bool,
) -> Result<Output> {
    let document = options.op_document.as_deref().ok_or(Error::Corrupt)?;
    let mut out = options.annotate(out, document, json)?;
    if let Some(note) = note {
        if json {
            let mut data: serde_json::Value = serde_json::from_str(&out.stdout)?;
            data["op_note_saved"] = json!(note.saved);
            if !note.saved {
                data["join_command"] = json!(note.command);
            }
            out.stdout = format!("{data}\n");
        } else {
            out.stdout
                .push_str(&note_message(note.saved, Some(&note.command)));
        }
    }
    Ok(out)
}

pub(super) fn initialize(mut v: Vault, mut options: op::Options, json: bool) -> Result<Output> {
    // 新規作成時は CLI 起動に先立って同じキーを端末の通常の保護領域に確保済み。
    // 参加時は読み取りと同期先の検証を登録前に終えている。
    let mut note = None;
    if options.op_document.is_none() {
        let (doc, created) = match options.save(&v.shared, &v.state.vault, op::Purpose::Sync) {
            Ok(id) => (id, true),
            Err(Error::OpUncertain) if v.state.setup.is_some() => {
                // The create response can be lost even though the Document exists.
                // Never issue a second create during recovery.
                let id = options
                    .find_sync_document(&v.state.vault)?
                    .ok_or(Error::OpUncertain)?;
                options.op_document = Some(id.clone());
                options.verify(&v.shared, &v.state.vault)?;
                (id, false)
            }
            Err(err) if v.state.setup.is_some() => return Err(err),
            Err(err) => return pending(&v, &options, err, json),
        };
        options.op_document = Some(doc);
        v.state.op_registration = Some(options.registration()?);
        v.save()?;
        note = JoinNote::prepare(&v, &options, created);
    } else if v.state.initializing == Some(false) {
        // Resuming an init with a known Document. Report the command without
        // overwriting a note that may have been edited since the first attempt.
        note = JoinNote::prepare(&v, &options, false);
    }
    let guided = v.state.setup.is_some();
    let result = (|| {
        let root = v.root.clone();
        if v.scan()?.incomplete {
            return Err(Error::Partial);
        }
        if v.state.settings.remote.is_none() {
            v.state.initializing = None;
            v.state.op_registration = None;
            v.save()?;
            drop(v);
        } else {
            drop(v);
            sync::start(&root)?;
        }
        registered(&root, json)
    })();
    let out = if guided {
        result?
    } else {
        result.unwrap_or_else(|e| e.output("vault", json))
    };
    report(&options, out, note, json)
}

pub(super) fn retry(selected: Option<&Path>, args: Retry, json: bool) -> Result<Output> {
    let root = ledger::select(selected)?;
    let mut v = Vault::open(&root)?;
    let specified = args.op_create || args.op_document.is_some() || args.op_exe.is_some();
    let Some(scope) = &v.state.op_registration else {
        if specified {
            return Err(Error::Invalid);
        }
        drop(v);
        sync::start(&root)?;
        return registered(&root, json);
    };
    let mut options = scope.options(args.op_exe);
    if scope.document.is_some() {
        // 保存確認後に初回同期だけ失敗した場合は 1Password を呼ばない。
        if specified {
            return Err(Error::Invalid);
        }
    } else if let Some(doc) = args.op_document {
        options.op_document = Some(doc);
        options.verify(&v.shared, &v.state.vault)?;
        v.state.op_registration = Some(options.registration()?);
        v.save()?;
    } else if !args.op_create {
        return pending(&v, &options, Error::OpUncertain, json);
    }
    initialize(v, options, json)
}

pub(super) fn upload(selected: Option<&Path>, mut args: Upload, json: bool) -> Result<Output> {
    let scope = args.op.registration()?;
    let root = ledger::select(selected)?;
    let mut v = Vault::open(&root)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    let path = abs(&args.key_file)?;
    let (vault, key) = Key::import(&path)?;
    if vault != v.state.vault || key.recovery_bytes(&vault)? != v.shared.recovery_bytes(&vault)? {
        return Err(Error::Corrupt);
    }
    let binding = digest(&serde_json::to_vec(&(&vault, &path, &args.op))?);
    if args.preview {
        v.reserve_ticket()?;
        let token = v.preview("key-upload", &binding)?;
        let action = if let Some(id) = &scope.document {
            msg::op_match(id)
        } else {
            msg::op_save().to_owned()
        };
        return Ok(success(
            "vault",
            json,
            json!({
                "vault_id":vault, "op_account":args.op.op_account,"op_vault":args.op.op_vault,
                "op_document":scope.document, "confirmation_id":token
            }),
            msg::op_upload(
                vault,
                action,
                args.op.op_account.as_deref().unwrap_or_default(),
                args.op.op_vault.as_deref().unwrap_or_default(),
                token,
            ),
        ));
    }
    v.confirm(
        "key-upload",
        &binding,
        args.confirm.as_deref().ok_or(Error::Confirm)?,
    )?;
    let note = if scope.document.is_some() {
        args.op.verify(&key, &vault)?;
        None
    } else {
        args.op.check_executable()?;
        // 応答が不明でも、同じ確認 ID で重複作成しない。
        v.state.epoch = id()?;
        v.save()?;
        match args.op.save(&key, &vault, op::Purpose::Sync) {
            Ok(id) => {
                args.op.op_document = Some(id);
                JoinNote::prepare(&v, &args.op, true)
            }
            Err(err) => return pending(&v, &args.op, err, json),
        }
    };
    report(
        &args.op,
        success(
            "vault",
            json,
            json!({"vault_id":vault, "verified":true}),
            msg::op_verified().to_owned(),
        ),
        note,
        json,
    )
}
