//! 保存先には暗号文しか渡さない。Git はツリー全体、GCS は個々のオブジェクトを条件付きで更新する。
mod gcs;
mod git;

use super::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Unavailable,
    Auth,
    Quota,
    Stale,
    Corrupt,
    Invalid,
    Missing,
}
#[derive(Debug, Clone)]
pub struct Head {
    pub revision: String,
    pub data: Vec<u8>,
}
pub type Objects = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Remote {
    Git(String),
    Gcs {
        url: String,
        emulator: Option<String>,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Reservation {
    #[serde(flatten)]
    pub target: Target,
    pub generation: Option<String>,
    pub written: Option<String>,
}

// 以前の予約はバージョンIDがキー。新しい予約は公開予定の見出し列のハッシュが
// キーで、再梱包を行う PC が全てのバージョンを取得しているとは限らない。
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Target {
    Legacy {
        name: String,
    },
    Single {
        object: String,
        file: String,
        id: String,
    },
    Packed {
        object: String,
        ids: Vec<String>,
    },
}

impl Reservation {
    pub fn name(&self) -> &str {
        match &self.target {
            Target::Legacy { name } => name,
            Target::Single { object, .. } | Target::Packed { object, .. } => object,
        }
    }
}

impl Remote {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Git(url) => git::validate(url),
            Self::Gcs { url, emulator } => gcs::validate(url, emulator.as_deref()),
        }
        .map_err(|_| Error::Invalid)
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Git(_) => "git",
            Self::Gcs { .. } => "gcs",
        }
    }
    pub fn open(&self, dir: &Path) -> Result<Backend> {
        // 設定済みのベアリポジトリの取り外しは、新しい引数の誤りと区別する。
        self.validate().map_err(|_| Error::Offline)?;
        Ok(match self {
            Self::Git(url) => Backend::Git(Box::new(git::Git::open(&dir.join("cache.git"), url)?)),
            Self::Gcs { url, emulator } => {
                Backend::Gcs(Box::new(gcs::Gcs::open(url, emulator.as_deref())?))
            }
        })
    }
}

pub enum Backend {
    Git(Box<git::Git>),
    Gcs(Box<gcs::Gcs>),
}

impl Backend {
    pub fn head(&mut self) -> Result<Option<Head>> {
        Ok(match self {
            Self::Git(g) => g.head()?,
            Self::Gcs(g) => g.head()?,
        })
    }
    pub fn verify(
        &mut self,
        revision: &str,
        parent: Option<&str>,
        objects: &Objects,
    ) -> Result<()> {
        if let Self::Git(g) = self {
            if g.parent() != parent {
                return Err(Error::Corrupt);
            }
            g.verify(revision, objects)?;
        }
        Ok(())
    }
    pub fn read(&mut self, name: &str, oid: &str) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Git(g) => g.read(name, oid)?,
            Self::Gcs(g) => g.read(name, oid)?,
        })
    }
    pub fn publish(
        &mut self,
        expected: Option<&str>,
        data: &[u8],
        objects: &Objects,
    ) -> Result<String> {
        Ok(match self {
            Self::Git(g) => g.publish(expected, data, objects)?,
            Self::Gcs(g) => g.put("head", expected, data)?,
        })
    }
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Invalid => Self::Invalid,
            Fault::Quota => Self::Quota,
            Fault::Auth => Self::Auth,
            Fault::Stale => Self::Raced,
            Fault::Corrupt => Self::Corrupt,
            Fault::Unavailable | Fault::Missing => Self::Offline,
        }
    }
}
