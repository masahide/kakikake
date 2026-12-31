//! 配布停止後の未送信分だけを扱う。原本・配布停止ID・別端末の記録は変更しない。
use super::{
    super::Output,
    Error, Result, crypto,
    destination::{Destination, ensure_complete},
    error::{safe, success},
    fs,
    ledger::{self, Vault},
    model::*,
    resolve::Options,
    scan,
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// 直近の実体と内容が同じときだけ重複を避ける。いったん別の内容を
/// 保存してから旧稿に戻した場合は、新たな編集として隔離する。
pub(super) fn recorded(s: &State, file: &str, identity: &str, hash: &str) -> bool {
    if let Some(candidate) = s
        .candidates
        .get(file)
        .into_iter()
        .flatten()
        .rev()
        .find(|item| fs::file_number(&item.identity) == fs::file_number(identity))
    {
        return candidate.identity == identity && candidate.digest == hash;
    }
    s.bindings
        .get(file)
        .filter(|binding| !binding.absent && binding.identity == identity)
        .and_then(|b| b.bases.first())
        .and_then(|id| s.entry(id))
        .is_some_and(|e| e.h.change != Change::Deleted && e.h.digest == hash)
}

#[derive(Serialize, Default)]
struct Originals {
    snapshots: BTreeMap<String, (String, String)>,
    #[serde(skip)]
    guards: Vec<fs::Guard>,
}

// プレビューと確定で改名・消失も照合する。既存の原本の変更と置換は
// 対象本文の処理が確定するまで読み取りハンドルで防ぐ。
fn originals(v: &Vault, file: &str) -> Result<Originals> {
    let s = &v.state;
    if s.holds.get(file).is_some_and(|h| h == "identity_conflict") {
        return Err(Error::Conflict);
    }
    let mut paths = BTreeSet::new();
    let mut ids = BTreeSet::new();
    if let Some(b) = s.bindings.get(file) {
        paths.insert(b.path.to_lowercase());
        ids.insert(fs::file_number(&b.identity));
    }
    for c in s.candidates.get(file).into_iter().flatten() {
        paths.insert(c.path.to_lowercase());
        ids.insert(fs::file_number(&c.identity));
    }
    for w in s.pending_writes().filter(|w| w.h.file == file) {
        paths.insert(w.h.path.to_lowercase());
        for id in [&w.identity, &w.observed_identity].into_iter().flatten() {
            ids.insert(fs::file_number(id));
        }
    }
    paths.extend(
        s.sync
            .quarantine_aliases
            .iter()
            .filter(|(_, f)| *f == file)
            .map(|(path, _)| path.clone()),
    );
    let listing = fs::list(&v.root)?;
    if listing.incomplete {
        return Err(Error::Io);
    }
    let mut out = Originals::default();
    for path in listing.paths.into_iter().filter(|p| scan::supported(p)) {
        let mut guard = fs::pin_read(&v.root, &path)?;
        if !paths.contains(&path.to_lowercase()) && !ids.contains(fs::file_number(guard.identity()))
        {
            continue;
        }
        let snapshot = guard.snapshot()?;
        let hash = digest(&snapshot.bytes);
        if !recorded(s, file, &snapshot.identity, &hash) {
            return Err(Error::QuarantineChanged);
        }
        out.snapshots.insert(path, (snapshot.identity, hash));
        out.guards.push(guard);
    }
    v.check_root()?;
    Ok(out)
}

#[derive(Serialize)]
struct Part {
    block: String,
    path: String,
    at: i64,
    kind: &'static str,
    hash: String,
    size: usize,
    name: String,
    held: bool,
}

fn parts(v: &Vault, file: &str) -> Result<Vec<Part>> {
    let s = &v.state;
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    let protections = s.protections(file);
    let mut add = |block: &str, path: &str, at, kind, expected: Option<&str>| -> Result<()> {
        if s.sync.quarantine_resolved.contains(block) || !seen.insert(block.to_owned()) {
            return Ok(());
        }
        if !valid_id(block)
            || !scan::supported(path)
            || fs::relative(path)? != path
            || s.sync.reservations.contains_key(block)
        {
            return Err(Error::InDoubt);
        }
        let data = Zeroizing::new(v.raw(block)?);
        let hash = digest(&data);
        if expected.is_some_and(|h| h != hash) || data.len() > fs::MAX_BYTES {
            return Err(Error::Corrupt);
        }
        let held = scan::detect(path, &data).is_some()
            || protections
                .get(&hash)
                .is_some_and(|p| p.detection.is_some());
        let ext = path.rsplit_once('.').ok_or(Error::Corrupt)?.1;
        let name = format!("{:04}-{kind}.{ext}", items.len() + 1);
        items.push(Part {
            block: block.into(),
            path: path.into(),
            at,
            kind,
            hash,
            size: data.len(),
            name,
            held,
        });
        Ok(())
    };
    for e in s
        .versions
        .iter()
        .filter(|e| e.h.file == file && e.sent.is_none() && e.received.is_none())
    {
        let h = &e.h;
        add(
            &h.id,
            &h.path,
            h.at,
            if h.change == Change::Deleted {
                "deletion"
            } else {
                "edit"
            },
            Some(&h.digest),
        )?;
    }
    for c in s.candidates.get(file).into_iter().flatten() {
        add(&c.id, &c.path, c.at, "candidate", Some(&c.digest))?;
    }
    for w in s.pending_writes().filter(|w| w.h.file == file) {
        if !w.incoming {
            add(&w.h.id, &w.h.path, w.h.at, "planned", Some(&w.h.digest))?;
        }
        if let Some(key) = &w.observed {
            add(key, &w.h.path, w.h.at, "observed", None)?;
        }
    }
    if items.is_empty() {
        return Err(Error::InDoubt);
    }
    Ok(items)
}

fn rescue(v: &Vault, items: &[Part], dest: &Destination) -> Result<()> {
    dest.write_tree(|dir| {
        for item in items.iter().filter(|i| !i.held) {
            let data = Zeroizing::new(v.raw(&item.block)?);
            if digest(&data) != item.hash || scan::detect(&item.path, &data).is_some() {
                return Err(Error::Corrupt);
            }
            dir.write(&item.name, &data)?;
        }
        Ok(())
    })
}

// 確認先を検査した後も、本文を除去するトランザクションが終わるまで全件を排他保持する。
fn verified(v: &Vault, dir: &Path, items: &[Part]) -> Result<Vec<fs::Guard>> {
    ensure_complete(dir)?;
    items
        .iter()
        .map(|i| {
            let mut file = fs::pin_read(dir, &i.name).map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Error::Stale
                } else {
                    e.into()
                }
            })?;
            let data = Zeroizing::new(v.raw(&i.block)?);
            if i.held || file.snapshot()?.bytes != *data || digest(&data) != i.hash {
                return Err(Error::Stale);
            }
            Ok(file)
        })
        .collect()
}

