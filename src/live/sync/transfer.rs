//! 通信をファイルの排他やSQLiteトランザクションの外に置く。
use super::super::{
    Error, Result,
    ledger::Vault,
    model::*,
    scan,
    storage::{Backend, Head, Objects},
};
use super::{
    catalog::{self, Catalog, Version},
    pack::{self, Group, Pack},
};
mod rewrite;
mod upload;
pub use rewrite::rewrite;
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
struct Download<'a> {
    group: Group<'a>,
    wanted: Vec<&'a Version>,
}

impl<'a> Download<'a> {
    fn object(&self) -> Option<&'a Pack> {
        self.group
            .object
            .filter(|_| self.wanted.iter().any(|v| v.body.is_some()))
    }
}

pub fn receive(
    root: &Path,
    backend: &mut Backend,
    c: &Catalog,
    expected: &Head,
    files: Option<&BTreeSet<&str>>,
    received_count: &mut usize,
) -> Result<()> {
    let (wanted, generation) = {
        let v = Vault::open(root)?;
        let ids = c
            .downloads(&v.state)
            .into_iter()
            .filter(|o| files.is_none_or(|files| files.contains(o.h.file.as_str())))
            .map(|o| o.h.id.as_str())
            .collect::<BTreeSet<_>>();
        (ids, v.state.settings.generation)
    };
    if wanted.is_empty() {
        return Ok(());
    }
    let todo = c
        .groups()?
        .into_iter()
        .filter_map(|group| {
            let wanted = group
                .versions
                .iter()
                .filter(|o| wanted.contains(o.h.id.as_str()))
                .collect::<Vec<_>>();
            (!wanted.is_empty()).then_some(Download { group, wanted })
        })
        .collect::<Vec<_>>();
    let mut i = 0;
    while i < todo.len() {
        let mut count = 0;
        let mut bytes = 0;
        let n = todo[i..]
            .iter()
            .take_while(|d| {
                count += d.wanted.len();
                if d.object().is_some() {
                    // 除外したバージョンも展開時の上限には含める。
                    bytes += d.group.members().map(|v| v.h.size).sum::<usize>() + 32;
                }
                count <= 256 && bytes <= BATCH
            })
            .count();
        if n == 0 {
            return Err(Error::Limit);
        }
        let batch = &todo[i..i + n];
        let objects: Objects = batch
            .iter()
            .filter_map(Download::object)
            .map(|o| (o.name.to_owned(), o.oid.to_owned()))
            .collect();
        let received = match backend {
            _ if objects.is_empty() => BTreeMap::new(),
            Backend::Git(g) => g.read_many(&objects)?,
            Backend::Gcs(_) => {
                // 一覧の展開後サイズにかかわらず、認証前の暗号文合計も Git と同様に制限。
                let mut total = 0;
                let mut blobs = BTreeMap::new();
                for (name, oid) in objects {
                    let data = backend.read(&name, &oid)?;
                    total += data.len();
                    if total > 2 * BATCH {
                        return Err(Error::Corrupt);
                    }
                    blobs.insert(name, data);
                }
                blobs
            }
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
        // 後続バッチで一覧が変わり再試行する場合も、確定済みのバージョンを一度だけ数える。
        *received_count += accept_batch(&mut v, batch, generation, received)?;
        i += n;
    }
    Ok(())
}

fn accept_batch(
    v: &mut Vault,
    batch: &[Download<'_>],
    generation: u64,
    mut received: BTreeMap<String, Vec<u8>>,
) -> Result<usize> {
    // 範囲の変更は sync.lock と排他。復号直前にも、親の揃った対象内のバージョンだけに絞る。
    let s = &v.state;
    if s.settings.generation != generation || s.settings.paused {
        return Err(Error::Raced);
    }
    let mut parents = BTreeSet::new();
    for obj in batch.iter().flat_map(|d| &d.wanted) {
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
        parents.insert(&h.id);
    }
    let mut data = Vec::new();
    let mut bodies = 0;
    for download in batch {
        let plain = download
            .object()
            .map(|obj| {
                let sealed = received.remove(&obj.name).ok_or(Error::Corrupt)?;
                download.group.open(&s.vault, &v.shared, &sealed)
            })
            .transpose()?;
        for obj in &download.wanted {
            let h = &obj.h;
            if s.sync.pruned.contains(&h.id) {
                data.push((h, None, obj.sent, None));
                continue;
            }
            let bytes = obj.slice(plain.as_deref().ok_or(Error::Corrupt)?)?;
            let detection = scan::detect(&h.path, bytes);
            data.push((h, Some(Zeroizing::new(bytes.to_vec())), obj.sent, detection));
            bodies += 1;
        }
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
    v.save()?;
    Ok(bodies)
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

// ステージ後に保留・除外等へ変わったバージョンがあれば、一覧を公開せず再計画する。
pub fn recheck(v: &Vault, c: &Catalog, sent: usize) -> Result<()> {
    if v.state.vault != c.vault || v.state.settings.paused {
        return Err(Error::Raced);
    }
    let (known, new) = c.entries.split_at(c.entries.len() - sent);
    let mut public = known
        .iter()
        .map(|o| o.h.id.clone())
        .collect::<BTreeSet<_>>();
    for o in new {
        let e = v.state.entry(&o.h.id).ok_or(Error::Corrupt)?;
        if !eligible(&v.state, e) || catalog::projected(&v.state, &e.h, &public)? != o.h {
            return Err(Error::Raced);
        }
        let bytes = Zeroizing::new(v.bytes(&e.h)?);
        if scan::detect(&e.h.path, &bytes).is_some() {
            return Err(Error::Withheld);
        }
        public.insert(o.h.id.clone());
    }
    Ok(())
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
        let v = Vault::open(root)?;
        v.state
            .versions
            .iter()
            .filter(|e| eligible(&v.state, e))
            .map(|e| e.h.clone())
            .collect::<Vec<_>>()
    };
    let mut public: BTreeSet<_> = c.entries.iter().map(|o| o.h.id.clone()).collect();
    let mut i = 0;
    while i < send.len() {
        let n = end_batch(&send[i..], |h| h.size);
        if n == 0 {
            return Err(Error::Limit);
        }
        let mut batch = &send[i..i + n];
        let mut planned = Vec::new();
        {
            let v = Vault::open(root)?;
            while !batch.is_empty() {
                let count = pack_len(batch);
                let mut headers = Vec::with_capacity(count);
                let mut plain = Zeroizing::new(Vec::with_capacity(
                    batch[..count].iter().map(|h| h.size).sum(),
                ));
                for h in &batch[..count] {
                    let original = v.state.entry(&h.id).ok_or(Error::Corrupt)?;
                    if !eligible(&v.state, original) || original.h != *h {
                        return Err(Error::Raced);
                    }
                    let bytes = Zeroizing::new(v.bytes(h)?);
                    if scan::detect(&h.path, &bytes).is_some() {
                        return Err(Error::Withheld);
                    }
                    headers.push(catalog::projected(&v.state, h, &public)?);
                    public.insert(h.id.clone());
                    plain.extend_from_slice(&bytes);
                }
                planned.push(upload::Payload { headers, plain });
                batch = &batch[count..];
            }
        }
        let saved = upload::store(root, backend, &c.vault, &planned, expected)?;
        for (payload, saved) in planned.into_iter().zip(saved) {
            let bodies = saved.place(&mut c.packs, &payload.headers);
            let sent = now();
            c.entries.extend(
                payload
                    .headers
                    .into_iter()
                    .zip(bodies)
                    .map(|(h, body)| Version {
                        h,
                        body: Some(body),
                        sent,
                    }),
            );
        }
        i += n;
    }
    Ok(i)
}

fn pack_len(headers: &[Header]) -> usize {
    let mut total = 0;
    headers
        .iter()
        .take(pack::MAX_COUNT)
        .take_while(|h| {
            total += h.size;
            h.size <= pack::MAX_MEMBER && total <= pack::MAX_PLAIN
        })
        .count()
        .max(1)
}

pub use upload::cancel_unused;
