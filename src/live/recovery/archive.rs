//! バックアップは毎回独立した保管先IDと専用キーで作る。同期キーや端末用キーは出さない。
use super::super::destination::write_ciphertext;
use super::*;
use std::collections::BTreeSet;

// 最大サイズの原本でも各暗号文がファイル操作の上限を超えない単位で保存する。
const WIDTH: usize = fs::MAX_BYTES / 2;
const INDEX: &str = "index.kk";

pub(super) fn create(
    v: &Vault,
    dest: &Destination,
    plan: &Plan,
    target: &KeyTarget<'_>,
    vault: &str,
) -> Result<Key> {
    let key = Key::generate()?;
    let data = Zeroizing::new(serde_json::to_vec(plan)?);
    if data.len() + 32 > fs::MAX_BYTES || plan.items.len() > (1 << 24) {
        return Err(Error::Limit);
    }
    let index = key.seal(&["backup-index-v1", vault], &data)?;
    dest.write_encrypted(|dir| {
        if let KeyTarget::File(file) = target {
            ledger::validate_output(&file.path)?;
        }
        for item in &plan.items {
            let bytes = body(v, item)?;
            for (n, chunk) in bytes.chunks(WIDTH).enumerate() {
                let name = format!("{}-{n}.kk", item.id);
                let blob = key.seal(&["backup-part-v1", vault, &name], chunk)?;
                write_ciphertext(dir, &name, &blob)?;
            }
        }
        write_ciphertext(dir, INDEX, &index)?;
        let verified = match target {
            KeyTarget::File(file) => {
                key.export(&file.path, vault)?;
                let (saved_id, saved_key) = Key::import(&file.path)?;
                if saved_id != vault {
                    return Err(Error::Corrupt);
                }
                decode(dir, vault, &saved_key, None)?
            }
            KeyTarget::Password(_) => {
                // Document の保存応答が失われても、ファイル名から対応する ID が分かる。
                // 読み取りではこの目印に頼らず、従来と同じ一覧と本文を検証する。
                let marker = key.seal(&["backup-id-v1", vault], &[])?;
                write_ciphertext(dir, &format!("backup-{vault}.kk"), &marker)?;
                decode(dir, vault, &key, None)?
            }
        };
        if serde_json::to_vec(&verified)? != *data {
            return Err(Error::Corrupt);
        }
        Ok(())
    })?;
    Ok(key)
}

fn read_body(dir: &Path, vault: &str, key: &Key, item: &Item) -> Result<Zeroizing<Vec<u8>>> {
    if item.size > fs::MAX_BYTES || !valid_id(&item.id) {
        return Err(Error::Corrupt);
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(item.size));
    for n in 0..item.size.div_ceil(WIDTH) {
        let name = format!("{}-{n}.kk", item.id);
        let raw = fs::read(dir, &name)?.bytes;
        let expected = (item.size - n * WIDTH).min(WIDTH);
        if raw.len() != expected + 32 {
            return Err(Error::Corrupt);
        }
        let chunk = Zeroizing::new(key.open(&["backup-part-v1", vault, &name], &raw)?);
        bytes.extend_from_slice(&chunk);
    }
    item.check(&bytes)?;
    Ok(bytes)
}

fn decode(
    dir: &Path,
    vault: &str,
    key: &Key,
    mut output: Option<&mut Plaintext<'_>>,
) -> Result<Plan> {
    let index = fs::read(dir, INDEX)?.bytes;
    let data = Zeroizing::new(key.open(&["backup-index-v1", vault], &index)?);
    let mut plan: Plan = serde_json::from_slice(&data)?;
    let mut seen = BTreeSet::new();
    for item in std::mem::take(&mut plan.items) {
        if !seen.insert(item.id.clone()) {
            return Err(Error::Corrupt);
        }
        match read_body(dir, vault, key, &item) {
            Ok(bytes) => {
                if let Some(out) = output.as_deref_mut() {
                    out.write(&item.output, &bytes)?;
                }
                plan.items.push(item);
            }
            Err(Error::Withheld) => plan.issue("content_withheld"),
            Err(_) => plan.issue("backup_unreadable"),
        }
    }
    if let Some(out) = output {
        write_index(out, &plan)?;
    }
    Ok(plan)
}

pub(super) fn read(
    from: &Path,
    source: &KeyOptions,
    dest: Option<&Destination>,
    json: bool,
) -> Result<Output> {
    let dir = fs::root(from)?;
    let _pin = fs::PinnedDir::checked(&dir, &fs::root_identity(&dir)?)?;
    source.separate_from(&dir)?;
    if let Some(to) = dest {
        ledger::ensure_separate(&to.path, &dir)?;
        source.separate_from(&to.path)?;
    }
    let (vault, key) = source.load()?;
    let verified = decode(&dir, &vault, &key, None)?;
    if let Some(to) = dest
        && !verified.omissions.contains_key("backup_unreadable")
    {
        to.write_tree(|out| {
            let plan = decode(&dir, &vault, &key, Some(out))?;
            if serde_json::to_vec(&plan)? != serde_json::to_vec(&verified)? {
                return Err(Error::Stale);
            }
            Ok(())
        })?;
    }
    let command = if dest.is_some() { "restore" } else { "backup" };
    let output = report(command, &verified, None, json)?;
    if source.op.is_set() {
        return source.annotate(identify_backup(Ok(output), &vault, json)?, json);
    }
    Ok(output)
}