fn description(items: &[Part], action: &str, location: Option<&Path>, file: &str) -> String {
    use std::fmt::Write;
    let mut msg = format!("隔離ID  {file}  このPCの未送信分 {}件\n", items.len());
    for (index, item) in items.iter().enumerate() {
        let what = if item.held {
            "非表示・救出対象外"
        } else {
            &item.name
        };
        writeln!(
            msg,
            "{}  {}  {}  {} バイト",
            index + 1,
            stamp(item.at),
            what,
            item.size
        )
        .unwrap();
    }
    if let Some(path) = location {
        writeln!(msg, "救出先  {}", safe(&path.to_string_lossy())).unwrap();
    }
    msg.push_str(match action {
        "discard" => "この隔離IDの未送信の記録本文をすべて破棄します。非表示分も含みます。\n",
        "release" => "救出済みの全件を照合し、この隔離IDの未送信の記録本文を取り除きます。\n",
        "rescue" => "表示できる分を暗号化せず新規出力します。隔離は継続します。\n",
        _ => "判断を保留します。--rescue <新規フォルダ> で救出し、内容を確認後に --release <救出先> で解除できます。--discard で破棄できます。\n"
    });
    msg.push_str("作業ファイルは変更せず、配布停止も維持します。後で保存した変更は scan で再び隔離します。完全削除は未完了です。\n");
    msg
}

