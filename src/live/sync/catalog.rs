//! Vault 単位の認証済み一覧。保存先の世代と暗号文を対応させ、既知の記録が消える更新を拒む。
use super::super::{
    Error, Result,
    crypto::Key,
    model::*,
    storage::{Backend, Head, Objects},
};
use super::pack::{Group, Pack};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize)]
pub struct Version {
    pub h: Header,
    pub sent: i64,
    // 単独保存は format 1 の name, oid と同じ JSON にする。
    #[serde(flatten)]
    pub body: Body,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Body {
    Single { name: String, oid: String },
    Packed { pack: usize, offset: usize },
    Pruned {},
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    format: u32,
    pub vault: String,
    pub sequence: u64,
    pub parent: Option<String>,
    pub devices: BTreeMap<String, String>,
    pub entries: Vec<Version>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) packs: Vec<Pack>,
    pub receipts: BTreeMap<String, BTreeMap<String, i64>>,
    pub retired: BTreeSet<String>,
    /// 本文を整理しても ID と親子関係は残す。未対応の読取側は未知フィールドで停止する。
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pruned: BTreeSet<String>,
}
impl Catalog {
    pub fn empty(vault: String) -> Self {
        Self {
            format: 1,
            vault,
            sequence: 0,
            parent: None,
            devices: Default::default(),
            entries: vec![],
            packs: vec![],
            receipts: Default::default(),
            retired: Default::default(),
            pruned: Default::default(),
        }
    }
    pub fn objects(&self) -> Result<Objects> {
        Ok(self
            .groups()?
            .into_iter()
            .filter_map(|g| g.object.map(|o| (o.name.to_owned(), o.oid.to_owned())))
            .collect())
    }
    // awaiting には対象外のヘッダも残す。取得は検証済みの一覧の親子順で行い、
    // 未取得の親が対象外なら、その親が必要な子孫も再度対象になるまで保留する。
    pub fn downloads(&self, state: &State) -> Vec<&Version> {
        let blocked = state.blocked_downloads();
        self.entries
            .iter()
            .filter(|o| state.sync.awaiting.contains_key(&o.h.id) && !blocked.contains(&o.h.id))
            .collect()
    }
    pub fn encode(&mut self, key: &Key) -> Result<Vec<u8>> {
        if !self.packs.is_empty() {
            self.format = 2;
        }
        self.validate()?;
        let bytes = Zeroizing::new(serde_json::to_vec(self)?);
        if bytes.len() + 32 > 32 * 1024 * 1024 {
            return Err(Error::Limit);
        }
        Ok(key.seal(&["catalog-v1", &self.vault], &bytes)?)
    }
    pub fn decode(vault: &str, key: &Key, head: &Head) -> Result<Self> {
        let data = Zeroizing::new(
            key.open(&["catalog-v1", vault], &head.data)
                .map_err(|_| Error::Corrupt)?,
        );
        let c: Self = serde_json::from_slice(&data)?;
        if c.vault != vault {
            return Err(Error::Corrupt);
        }
        c.validate()?;
        Ok(c)
    }
    fn validate(&self) -> Result<()> {
        if !matches!(self.format, 1 | 2)
            || (self.format == 1 && !self.packs.is_empty())
            || self.sequence == 0
            || self.sequence > (1 << 53)
            || (self.sequence == 1) != self.parent.is_none()
            || !valid_id(&self.vault)
            || self.devices.is_empty()
            || self
                .devices
                .iter()
                .any(|(k, n)| !valid_id(k) || !valid_device(n))
            || self.retired.iter().any(|k| !valid_id(k))
        {
            return Err(Error::Corrupt);
        }
        let mut ids = BTreeMap::new();
        for obj in &self.entries {
            let h = &obj.h;
            h.validate()?;
            if self.retired.contains(&h.file)
                || !self.devices.contains_key(&h.author)
                || h.parents.keys().any(|p| ids.get(p) != Some(&&h.file))
                || ids.insert(&h.id, &h.file).is_some()
                || jiff::Timestamp::from_millisecond(obj.sent).is_err()
            {
                return Err(Error::Corrupt);
            }
        }
        self.groups()?;
        for (id, acks) in &self.receipts {
            if !ids.contains_key(id)
                || acks.iter().any(|(device, when)| {
                    !self.devices.contains_key(device)
                        || jiff::Timestamp::from_millisecond(*when).is_err()
                })
            {
                return Err(Error::Corrupt);
            }
        }
        if !self.pruned.is_empty() {
            let parents = self
                .entries
                .iter()
                .flat_map(|o| o.h.parents.keys())
                .collect::<BTreeSet<_>>();
            if self
                .pruned
                .iter()
                .any(|id| !parents.contains(id) || !ids.contains_key(id))
            {
                return Err(Error::Corrupt);
            }
        }
        Ok(())
    }
    pub fn verify(&self, b: &mut Backend, head: &Head, state: Option<&State>) -> Result<()> {
        if let Some(s) = state {
            let t = &s.sync;
            if self.sequence < t.sequence
                || !t.retired.is_subset(&self.retired)
                || (self.sequence == t.sequence
                    && (t.revision.as_deref() != Some(&head.revision)
                        || t.head_digest.as_deref() != Some(&digest(&head.data))))
                || (t.sequence > 0 && self.sequence == t.sequence + 1 && self.parent != t.revision)
                || s.devices
                    .iter()
                    .any(|(k, n)| self.devices.get(k).is_some_and(|name| name != n))
            {
                return Err(Error::Corrupt);
            }
            let ids: BTreeSet<_> = self.entries.iter().map(|e| &e.h.id).collect();
            if t.pruned
                .iter()
                .any(|id| ids.contains(id) && !self.pruned.contains(id))
            {
                return Err(Error::Corrupt);
            }
            if s.versions
                .iter()
                .filter(|e| e.sent.is_some())
                .map(|e| &e.h)
                .chain(t.awaiting.values())
                .any(|e| !self.retired.contains(&e.file) && !ids.contains(&e.id))
            {
                return Err(Error::Corrupt);
            }
            for obj in &self.entries {
                if let Some(e) = s.entry(&obj.h.id) {
                    // 送信側の非表示の親は公開関係と異なり得る。ほかの項目は不変。
                    let mut original = e.h.clone();
                    if e.received.is_none() {
                        original.parents = obj.h.parents.clone();
                    }
                    if original != obj.h || e.sent.is_some_and(|t| t != obj.sent) {
                        return Err(Error::Corrupt);
                    }
                }
                if t.awaiting.get(&obj.h.id).is_some_and(|h| *h != obj.h) {
                    return Err(Error::Corrupt);
                }
            }
        }
        b.verify(&head.revision, self.parent.as_deref(), &self.objects()?)
    }
    pub fn note(&self, state: &mut State, head: &Head) -> Result<()> {
        state.devices.extend(self.devices.clone());
        let changed = state.sync.retired != self.retired || state.sync.pruned != self.pruned;
        state.sync.retired = self.retired.clone();
        state.sync.pruned = self.pruned.clone();
        if changed {
            state.epoch = id()?;
        }
        state.sync.receipts = self.receipts.clone();
        state.sync.sequence = self.sequence;
        state.sync.revision = Some(head.revision.clone());
        state.sync.head_digest = Some(digest(&head.data));
        state.sync.last_check = Some(now());
        state.sync.awaiting.clear();
        for obj in &self.entries {
            if let Some(&i) = state.index.get(&obj.h.id) {
                state.versions[i].sent = Some(obj.sent);
            } else {
                state.sync.awaiting.insert(obj.h.id.clone(), obj.h.clone());
            }
        }
        if !state.sync.reservations.is_empty() {
            let objects = self.objects()?;
            for r in state.sync.reservations.values() {
                if let Some(oid) = objects.get(r.name())
                    && r.written.as_ref().is_some_and(|g| g != oid)
                {
                    return Err(Error::Corrupt);
                }
            }
            state
                .sync
                .reservations
                .retain(|_, r| !objects.contains_key(r.name()));
        }
        Ok(())
    }
    // パックは一覧順。途中に残せるのは整理済みの見出しだけ。
    // 受信時もこの境界を使い、1個のパックを複数バッチで取得しない。
    pub fn groups(&self) -> Result<Vec<Group<'_>>> {
        let mut names = BTreeSet::new();
        let mut groups = Vec::new();
        let mut rest = self.entries.as_slice();
        let mut index = 0;
        while let Some(first) = rest.first() {
            let pruned = self.pruned.contains(&first.h.id);
            let group = match &first.body {
                Body::Single { name, oid } => {
                    validate_object(&mut names, name, oid)?;
                    Group::single(first, name, oid, pruned)
                }
                Body::Pruned {} if self.format == 2 && pruned => Group::pruned(first),
                Body::Packed { pack, .. } if *pack == index => {
                    let p = self.packs.get(index).ok_or(Error::Corrupt)?;
                    validate_object(&mut names, &p.name, &p.oid)?;
                    let group = p.group(rest, index, &self.pruned)?;
                    index += 1;
                    group
                }
                _ => return Err(Error::Corrupt),
            };
            rest = &rest[group.versions.len()..];
            groups.push(group);
        }
        if index != self.packs.len() {
            return Err(Error::Corrupt);
        }
        Ok(groups)
    }
}
fn validate_object<'a>(names: &mut BTreeSet<&'a str>, name: &'a str, oid: &str) -> Result<()> {
    if !valid_name(name) || !names.insert(name) || oid.is_empty() || oid.len() > 64 || !is_hex(oid)
    {
        return Err(Error::Corrupt);
    }
    Ok(())
}
fn valid_name(s: &str) -> bool {
    s.split_once('/')
        .is_some_and(|(a, b)| a.len() == 2 && is_hex(a) && valid_id(b))
}

pub fn object_name() -> Result<String> {
    let r = id()?;
    Ok(format!("{}/{}", &r[..2], id()?))
}
pub fn context<'a>(vault: &'a str, h: &'a Header, name: &'a str) -> [&'a str; 5] {
    ["object-v1", vault, &h.file, &h.id, name]
}

// 隠したバージョンそのものも、そのIDも送らない。公開できる直近の祖先まで進み、比較不可にする。
pub fn projected(state: &State, h: &Header, public: &BTreeSet<String>) -> Result<Header> {
    let mut out = h.clone();
    out.parents.clear();
    let mut pending: Vec<_> = h.parents.iter().map(|(p, d)| (p, *d)).collect();
    let mut visited = BTreeSet::new();
    while let Some((parent, direct)) = pending.pop() {
        if public.contains(parent) {
            out.parents
                .entry(parent.clone())
                .and_modify(|x| *x &= direct)
                .or_insert(direct);
        } else if visited.insert(parent) {
            let skipped = state.entry(parent).ok_or(Error::Corrupt)?;
            pending.extend(skipped.h.parents.keys().map(|p| (p, false)));
        }
    }
    Ok(out)
}
