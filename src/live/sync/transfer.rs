//! 通信をファイルの排他やSQLiteトランザクションの外に置く。
use super::super::{
    Error, Result,
    ledger::Vault,
    model::*,
    scan,
    storage::{Backend, Fault, Head, Objects, Reservation},
};
use super::catalog::{self, Catalog, Object};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

const BATCH: usize = 32 * 1024 * 1024;
fn end_batch<T>(items: &[T], size: impl Fn(&T) -> usize) -> usize {
    let mut n = 0;
    items
        .iter()
        .take(256)
        .take_while(|x| {
            n += size(x) + 32;
            n <= BATCH
        })
        .count()
}
pub fn receive(root: &Path, backend: &mut Backend, c: &Catalog, expected: &Head) -> Result<usize> {
    let (todo, generation) = {
        let v = Vault::open(root)?;
        (c.downloads(&v.state), v.state.settings.generation)
    };
    if todo.is_empty() {
        return Ok(0);
    }
    let mut i = 0;
    let mut bodies = 0;
    while i < todo.len() {
        let n = end_batch(&todo[i..], |o| o.h.size);
        if n == 0 {
            return Err(Error::Limit);
        }
        let batch = &todo[i..i + n];
        let objects: Objects = batch
            .iter()
            .filter(|o| !c.pruned.contains(&o.h.id))
            .map(|o| (o.name.clone(), o.oid.clone()))
            .collect();
        bodies += objects.len();
        let received = match backend {
            _ if objects.is_empty() => BTreeMap::new(),
            Backend::Git(g) => g.read_many(&objects)?,
            Backend::Gcs(_) => objects
                .into_iter()
                .map(|(name, oid)| Ok((name.clone(), backend.read(&name, &oid)?)))
                .collect::<Result<BTreeMap<_, _>>>()?,
        };
        // 受信中に削除・一覧変更があった場合は、公開や反映をせずに新しい一覧からやり直す。
        let latest = backend.head()?.ok_or(Error::Corrupt)?;
        if latest.revision != expected.revision {
            return Err(Error::Raced);
        }
        if latest.data != expected.data {
            return Err(Error::Corrupt);
        }
        backend.verify(&latest.revision, c.parent.as_deref(), &c.objects())?;
        let mut v = Vault::open(root)?;
        if v.state.vault != c.vault || v.state.sync.revision.as_ref() != Some(&expected.revision) {
            return Err(Error::Raced);
        }
        accept_batch(&mut v, batch, generation, received)?;
        i += n;
    }
    Ok(bodies)
}

fn accept_batch(
    v: &mut Vault,
    batch: &[&Object],
    generation: u64,
    mut received: BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    // 範囲の変更は sync.lock と排他。復号直前にも、親の揃った対象内のバージョンだけに絞る。
    let s = &v.state;
    if s.settings.generation != generation || s.settings.paused {
        return Err(Error::Raced);
    }
    let mut parents = BTreeSet::new();
    let mut data = Vec::with_capacity(batch.len());
    for obj in batch {
        let h = &obj.h;
        if !s.in_scope(&h.path)
            || s.sync.retired.contains(&h.file)
            || s.sync.awaiting.get(&h.id) != Some(h)
            || h.parents
                .keys()
                .any(|p| !s.index.contains_key(p) && !parents.contains(p))
        {
            return Err(Error::Raced);
        }
        if s.sync.pruned.contains(&h.id) {
            parents.insert(&h.id);
            data.push((h, None, obj.sent, None));
            continue;
        }
        let sealed = received.remove(&obj.name).ok_or(Error::Corrupt)?;
        let ctx = catalog::context(&s.vault, h, &obj.name);
        let b = Zeroizing::new(v.shared.open(&ctx, &sealed)?);
        if !h.matches(&b) {
            return Err(Error::Corrupt);
        }
        let detection = scan::detect(&h.path, &b);
        parents.insert(&h.id);
        data.push((h, Some(b), obj.sent, detection));
    }

    // 保存だけ完了した場合も awaiting のまま。再開時は既存の暗号文を上書きせず、
    // 同じ一覧から再取得した原文と読み戻し結果を照合してから受信を確定する。
    let mut blocks = Vec::new();
    for (h, b, _, _) in &data {
        if let Some(b) = b
            && !v.has_body(&h.id)?
        {
            blocks.push((h.id.as_str(), b.as_slice()));
        }
    }
    if !blocks.is_empty() {
        v.commit(&blocks)?;
    }
    for (h, b, _, _) in &data {
        if let Some(b) = b
            && Zeroizing::new(v.bytes(h)?).as_slice() != b.as_slice()
        {
            return Err(Error::Corrupt);
        }
    }
    for (h, body, sent, detection) in data {
        v.state.push(Entry {
            h: h.clone(),
            private: false,
            detection,
            sent: Some(sent),
            received: body.map(|_| now()),
        })?;
        v.state.sync.awaiting.remove(&h.id);
    }
    v.save()
}

