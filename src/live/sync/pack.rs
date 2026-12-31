//! 物理オブジェクトの境界と、認証後にだけ扱う展開済みの本文。
use super::super::{
    Error, Result,
    crypto::Key,
    model::{Header, digest},
};
use super::catalog::{self, Body, Version};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Write};
use zeroize::Zeroizing;

pub(super) const MAX_MEMBER: usize = 512 * 1024;
pub(super) const MAX_PLAIN: usize = 4 * 1024 * 1024;
pub(super) const MAX_COUNT: usize = 256;
// 圧縮できない入力の zlib ヘッダとブロック分も含めた上限。
const MAX_ENCODED: usize = MAX_PLAIN + 64 * 1024;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Codec {
    Zlib,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pack {
    pub name: String,
    pub oid: String,
    codec: Codec,
    size: usize,
    count: usize,
}

impl Pack {
    pub fn new(name: String, oid: String, headers: &[Header]) -> Self {
        Self {
            name,
            oid,
            codec: Codec::Zlib,
            size: headers.iter().map(|h| h.size).sum(),
            count: headers.len(),
        }
    }

    pub fn group<'a>(
        &'a self,
        rest: &'a [Version],
        index: usize,
        pruned: &BTreeSet<String>,
    ) -> Result<Group<'a>> {
        if !(2..=MAX_COUNT).contains(&self.count) || self.size > MAX_PLAIN {
            return Err(Error::Corrupt);
        }
        let mut next = 0;
        let mut count = 0;
        for (i, v) in rest.iter().take(MAX_COUNT).enumerate() {
            if pruned.contains(&v.h.id) && matches!(v.body, Body::Pruned {}) {
                continue;
            }
            let Body::Packed { pack, offset } = v.body else {
                return Err(Error::Corrupt);
            };
            if pruned.contains(&v.h.id) || pack != index || offset != next || v.h.size > MAX_MEMBER
            {
                return Err(Error::Corrupt);
            }
            next = next
                .checked_add(v.h.size)
                .filter(|&n| n <= self.size)
                .ok_or(Error::Corrupt)?;
            count += 1;
            if count == self.count {
                if next != self.size {
                    return Err(Error::Corrupt);
                }
                return Ok(Group {
                    versions: &rest[..=i],
                    object: Some(Stored {
                        name: &self.name,
                        oid: &self.oid,
                        pack: Some(self),
                    }),
                });
            }
        }
        Err(Error::Corrupt)
    }
}

#[derive(Clone, Copy)]
pub struct Stored<'a> {
    pub name: &'a str,
    pub oid: &'a str,
    pack: Option<&'a Pack>,
}

pub struct Group<'a> {
    pub versions: &'a [Version],
    pub object: Option<Stored<'a>>,
}

impl<'a> Group<'a> {
    pub fn single(v: &'a Version, name: &'a str, oid: &'a str, pruned: bool) -> Self {
        Self {
            versions: std::slice::from_ref(v),
            object: (!pruned).then_some(Stored {
                name,
                oid,
                pack: None,
            }),
        }
    }

    pub fn pruned(v: &'a Version) -> Self {
        Self {
            versions: std::slice::from_ref(v),
            object: None,
        }
    }

    pub fn members(&self) -> impl Iterator<Item = &'a Version> {
        self.versions
            .iter()
            .filter(|v| self.object.is_some() && !matches!(v.body, Body::Pruned {}))
    }

    pub fn open(&self, vault: &str, key: &Key, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let stored = self.object.ok_or(Error::Corrupt)?;
        let plain = if let Some(pack) = stored.pack {
            if sealed.len() > MAX_ENCODED + 32 {
                return Err(Error::Corrupt);
            }
            let binding = manifest(&self.members().map(|v| &v.h).collect::<Vec<_>>())?;
            let encoded = Zeroizing::new(key.open(&context(vault, stored.name, &binding), sealed)?);
            match pack.codec {
                Codec::Zlib => inflate(&encoded, pack.size)?,
            }
        } else {
            let h = &self.versions[0].h;
            Zeroizing::new(key.open(&catalog::context(vault, h, stored.name), sealed)?)
        };
        // 対象外のバージョンも含め全体を照合し終えるまで、1件も呼び出し側に渡さない。
        for version in self.members() {
            if !version.h.matches(version.slice(&plain)?) {
                return Err(Error::Corrupt);
            }
        }
        Ok(plain)
    }
}

impl Version {
    pub fn slice<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8]> {
        match self.body {
            Body::Single { .. } => Ok(bytes),
            Body::Packed { offset, .. } => bytes
                .get(offset..)
                .and_then(|tail| tail.get(..self.h.size))
                .ok_or(Error::Corrupt),
            Body::Pruned {} => Err(Error::Corrupt),
        }
    }
}

// 見出し順と各 size から位置・合計・件数も一意に決まる。世代は保存後に一覧で認証する。
pub(super) fn manifest<T: Serialize>(headers: &[T]) -> Result<String> {
    let serialized = Zeroizing::new(serde_json::to_vec(&(Codec::Zlib, headers))?);
    Ok(digest(&serialized))
}

pub(super) fn context<'a>(vault: &'a str, name: &'a str, binding: &'a str) -> [&'a str; 4] {
    ["pack-v1", vault, name, binding]
}

pub(super) fn compress(plain: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if plain.len() > MAX_PLAIN {
        return Err(Error::Limit);
    }
    let mut encoded = Zeroizing::new(Vec::new());
    let mut encoder = ZlibEncoder::new(&mut *encoded, Compression::new(6));
    encoder.write_all(plain)?;
    encoder.finish()?;
    if encoded.len() > MAX_ENCODED {
        return Err(Error::Limit);
    }
    Ok(encoded)
}

pub(super) fn inflate(encoded: &[u8], size: usize) -> Result<Zeroizing<Vec<u8>>> {
    if size > MAX_PLAIN || encoded.len() > MAX_ENCODED {
        return Err(Error::Corrupt);
    }
    // 終端を読ませるための1バイト。余分な出力・欠落・別ストリームの連結も拒否。
    let mut out = Zeroizing::new(vec![0; size + 1]);
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress(encoded, &mut out, FlushDecompress::Finish)
        .map_err(|_| Error::Corrupt)?;
    if status != Status::StreamEnd
        || decoder.total_in() != encoded.len() as u64
        || decoder.total_out() != size as u64
    {
        return Err(Error::Corrupt);
    }
    out.truncate(size);
    Ok(out)
}
