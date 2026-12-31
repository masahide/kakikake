//! 1Password に同期キーを保存する操作と、中断した初回登録の再開。
use super::*;

#[derive(clap::Args)]
pub(super) struct Retry {
    #[arg(long, conflicts_with = "op_create")]
    op_document: Option<String>,
    #[arg(long)]
    op_create: bool,
    #[arg(long)]
    op_exe: Option<PathBuf>,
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
        "保管庫でタイトルを確認し、vault retry --op-document <ID> で照合してください。未作成と確認した場合だけ vault retry --op-create で同じキーを保存できます。"
    } else {
        "元のファイルを残し、保管庫でタイトルを確認してください。vault key-upload に --op-document <ID> を追加して照合できます。"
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

pub(super) fn initialize(mut v: Vault, mut options: op::Options, json: bool) -> Result<Output> {
    // 新規作成時は CLI 起動に先立って同じキーを端末の通常の保護領域に確保済み。
    // 参加時は読み取りと同期先の検証を登録前に終えている。
    if options.op_document.is_none() {
        let doc = match options.save(&v.shared, &v.state.vault, op::Purpose::Sync) {
            Ok(id) => id,
            Err(err) => return pending(&v, &options, err, json),
        };
        options.op_document = Some(doc);
        v.state.op_registration = Some(options.registration()?);
        v.save()?;
    }
    let document = options.op_document.as_deref().ok_or(Error::Corrupt)?;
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
    let out = result.unwrap_or_else(|e| e.output("vault", json));
    options.annotate(out, document, json)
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

pub(super) fn upload(selected: Option<&Path>, args: Upload, json: bool) -> Result<Output> {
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
            format!("Document {id} と照合します")
        } else {
            "新しい Document に保存します".to_owned()
        };
        return Ok(success(
            "vault",
            json,
            json!({
                "vault_id":vault, "op_account":args.op.op_account,"op_vault":args.op.op_vault,
                "op_document":scope.document, "confirmation_id":token
            }),
            format!(
                "同期キー Kakikake Sync {vault} を 1Password の{action}。元のファイルは残ります。\nアカウント {}  保管庫 {}\n確認ID  {token}\n",
                args.op.op_account.as_deref().unwrap_or_default(),
                args.op.op_vault.as_deref().unwrap_or_default()
            ),
        ));
    }
    v.confirm(
        "key-upload",
        &binding,
        args.confirm.as_deref().ok_or(Error::Confirm)?,
    )?;
    let doc = if let Some(doc) = scope.document {
        args.op.verify(&key, &vault)?;
        doc
    } else {
        args.op.check_executable()?;
        // 応答が不明でも、同じ確認 ID で重複作成しない。
        v.state.epoch = id()?;
        v.save()?;
        match args.op.save(&key, &vault, op::Purpose::Sync) {
            Ok(id) => id,
            Err(err) => return pending(&v, &args.op, err, json),
        }
    };
    args.op.annotate(
        success(
            "vault",
            json,
            json!({"vault_id":vault, "verified":true}),
            "同期キーを照合しました。元のファイルは残っています。\n".to_owned(),
        ),
        &doc,
        json,
    )
}