pub fn eligible(s: &State, e: &Entry) -> bool {
    e.sent.is_none()
        && !e.private
        && s.visible(e)
        && s.in_scope(&e.h.path)
        && !s.sync.stopping.contains(&e.h.file)
        && s.holds
            .get(&e.h.file)
            .is_none_or(|why| why != "identity_conflict")
        && !s.pending(&e.h.file)
        && !s.candidates.contains_key(&e.h.file)
        && !s.waiting(&e.h.file)
}

pub fn collect_receipts(v: &Vault, c: &mut Catalog) -> Result<bool> {
    let s = &v.state;
    let mut changed = false;
    for e in s
        .versions
        .iter()
        .filter(|e| e.sent.is_some() && s.visible(e) && s.in_scope(&e.h.path))
    {
        if let Some(at) = e.received
            && !c
                .receipts
                .get(&e.h.id)
                .is_some_and(|ack| ack.contains_key(&s.device))
        {
            // 読み戻しから通知の間に中断した場合も、通知してよい原文を確認し直す。
            let bytes = Zeroizing::new(v.bytes(&e.h)?);
            if scan::detect(&e.h.path, &bytes).is_some() {
                return Err(Error::Withheld);
            }
            c.receipts
                .entry(e.h.id.clone())
                .or_default()
                .insert(s.device.clone(), at);
            changed = true;
        }
    }
    Ok(changed)
}

pub fn send(
    root: &Path,
    backend: &mut Backend,
    c: &mut Catalog,
    expected: Option<&Head>,
) -> Result<usize> {
    let send = {
        let mut v = Vault::open(root)?;
        let todo = v
            .state
            .versions
            .iter()
            .filter(|e| eligible(&v.state, e))
            .map(|e| e.h.clone())
            .collect::<Vec<_>>();
        v.reserve_shared(todo.len() as u64 + 1)?;
        todo
    };
    let mut public: BTreeSet<_> = c.entries.iter().map(|o| o.h.id.clone()).collect();
    let mut i = 0;
    while i < send.len() {
        let n = end_batch(&send[i..], |h| h.size);
        if n == 0 {
            return Err(Error::Limit);
        }
        let batch = &send[i..i + n];
        let mut planned = vec![];
        let mut sealed = vec![];
        {
            let mut v = Vault::open(root)?;
            let mut reserve = false;
            for h in batch {
                let original = v.state.entry(&h.id).ok_or(Error::Corrupt)?;
                if !eligible(&v.state, original) {
                    return Err(Error::Raced);
                }
                let bytes = v.bytes(h)?;
                if scan::detect(&h.path, &bytes).is_some() {
                    return Err(Error::Withheld);
                }
                let public_header = catalog::projected(&v.state, h, &public)?;
                let name = if matches!(backend, Backend::Gcs(_)) {
                    if let Some(r) = v.state.sync.reservations.get(&h.id) {
                        r.name.clone()
                    } else {
                        let name = catalog::object_name()?;
                        v.state.sync.reservations.insert(
                            h.id.clone(),
                            Reservation {
                                name: name.clone(),
                                generation: None,
                                written: None,
                            },
                        );
                        reserve = true;
                        name
                    }
                } else {
                    catalog::object_name()?
                };
                let data = v
                    .shared
                    .seal(&catalog::context(&c.vault, h, &name), &bytes)?;
                public.insert(h.id.clone());
                sealed.push((name, data));
                planned.push(public_header);
            }
            if reserve {
                v.save()?;
            }
        }
        let ids = match backend {
            Backend::Git(g) => g.put_many(&sealed)?,
            Backend::Gcs(_) => {
                let mut out = Objects::new();
                for (h, (name, data)) in planned.iter().zip(&sealed) {
                    let generation = upload(root, backend, h, name, data, expected)?;
                    out.insert(name.clone(), generation);
                }
                out
            }
        };
        for (h, (name, _)) in planned.into_iter().zip(sealed) {
            let oid = ids.get(&name).ok_or(Error::Corrupt)?.clone();
            c.entries.push(Object {
                h,
                name,
                oid,
                sent: now(),
            });
        }
        i += n;
    }
    Ok(i)
}

