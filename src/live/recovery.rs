//! 同期を始めずに、読み戻して検証した記録だけを別の場所へ取り出す。
mod archive;
mod cloud;
mod plan;
mod working;

use super::{
    super::{Command, Output},
    Error, Result,
    crypto::Key,
    destination::{Destination, Plaintext},
    error::{safe, success},
    fs,
    ledger::{self, Vault},
    model::*,
    scan,
};
use plan::{Include, Item, Plan};
use serde_json::json;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

#[derive(clap::Args)]
pub struct Restore {
    #[arg(conflicts_with_all = ["from", "history", "deleted", "key_file", "git", "gcs", "gcs_emulator"])]
    reference: Option<String>,
    #[arg(long, required_unless_present = "reference")]
    from: Option<PathBuf>,
    #[arg(long)]
    to: PathBuf,
    #[arg(long)]
    key_file: Option<PathBuf>,
    #[arg(long, conflicts_with = "gcs")]
    git: Option<PathBuf>,
    #[arg(long, requires = "gcs_emulator")]
    gcs: Option<String>,
    #[arg(long, requires = "gcs")]
    gcs_emulator: Option<String>,
    #[command(flatten)]
    include: Include,
}

#[derive(clap::Args)]
pub struct Export {
    #[arg(long)]
    to: PathBuf,
    #[command(flatten)]
    include: Include,
    #[arg(long, conflicts_with = "confirm")]
    preview: bool,
    #[arg(long)]
    confirm: Option<String>,
}

#[derive(clap::Args)]
pub struct Backup {
    #[command(subcommand)]
    action: BackupAction,
}
#[derive(clap::Subcommand)]
enum BackupAction {
    Create {
        #[command(flatten)]
        args: Export,
        #[arg(long)]
        key_file: PathBuf,
    },
    Verify {
        #[arg(long)]
        from: PathBuf,
        #[arg(long)]
        key_file: PathBuf,
    },
}

fn local(selected: Option<&Path>) -> Result<Vault> {
    let v = Vault::open(&ledger::select(selected)?)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    Ok(v)
}

pub fn run(selected: Option<&Path>, cmd: Command, json: bool) -> Result<Output> {
    match cmd {
        Command::Backup(Backup {
            action: BackupAction::Create { args, key_file },
        }) => create(selected, args, Some(key_file), json),
        Command::Backup(Backup {
            action: BackupAction::Verify { from, key_file },
        }) if selected.is_none() => archive::read(&from, &key_file, None, json),
        Command::Restore(args) => {
            let dest = Destination::new(&args.to)?;
            if let Some(reference) = args.reference {
                let v = local(selected)?;
                let h = v.visible_header(&reference)?;
                if h.change == Change::Deleted {
                    return Err(Error::NotFound);
                }
                let data = Zeroizing::new(v.bytes(h)?);
                if scan::detect(&h.path, &data).is_some() {
                    return Err(Error::Withheld);
                }
                dest.write_one(&data)?;
                return Ok(success(
                    "restore",
                    json,
                    json!({"ref":reference,"path":h.path,"recorded_at":stamp(h.at),"bytes":data.len(),"sync_started":false}),
                    format!(
                        "{} の記録を別の場所に復元しました。同期は開始していません。\n",
                        stamp(h.at)
                    ),
                ));
            }
            let from = args.from.as_deref().ok_or(Error::Invalid)?;
            if selected.is_some() {
                return Err(Error::Invalid);
            }
            let key = args.key_file.as_deref().ok_or(Error::NeedInput)?;
            if from == Path::new("cloud") {
                let remote = match (args.git, args.gcs, args.gcs_emulator) {
                    (Some(p), None, None) => cloud::local_git(&p, key, &dest)?,
                    (None, Some(url), Some(emulator)) => super::storage::Remote::Gcs {
                        url,
                        emulator: Some(emulator),
                    },
                    _ => return Err(Error::NeedInput),
                };
                return cloud::recover(remote, key, &dest, args.include, json);
            }
            if args.git.is_some()
                || args.gcs.is_some()
                || args.include.history
                || args.include.deleted
            {
                return Err(Error::Invalid);
            }
            archive::read(from, key, Some(&dest), json)
        }
        _ => Err(Error::Invalid),
    }
}

pub fn export(selected: Option<&Path>, args: Export, json: bool) -> Result<Output> {
    create(selected, args, None, json)
}

