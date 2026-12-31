//! 共有履歴の整理と配布停止。残すバージョンのID、親、送信時刻、受信確認は変更しない。
use super::super::{Key, catalog::Body};
use super::{BTreeSet, Backend, Catalog, Error, Head, Path, Result, Zeroizing, scan, upload};

pub fn rewrite(
    root: &Path,
    backend: &mut Backend,
    key: &Key,
    head: &Head,
    c: &mut Catalog,
    removed: &BTreeSet<String>,
) -> Result<()> {
    let files = c
        .entries
        .iter()
        .filter(|v| removed.contains(&v.h.id))
        .map(|v| &v.h.file)
        .collect::<BTreeSet<_>>();
    let mut packs = Vec::new();
    let mut locations = Vec::new();
    for group in c.groups()? {
        let Some(object) = group.object else { continue };
        let kept = group
            .members()
            .filter(|v| !removed.contains(&v.h.id))
            .collect::<Vec<_>>();
        if kept.is_empty() {
            continue;
        }
        let partial = group.members().any(|v| removed.contains(&v.h.id));
        // 従来の整理と同様、同じファイルの残るバージョンは別オブジェクトでも読み戻す。
        let verify = partial || kept.iter().any(|v| files.contains(&v.h.file));
        let plain = if verify {
            let sealed = backend.read(object.name, object.oid)?;
            Some(group.open(&c.vault, key, &sealed)?)
        } else {
            None
        };
        let Body::Packed { pack: old, .. } = kept[0].body else {
            continue;
        };
        if !partial {
            // 本体はそのまま。先行パックがなくなったときの一覧内の番号だけを詰める。
            let pack = packs.len();
            packs.push(c.packs[old].clone());
            for v in kept {
                let Body::Packed { offset, .. } = v.body else {
                    return Err(Error::Corrupt);
                };
                locations.push(Body::Packed { pack, offset });
            }
            continue;
        }
        let bytes = plain.ok_or(Error::Corrupt)?;
        let mut payload = upload::Payload {
            headers: Vec::with_capacity(kept.len()),
            plain: Zeroizing::new(Vec::with_capacity(bytes.len())),
        };
        for v in kept {
            let body = v.slice(&bytes)?;
            if scan::detect(&v.h.path, body).is_some() {
                return Err(Error::Withheld);
            }
            payload.headers.push(v.h.clone());
            payload.plain.extend_from_slice(body);
        }
        let saved = upload::store(
            root,
            backend,
            &c.vault,
            std::slice::from_ref(&payload),
            Some(head),
        )?
        .pop()
        .ok_or(Error::Corrupt)?;
        locations.extend(saved.place(&mut packs, &payload.headers));
    }
    let mut locations = locations.into_iter();
    for v in &mut c.entries {
        if matches!(v.body, Body::Packed { .. }) {
            v.body = if removed.contains(&v.h.id) {
                Body::Pruned {}
            } else {
                locations.next().ok_or(Error::Corrupt)?
            };
        }
    }
    if locations.next().is_some() {
        return Err(Error::Corrupt);
    }
    c.packs = packs;
    Ok(())
}