fn upload(
    root: &Path,
    backend: &mut Backend,
    h: &Header,
    name: &str,
    data: &[u8],
    expected: Option<&Head>,
) -> Result<String> {
    let Backend::Gcs(g) = backend else {
        return Err(Error::Corrupt);
    };
    let res = Vault::open(root)?
        .state
        .sync
        .reservations
        .get(&h.id)
        .ok_or(Error::Corrupt)?
        .clone();
    let reserved = match g.latest(name)? {
        None if res.generation.is_some() || res.written.is_some() => return Err(Error::Corrupt),
        None => g.put(name, None, &[])?,
        Some(e) if e.data.is_empty() => {
            if res.written.is_some() || res.generation.as_ref().is_some_and(|r| r != &e.revision) {
                return Err(Error::Corrupt);
            }
            e.revision
        }
        Some(e) => {
            if res.written.as_ref().is_some_and(|r| r != &e.revision) {
                return Err(Error::Corrupt);
            }
            let mut v = Vault::open(root)?;
            let ctx = catalog::context(&v.state.vault, h, name);
            if v.shared.open(&ctx, &e.data)? != v.bytes(h)? {
                return Err(Error::Corrupt);
            }
            v.state
                .sync
                .reservations
                .get_mut(&h.id)
                .ok_or(Error::Corrupt)?
                .written = Some(e.revision.clone());
            v.save()?;
            return Ok(e.revision);
        }
    };
    {
        let mut v = Vault::open(root)?;
        v.state
            .sync
            .reservations
            .get_mut(&h.id)
            .ok_or(Error::Corrupt)?
            .generation = Some(reserved.clone());
        v.save()?;
    }
    let latest = g.head()?;
    if latest.as_ref().map(|x| &x.revision) != expected.map(|x| &x.revision) {
        return Err(Error::Raced);
    }
    let generation = g.put(name, Some(&reserved), data)?;
    if g.read(name, &generation)? != data {
        return Err(Error::Corrupt);
    }
    let mut v = Vault::open(root)?;
    v.state
        .sync
        .reservations
        .get_mut(&h.id)
        .ok_or(Error::Corrupt)?
        .written = Some(generation.clone());
    v.save()?;
    Ok(generation)
}

// 一覧の条件付き更新で古い公開要求を失効させてから、未公開の予約だけを世代指定で取り消す。
pub fn cancel_unused(root: &Path, backend: &mut Backend, c: &Catalog) -> Result<()> {
    let Backend::Gcs(g) = backend else {
        return Ok(());
    };
    let to_cancel = Vault::open(root)?.state.sync.reservations;
    for (id, r) in to_cancel {
        if c.entries.iter().any(|o| o.name == r.name) {
            return Err(Error::Corrupt);
        }
        if let Some(live) = g.latest(&r.name)? {
            if r.written.as_ref().is_some_and(|t| t != &live.revision) {
                return Err(Error::Corrupt);
            }
            if !live.data.is_empty() {
                let v = Vault::open(root)?;
                let h = &v.state.entry(&id).ok_or(Error::Corrupt)?.h;
                let bytes = v
                    .shared
                    .open(&catalog::context(&v.state.vault, h, &r.name), &live.data)?;
                if !h.matches(&bytes) {
                    return Err(Error::Corrupt);
                }
            }
            match g.delete(&r.name, &live.revision) {
                Ok(()) | Err(Fault::Missing) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let mut v = Vault::open(root)?;
        v.state.sync.reservations.remove(&id);
        v.save()?;
    }
    Ok(())
}
