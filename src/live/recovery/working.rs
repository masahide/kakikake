//! 作業原本は照合専用。照合値は確認IDの検証だけに使い、出力計画や索引に残さない。
use super::super::model::{Change, digest};
use super::{Error, Plan, Result, Vault, fs, scan};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const CHANGED: &str = "unrecorded";
const MISSING: &str = "working_copy_missing";
const UNREADABLE: &str = "working_copy_unreadable";

pub(super) fn needs_scan(plan: &Plan) -> bool {
    [CHANGED, MISSING, UNREADABLE, "incomplete_scan"]
        .iter()
        .any(|key| plan.omissions.contains_key(*key))
}

fn targets(v: &Vault) -> Result<fs::Listing> {
    let mut listing = v.state.ignore.list(&v.root)?;
    listing.paths.retain(|path| scan::supported(path));
    Ok(listing)
}

pub(super) fn inspect(v: &Vault, plan: &mut Plan) -> Result<[u8; 32]> {
    let state = &v.state;
    let mut expected = BTreeMap::new();
    for (file, binding) in &state.bindings {
        if !binding.absent && !state.ignore.ignored(&binding.path) {
            expected.insert(binding.path.as_str(), (file, binding));
        }
    }

    let listing = targets(v)?;
    let mut fingerprint = Sha256::new();
    fingerprint.update([u8::from(listing.incomplete)]);
    if listing.incomplete {
        plan.issue(UNREADABLE);
    }
    // fs::list はパス順。件数が同じでも、改名・同名への置換・再保存を区別する。
    for path in &listing.paths {
        let bound = expected.remove(path.as_str());
        let Ok(snapshot) = fs::read(&v.root, path) else {
            fingerprint.update(serde_json::to_vec(&(path, "unreadable"))?);
            plan.issue(UNREADABLE);
            continue;
        };
        let hash = digest(&Zeroizing::new(snapshot.bytes));
        fingerprint.update(serde_json::to_vec(&(path, &snapshot.identity, &hash))?);

        // 実際に反映したバージョンと照合する。受信しただけのバージョンや時刻・サイズからは推定しない。
        let Some((file, binding)) = bound else {
            plan.issue(CHANGED);
            continue;
        };
        if state.suppressed(file) {
            continue;
        }
        if snapshot.identity != binding.identity
            || binding.bases.is_empty()
            || !binding.bases.iter().all(|id| {
                state.entry(id).is_some_and(|e| {
                    e.h.file == *file
                        && e.h.change != Change::Deleted
                        && e.h.path == *path
                        && e.h.digest == hash
                })
            })
        {
            plan.issue(CHANGED);
        }
    }
    // 照合中に増減・改名があれば、どちらの一覧でも確定しない。
    let after = targets(v)?;
    if after.incomplete != listing.incomplete || after.paths != listing.paths {
        return Err(Error::Confirm);
    }
    // 列挙に失敗した場所を消失とは判定しない。通常削除が確定した原本は照合対象外。
    if !listing.incomplete {
        for (file, _) in expected.values() {
            if !state.suppressed(file) {
                plan.issue(MISSING);
            }
        }
    }
    Ok(fingerprint.finalize().into())
}
