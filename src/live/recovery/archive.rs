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
    key_file: &Destination,
) -> Result<()> {
    let vault = id()?;
    let key = Key::generate()?;
    let data = Zeroizing::new(serde_json::to_vec(plan)?);
    if data.len() + 32 > fs::MAX_BYTES || plan.items.len() > (1 << 24) {
        return Err(Error::Limit);
    }
    let index = key.seal(&["backup-index-v1", &vault], &data)?;
    dest.write_encrypted(|dir| {
        ledger::validate_output(&key_file.path)?;
        for item in &plan.items {
            let bytes = body(v, item)?;
            for (n, chunk) in bytes.chunks(WIDTH).enumerate() {
                let name = format!("{}-{n}.kk", item.id);
                let blob = key.seal(&["backup-part-v1", &vault, &name], chunk)?;
                write_ciphertext(dir, &name, &blob)?;
            }
        }
        write_ciphertext(dir, INDEX, &index)?;
        // 書き込みが終わってから復元キーのファイルを作成し、保存したキーでも読めることを確認する。
        key.export(&key_file.path, &vault)?;
        let (saved_id, saved_key) = Key::import(&key_file.path)?;
        if saved_id != vault
            || serde_json::to_vec(&decode(dir, &vault, &saved_key, None)?)? != *data
        {
            return Err(Error::Corrupt);
        }
        Ok(())
    })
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
    key_file: &Path,
    dest: Option<&Destination>,
    json: bool,
) -> Result<Output> {
    let dir = fs::root(from)?;
    let _pin = fs::PinnedDir::checked(&dir, &fs::root_identity(&dir)?)?;
    ledger::ensure_separate(&dir, key_file)?;
    let (vault, key) = Key::import(key_file)?;
    if let Some(to) = dest {
        ledger::ensure_separate(&to.path, &dir)?;
        ledger::ensure_separate(&to.path, key_file)?;
        let verified = decode(&dir, &vault, &key, None)?;
        if verified.omissions.contains_key("backup_unreadable") {
            return report("restore", &verified, None, json);
        }
        to.write_tree(|out| {
            let plan = decode(&dir, &vault, &key, Some(out))?;
            if serde_json::to_vec(&plan)? != serde_json::to_vec(&verified)? {
                return Err(Error::Stale);
            }
            Ok(())
        })?;
        report("restore", &verified, None, json)
    } else {
        report("backup", &decode(&dir, &vault, &key, None)?, None, json)
    }
}
