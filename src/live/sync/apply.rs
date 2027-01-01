use super::super::{ignore, model::*, scan};
use super::{Error, Result, Stats, Vault};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn run(v: &mut Vault, stats: &mut Stats, only_ignore: bool) -> Result<()> {
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for e in v
        .state
        .versions
        .iter()
        .filter(|e| !v.state.sync.retired.contains(&e.h.file))
    {
        let ids = groups.entry(e.h.file.clone()).or_default();
        for parent in e.h.parents.keys() {
            ids.remove(parent);
        }
        ids.insert(e.h.id.clone());
    }
    // 空の端末でも、同じ場所を要求する別IDをまとめて保留する。
    // BTreeMap のID順で原本を選んでしまう前に全ファイルの先端を比較する。
    let mut destinations = BTreeMap::<String, BTreeSet<String>>::new();
    for (file, heads) in &groups {
        for head in heads {
            let e = v.state.entry(head).ok_or(Error::Corrupt)?;
            if e.h.change != Change::Deleted && v.state.in_scope(&e.h.path) {
                destinations
                    .entry(e.h.path.to_lowercase())
                    .or_default()
                    .insert(file.clone());
            }
        }
    }
    let collisions = destinations
        .into_values()
        .filter(|ids| ids.len() > 1)
        .flatten()
        .collect::<BTreeSet<_>>();
    for (file, heads) in groups {
        let heads = heads.into_iter().collect::<Vec<_>>();
        if only_ignore
            && !heads
                .iter()
                .all(|id| v.state.entry(id).is_some_and(|e| e.h.path == ignore::FILE))
        {
            continue;
        }
        if v.state.pending(&file)
            || v.state.candidates.contains_key(&file)
            || v.state.waiting(&file)
            || v.state.sync.stopping.contains(&file)
            || v.state
                .holds
                .get(&file)
                .is_some_and(|why| why == "identity_conflict")
        {
            continue;
        }
        // 参加前に削除が確定した履歴には、照合・削除する作業ファイルがない。
        // 別ファイルが同じ場所にあっても、その原本には一切触れない。
        if !v.state.bindings.contains_key(&file)
            && heads.iter().all(|id| {
                v.state
                    .entry(id)
                    .is_some_and(|e| e.h.change == Change::Deleted)
            })
        {
            v.state.holds.remove(&file);
            continue;
        }
        let rep = match v.representative(&heads) {
            Ok(r) => r,
            Err(Error::Withheld) => continue,
            Err(Error::Conflict) => {
                v.state.holds.insert(file, "conflict".into());
                stats.conflicts += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let h = v.visible_header(&rep)?.clone();
        if !v.state.in_scope(&h.path) {
            continue;
        }
        if collisions.contains(&file) {
            v.state.holds.insert(file, "path_occupied".into());
            stats.conflicts += 1;
            continue;
        }
        let bound = v.state.bindings.get(&file).cloned();
        if bound.as_ref().is_some_and(|b| b.bases == heads) {
            v.state.holds.remove(&file);
            continue;
        }
        if h.change == Change::Deleted || v.state.missing.contains(&file) {
            v.state.holds.insert(file, "deletion_pending".into());
            continue;
        }
        if v.state
            .binding_by_path(&h.path)
            .is_some_and(|(key, _)| key != file)
        {
            v.state.holds.insert(file, "path_occupied".into());
            stats.conflicts += 1;
            continue;
        }
        let data = v.bytes(&h)?;
        if ignore::Rules::validate_file(&h.path, &data).is_err() {
            v.state.holds.insert(file, "unverifiable".into());
            stats.incomplete = true;
            continue;
        }
        if scan::detect(&h.path, &data).is_some() {
            return Err(Error::Withheld);
        }
        if let Some(b) = &bound {
            if b.path != h.path {
                v.state.holds.insert(file, "remote_move".into());
                continue;
            }
            // 通信中に保存された原文は先に読み直す。追記先と同じ最後の全バイトを要求する。
            match v.check_binding(b) {
                Ok(before) if before == data => {
                    v.state.bindings.get_mut(&file).ok_or(Error::Corrupt)?.bases = heads;
                    v.state.holds.remove(&file);
                    continue;
                }
                Ok(_) => {}
                Err(Error::Stale | Error::Withheld) => {
                    v.state.holds.insert(file, "local_edit".into());
                    continue;
                }
                Err(_) => {
                    v.state.holds.insert(file, "unverifiable".into());
                    stats.incomplete = true;
                    continue;
                }
            }
        }
        let request = format!("receive:{}", id()?);
        let plan = Write {
            private: !v.state.in_scope(&h.path),
            generation: v.state.settings.generation,
            observed_identity: None,
            step: Step::Prepared,
            request: request.clone(),
            fingerprint: h.id.clone(),
            h,
            before: bound,
            expected_heads: heads,
            incoming: true,
            identity: None,
            observed: None,
        };
        v.prepare(plan, None)?;
        match v.perform(&request) {
            Ok(()) => stats.applied += 1,
            Err(Error::Exists) => {
                v.state.holds.insert(file, "path_occupied".into());
                stats.conflicts += 1;
            }
            Err(Error::Stale) => {
                v.state.holds.insert(file, "local_edit".into());
            }
            Err(Error::Io) => {
                v.state.holds.insert(file, "unverifiable".into());
                stats.incomplete = true;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
