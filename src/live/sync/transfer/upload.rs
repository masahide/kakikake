//! 一覧に載せる前の保存と読み戻し。再梱包も同じ条件付き保存を使う。
use super::super::super::{
    Error, Result,
    crypto::Key,
    ledger::Vault,
    model::Header,
    storage::{Backend, Fault, Head, Reservation},
};
use super::{
    catalog::{self, Catalog, Part},
    pack,
};
use std::path::Path;
use zeroize::Zeroizing;

pub(super) struct Payload {
    pub headers: Vec<Header>,
    pub plain: Zeroizing<Vec<u8>>,
}

impl Payload {
    fn seal(&self, key: &Key, vault: &str, name: &str, binding: &str) -> Result<Vec<u8>> {
        let ctx = pack::context(vault, name, binding);
        match pack::Codec::for_count(self.headers.len()) {
            pack::Codec::Raw => Ok(key.seal(&ctx, &self.plain)?),
            pack::Codec::Zlib => Ok(key.seal(&ctx, &pack::compress(&self.plain)?)?),
        }
    }
}

pub(super) struct Saved {
    name: String,
    oid: String,
}

impl Saved {
    pub fn place(self, packs: &mut Vec<pack::Pack>, headers: &[Header]) -> Vec<Part> {
        let Saved { name, oid } = self;
        let pack = packs.len();
        packs.push(pack::Pack::new(name, oid, headers));
        let mut offset = 0;
        headers
            .iter()
            .map(|h| {
                let part = Part { pack, offset };
                offset += h.size;
                part
            })
            .collect()
    }
}

pub(super) fn store(
    root: &Path,
    backend: &mut Backend,
    vault: &str,
    planned: &[Payload],
    expected: Option<&Head>,
) -> Result<Vec<Saved>> {
    if let Backend::Git(g) = backend {
        let key = {
            let mut v = Vault::open(root)?;
            if v.state.vault != vault {
                return Err(Error::Raced);
            }
            v.reserve_shared(planned.len() as u64)?;
            v.shared
        };
        let mut sealed = Vec::with_capacity(planned.len());
        for payload in planned {
            let name = catalog::object_name()?;
            let binding = pack::manifest(&payload.headers)?;
            let data = payload.seal(&key, vault, &name, &binding)?;
            sealed.push((name, data));
        }
        // 非圧縮に近いデータでは zlib のヘッダ等で元のバッチより大きくなる。
        let mut ids = super::Objects::new();
        let mut remaining = sealed.as_slice();
        while !remaining.is_empty() {
            let n = super::end_batch(remaining, |(_, data)| data.len());
            if n == 0 {
                return Err(Error::Limit);
            }
            ids.extend(g.put_many(&remaining[..n])?);
            remaining = &remaining[n..];
        }
        return sealed
            .into_iter()
            .map(|(name, _)| {
                let oid = ids.remove(&name).ok_or(Error::Corrupt)?;
                Ok(Saved { name, oid })
            })
            .collect();
    }
    planned
        .iter()
        .map(|payload| upload(root, backend, vault, payload, expected))
        .collect()
}

fn upload(
    root: &Path,
    backend: &mut Backend,
    vault: &str,
    payload: &Payload,
    expected: Option<&Head>,
) -> Result<Saved> {
    let Backend::Gcs(g) = backend else {
        return Err(Error::Corrupt);
    };
    let binding = pack::manifest(&payload.headers)?;
    // 応答を失っても収録したバージョンと親子関係が同じときだけ再利用する。
    // 対象が変わった予約は別に保持し、一覧の更新後に世代を指定して回収する。
    let (res, fresh) = {
        let mut v = Vault::open(root)?;
        if v.state.vault != vault {
            return Err(Error::Raced);
        }
        if let Some(r) = v.state.sync.reservations.get(&binding) {
            if !r.ids.iter().eq(payload.headers.iter().map(|h| &h.id)) {
                return Err(Error::Corrupt);
            }
            (r.clone(), false)
        } else {
            let r = Reservation {
                name: catalog::object_name()?,
                ids: payload.headers.iter().map(|h| h.id.clone()).collect(),
                generation: None,
                written: None,
            };
            v.state.sync.reservations.insert(binding.clone(), r.clone());
            v.save()?;
            (r, true)
        }
    };
    let name = res.name;
    let current = if fresh { None } else { g.latest(&name)? };
    let oid = match current {
        Some(e) if !e.data.is_empty() => {
            if res.written.as_ref().is_some_and(|r| r != &e.revision) {
                return Err(Error::Corrupt);
            }
            let v = Vault::open(root)?;
            let ctx = pack::context(vault, &name, &binding);
            let encoded = Zeroizing::new(v.shared.open(&ctx, &e.data)?);
            let plain = pack::Codec::for_count(payload.headers.len())
                .decode(encoded, payload.plain.len())?;
            if plain != payload.plain {
                return Err(Error::Corrupt);
            }
            e.revision
        }
        _ if res.written.is_some() => return Err(Error::Corrupt),
        empty => {
            let reserved = match empty {
                None if res.generation.is_some() => return Err(Error::Corrupt),
                None => g.put(&name, None, &[])?,
                Some(e) if res.generation.as_ref().is_none_or(|r| r == &e.revision) => e.revision,
                _ => return Err(Error::Corrupt),
            };
            let latest = g.head()?;
            if latest.as_ref().map(|x| &x.revision) != expected.map(|x| &x.revision) {
                return Err(Error::Raced);
            }
            let key = {
                let mut v = Vault::open(root)?;
                v.state
                    .sync
                    .reservations
                    .get_mut(&binding)
                    .ok_or(Error::Corrupt)?
                    .generation = Some(reserved.clone());
                v.reserve_shared(1)?;
                v.shared
            };
            let data = payload.seal(&key, vault, &name, &binding)?;
            let oid = g.put(&name, Some(&reserved), &data)?;
            if g.read(&name, &oid)? != data {
                return Err(Error::Corrupt);
            }
            oid
        }
    };
    let mut v = Vault::open(root)?;
    v.state
        .sync
        .reservations
        .get_mut(&binding)
        .ok_or(Error::Corrupt)?
        .written = Some(oid.clone());
    v.save()?;
    Ok(Saved { name, oid })
}

// 一覧の条件付き更新で古い公開要求を失効させてから、未公開の予約だけを世代指定で取り消す。
pub fn cancel_unused(root: &Path, backend: &mut Backend, c: &Catalog) -> Result<()> {
    let Backend::Gcs(g) = backend else {
        return Ok(());
    };
    let to_cancel = Vault::open(root)?.state.sync.reservations;
    if to_cancel.is_empty() {
        return Ok(());
    }
    let published = c.objects();
    for (binding, r) in to_cancel {
        let name = &r.name;
        if published.contains_key(name) {
            return Err(Error::Corrupt);
        }
        if let Some(live) = g.latest(name)? {
            if r.written.as_ref().is_some_and(|t| t != &live.revision)
                || (live.data.is_empty()
                    && (r.written.is_some()
                        || r.generation.as_ref().is_some_and(|t| t != &live.revision)))
            {
                return Err(Error::Corrupt);
            }
            if !live.data.is_empty() {
                let v = Vault::open(root)?;
                let ctx = pack::context(&v.state.vault, name, &binding);
                let _verified = Zeroizing::new(v.shared.open(&ctx, &live.data)?);
            }
            match g.delete(name, &live.revision) {
                Ok(()) | Err(Fault::Missing) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let mut v = Vault::open(root)?;
        v.state.sync.reservations.remove(&binding);
        v.save()?;
    }
    Ok(())
}