fn create(
    selected: Option<&Path>,
    args: Export,
    key_file: Option<PathBuf>,
    json: bool,
) -> Result<Output> {
    let mut v = local(selected)?;
    let dest = Destination::new(&args.to)?;
    let key = key_file.as_deref().map(Destination::new).transpose()?;
    if let Some(k) = &key {
        ledger::ensure_separate(&dest.path, &k.path)?;
    }
    let mut include = args.include;
    // 履歴バックアップは通常削除前の保持中のバージョンを含む。
    // 平文のエクスポートでは --deleted を独立に選んでもらう。
    if key.is_some() && include.history {
        include.deleted = true;
    }
    let _root =
        fs::PinnedDir::checked(&v.root, &v.state.root_id).map_err(|_| Error::InvalidRoot)?;
    let mut plan = Plan::local(&v, include)?;
    let originals = working::inspect(&v, &mut plan)?;
    let (action, command) = if key.is_some() {
        ("backup-create", "backup")
    } else {
        ("export", "vault")
    };
    let binding = digest(&serde_json::to_vec(&(
        &plan,
        &dest,
        &key,
        &v.state.settings,
        originals,
    ))?);
    if args.preview {
        v.reserve_ticket()?;
        let ticket = v.preview(action, &binding)?;
        return report(command, &plan, Some((&ticket, &dest, &key)), json);
    }
    v.confirm(
        action,
        &binding,
        args.confirm.as_deref().ok_or(Error::Confirm)?,
    )?;
    if let Some(k) = key {
        archive::create(&v, &dest, &plan, &k)?;
    } else {
        output_local(&v, &dest, &plan)?;
    }
    report(command, &plan, None, json)
}

fn body(v: &Vault, item: &Item) -> Result<Zeroizing<Vec<u8>>> {
    let bytes = Zeroizing::new(v.bytes(v.visible_header(&item.id)?)?);
    item.check(&bytes)?;
    Ok(bytes)
}

fn output_local(v: &Vault, dest: &Destination, plan: &Plan) -> Result<()> {
    dest.write_tree(|dir| {
        for item in &plan.items {
            dir.write(&item.output, &body(v, item)?)?;
        }
        write_index(dir, plan)
    })
}

fn write_index(dir: &mut Plaintext<'_>, plan: &Plan) -> Result<()> {
    if plan.include.history || plan.include.deleted || plan.items.iter().any(|i| i.path != i.output)
    {
        dir.write(".history/index.json", &serde_json::to_vec_pretty(plan)?)?;
    }
    Ok(())
}

type Preview<'a> = (&'a str, &'a Destination, &'a Option<Destination>);

fn report(command: &str, plan: &Plan, preview: Option<Preview<'_>>, json: bool) -> Result<Output> {
    use std::fmt::Write;
    let failed_restore = command == "restore" && plan.omissions.contains_key("backup_unreadable");
    let mut data = json!({
        "items":plan.items,"bytes":plan.bytes(),"omissions":plan.omissions,
        "include":plan.include,
        "complete":plan.omissions.is_empty(),"preview":preview.is_some(),"sync_started":false,
        "restored": if command == "restore" {Some(!failed_restore)} else {None},
    });
    let mut message = String::new();
    if command != "backup" {
        data["incomplete_marker"] = json!(super::destination::NOTICE);
    }
    writeln!(
        message,
        "履歴 {}　削除したファイルの記録 {}",
        if plan.include.history {
            "あり"
        } else {
            "なし"
        },
        if plan.include.deleted {
            "含む"
        } else {
            "含めない"
        }
    )
    .unwrap();
    message.push_str(match command {
        "backup" => "暗号化バックアップの記録を確認します。\n",
        "vault" => "このPCで記録済みのバージョンが対象です。未記録の変更は含みません。\n",
        _ => "復元元にない未送信の編集は戻せません。\n",
    });
    if let Some((ticket, dest, key)) = preview {
        let path = dest.path.to_str().ok_or(Error::Invalid)?;
        data["confirmation_id"] = json!(ticket);
        data["to"] = json!(path);
        writeln!(message, "出力予定  {}", safe(path)).unwrap();
        if let Some(key) = key {
            let file = key.path.to_str().ok_or(Error::Invalid)?;
            data["key_file"] = json!(file);
            writeln!(message, "復元キーの保存先  {}", safe(file)).unwrap();
            message.push_str("作成後はバックアップと復元キーを指定して kakikake backup verify を実行してください。\n");
            data["verify_with_key_file"] = json!(true);
        } else {
            message.push_str("暗号化されていないファイルを出力します。\n");
            message.push_str(super::destination::GUIDANCE);
        }
        writeln!(message, "確認ID  {ticket}").unwrap();
    }
    writeln!(
        message,
        "対象バージョン数 {}  データサイズ {} バイト  同期は開始しません",
        plan.items.len(),
        plan.bytes()
    )
    .unwrap();
    for i in &plan.items {
        writeln!(
            message,
            "{}  {}  {}",
            safe(&i.recorded_at),
            safe(&i.output),
            i.id
        )
        .unwrap();
    }
    for (reason, count) in &plan.omissions {
        writeln!(message, "確認が必要  {}  {count}件", safe(reason)).unwrap();
    }
    if working::needs_scan(plan) {
        let step = "未記録の変更があるか、作業ファイルを読み取れませんでした。出力には記録済みのバージョンだけが含まれます。元のPCで保存を終え、ファイルを読める状態にしてから scan と status を実行し、--preview で再確認してください。";
        data["next_step"] = json!(step);
        writeln!(message, "{step}").unwrap();
    }
    let partial = preview.is_none() && !plan.omissions.is_empty();
    if partial {
        data["error"] = json!({"code":"partial_result","message":"欠落または競合があります。出力と対象外の理由を確認してください。"});
    }
    if failed_restore {
        message.push_str("バックアップの欠損があるため出力先は作成していません。\n");
    }
    let mut out = success(command, json, data, message);
    if partial {
        out.code = 8;
    }
    Ok(out)
}
