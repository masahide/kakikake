//! 同期先の読み取り専用復元。登録・受信確認・配布を行わず、一覧が変われば止める。
use super::super::{
    storage::Remote,
    sync::catalog::{self, Catalog},
};
use super::*;
use std::{collections::BTreeMap, time::Duration};

pub(super) fn local_git(git: &Path, key_file: &Path, dest: &Destination) -> Result<Remote> {
    // この試作ではローカルの bare Git のみ。リモート URL や共有ドライブを解決しない。
    if !git.is_absolute() {
        return Err(Error::Invalid);
    }
    let git = fs::root(git)?;
    ledger::ensure_separate(&dest.path, &git)?;
    ledger::ensure_separate(&ledger::home()?, &git)?;
    ledger::ensure_separate(&git, key_file)?;
    Ok(Remote::Git(git.to_str().ok_or(Error::Invalid)?.into()))
}

pub(super) fn recover(
    remote: Remote,
    key_file: &Path,
    dest: &Destination,
    include: Include,
    json: bool,
) -> Result<Output> {
    // 復元経路のGCSはループバックの試験用エミュレーターだけを受け付ける。
    if matches!(remote, Remote::Gcs { emulator: None, .. }) {
        return Err(Error::Invalid);
    }
    remote.validate()?;
    let home = ledger::home()?;
    ledger::ensure_separate(&dest.path, key_file)?;
    ledger::ensure_separate(&home, key_file)?;
    let (vault, key) = Key::import(key_file)?;
    ledger::private_tree(&home)?;
    let cache = home.join("restore").join(&vault);
    ledger::private_tree(&cache)?;
    let _lease = ledger::lease(&cache, "read.lock", Duration::from_secs(2))?;
    let mut backend = remote.open(&cache)?;
    let head = backend.head()?.ok_or(Error::NotFound)?;
    let cat = Catalog::decode(&vault, &key, &head)?;
    cat.verify(&mut backend, &head, None)?;
    let mut files = BTreeMap::<&str, Vec<&Header>>::new();
    let mut objects = BTreeMap::new();
    for object in &cat.entries {
        files.entry(&object.h.file).or_default().push(&object.h);
        objects.insert(object.h.id.as_str(), object);
    }
    let mut plan = Plan {
        include,
        ..Default::default()
    };
    for versions in files.values() {
        plan.select(versions, &cat.devices, |h| {
            cat.pruned.contains(&h.id).then_some("history_pruned")
        })?;
    }
    plan.separate_collisions();
    dest.write_tree(|out| {
        for item in std::mem::take(&mut plan.items) {
            let object = objects.get(item.id.as_str()).ok_or(Error::Corrupt)?;
            let encrypted = backend.read(&object.name, &object.oid)?;
            let context = catalog::context(&vault, &object.h, &object.name);
            let bytes = Zeroizing::new(key.open(&context, &encrypted)?);
            match item.check(&bytes) {
                Err(Error::Withheld) => {
                    plan.issue("content_withheld");
                    continue;
                }
                other => other?,
            }
            out.write(&item.output, &bytes)?;
            plan.items.push(item);
        }
        write_index(out, &plan)?;
        let latest = backend.head()?.ok_or(Error::Raced)?;
        if latest.revision != head.revision || latest.data != head.data {
            return Err(Error::Raced);
        }
        Ok(())
    })?;
    report("restore", &plan, None, json)
}