pub fn run(v: &mut Vault, args: Options, as_json: bool) -> Result<Output> {
    let file = &args.file;
    if !valid_id(file) || !v.state.quarantined(file) {
        return Err(Error::NotFound);
    }
    let items = parts(v, file)?;
    let held = items.iter().filter(|i| i.held).count();
    let destination = args.rescue.as_deref().map(Destination::new).transpose()?;
    let release: Option<(PathBuf, String)> = if let Some(ref path) = args.release {
        if !path.is_absolute() {
            return Err(Error::Invalid);
        }
        let dir = fs::root(path)?;
        ledger::validate_output(&dir)?;
        crypto::check_private_dir(&dir)?;
        let identity = fs::root_identity(&dir)?;
        Some((dir, identity))
    } else {
        None
    };
    let action = if destination.is_some() {
        "rescue"
    } else if release.is_some() {
        "release"
    } else if args.discard {
        "discard"
    } else {
        "defer"
    };
    let location = destination
        .as_ref()
        .map(|d| d.path.as_path())
        .or_else(|| release.as_ref().map(|x| x.0.as_path()));
    let mut message = description(&items, action, location, file);
    let mut data = json!({"quarantine_id":file, "device":v.state.device_name(),"action":action,
        "items":items.iter().map(|i|json!({"at":stamp(i.at),"size":i.size,"kind":i.kind,
            "output":(!i.held).then_some(&i.name),"withheld":i.held})).collect::<Vec<_>>(),
        "withheld":held,"destination":location,"original_unchanged":true,"resolved":false,
        "distribution_stopped":true,"erased":false,"preview":args.preview});
    if args.discard || release.is_some() {
        message.push_str("確定後は以前のバージョンで履歴データベースを開けなくなります。\n");
        data["requires_updated_reader"] = json!(true);
        data["management_format_after"] = json!(2);
    }
    if destination.is_some() {
        data["incomplete_marker"] = json!(super::destination::NOTICE);
        message.push_str(super::destination::GUIDANCE);
    }
    if action == "defer" {
        if args.confirm.is_some() {
            return Err(Error::Invalid);
        }
        return Ok(success("sync", as_json, data, message));
    }
    if (release.is_some() && held != 0) || (destination.is_some() && held == items.len()) {
        return Err(Error::Withheld);
    }
    let originals = originals(v, file)?;
    let _registry = release
        .as_ref()
        .map(|(dir, _)| ledger::guard_output(dir))
        .transpose()?;
    let binding = digest(&serde_json::to_vec(&(
        file,
        action,
        &items,
        &destination,
        &release,
        &originals,
    ))?);
    if !args.preview {
        v.confirm(
            "quarantine",
            &binding,
            args.confirm.as_deref().ok_or(Error::Confirm)?,
        )?;
    }
    let _files = release
        .as_ref()
        .map(|(dir, _)| verified(v, dir, &items))
        .transpose()?;
    if args.preview {
        v.reserve_ticket()?;
        let ticket = v.preview("quarantine", &binding)?;
        data["confirmation_id"] = json!(ticket);
        message.push_str(&format!("確認ID  {ticket}\n"));
    } else {
        if let Some(dest) = &destination {
            rescue(v, &items, dest)?;
            data["rescued"] = json!(items.len() - held);
            message.push_str("救出した内容を確認してください。隔離は解除していません。\n");
            if held > 0 {
                data["error"] = json!({"code":"partial_result","message":"非表示の記録は救出していません。隔離を維持します。"});
                let mut out = success("sync", as_json, data, message);
                out.code = 8;
                return Ok(out);
            }
        } else {
            // 記録本体だけを処理し、旧パス・実体の識別と再配布防止に必要な履歴データベースは残す。
            v.state
                .sync
                .quarantine_resolved
                .extend(items.iter().map(|i| i.block.clone()));
            v.state.epoch = id()?;
            v.remove_bodies(&items.iter().map(|i| i.block.as_str()).collect::<Vec<_>>())?;
            data["resolved"] = json!(true);
            message.push_str("このPCでの隔離処理を完了しました。\n");
        }
    }
    Ok(success("sync", as_json, data, message))
}
