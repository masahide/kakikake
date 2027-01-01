//! 暗号化して保存するローカルの履歴データベース。作業中のファイルと公開済みのバージョンを別々に追跡する。
mod downloads;

use super::{Error, Result, fs, scan};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Parents = BTreeMap<String, bool>; // true なら直接の親、false なら途中のバージョンを非公開にした祖先

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub id: String,
    pub file: String,
    pub path: String,
    pub at: i64,
    pub author: String,
    pub change: Change,
    pub parents: Parents,
    pub size: usize,
    pub digest: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Created,
    Modified,
    Appended,
    Merged,
    Deleted,
}

impl Header {
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.id)
            || !valid_id(&self.file)
            || !valid_id(&self.author)
            || self
                .parents
                .keys()
                .any(|id| !valid_id(id) || id == &self.id)
            || self.size > fs::MAX_BYTES
            || (self.change == Change::Deleted && (self.size != 0 || self.digest != digest(&[])))
            || self.digest.len() != 64
            || !is_hex(&self.digest)
            || self.at < 0
            || jiff::Timestamp::from_millisecond(self.at).is_err()
            || fs::relative(&self.path).as_deref().ok() != Some(self.path.as_str())
            || !scan::supported(&self.path)
        {
            return Err(Error::Corrupt);
        }
        Ok(())
    }

    pub fn matches(&self, data: &[u8]) -> bool {
        self.size == data.len() && self.digest == digest(data)
    }
    pub fn same_result(&self, other: &Self) -> bool {
        self.path == other.path
            && (self.change == Change::Deleted) == (other.change == Change::Deleted)
            && self.digest == other.digest
            && self.size == other.size
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Detection {
    pub category: String,
    pub line: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub h: Header,
    pub detection: Option<Detection>,
    pub received: Option<i64>,
    pub sent: Option<i64>,
    pub private: bool,
}

// bases は実際に作業ファイルへ反映したバージョンだけ。受信しただけのバージョンを基点にしない。
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub path: String,
    pub identity: String,
    pub parent_id: String,
    pub bases: Vec<String>,
    pub absent: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub private: bool,
    pub id: String,
    pub path: String,
    pub identity: String,
    pub digest: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Prepared,
    Writing,
    Done,
    Cancelled,
    Blocked,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Write {
    pub generation: u64,
    pub private: bool,
    pub observed_identity: Option<String>,
    pub step: Step,
    pub request: String,
    pub fingerprint: String,
    pub h: Header,
    pub before: Option<Binding>,
    pub expected_heads: Vec<String>,
    pub identity: Option<String>,
    pub incoming: bool,
    pub observed: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    pub remote: Option<super::storage::Remote>,
    pub default_path: Option<String>,
    pub excluded: Vec<String>,
    #[serde(default)]
    pub sync_ignore: bool,
    pub paused: bool,
    pub generation: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub revision: Option<String>,
    pub sequence: u64,
    pub head_digest: Option<String>,
    pub last_check: Option<i64>,
    pub last_success: Option<i64>,
    pub failed: Option<(i64, String)>,
    pub awaiting: BTreeMap<String, Header>,
    pub receipts: BTreeMap<String, BTreeMap<String, i64>>,
    pub retired: BTreeSet<String>,
    /// 救出確認または破棄した本文のID。同じ原本への後の保存は別の判断になる。
    pub quarantine_resolved: BTreeSet<String>,
    /// 配布停止後に同一の実体を見た別名。後から置換保存されても新規公開しない。
    pub quarantine_aliases: BTreeMap<String, String>,
    pub pruned: BTreeSet<String>,
    pub stopping: BTreeSet<String>,
    pub reservations: BTreeMap<String, super::storage::Reservation>,
}

impl Transfer {
    pub fn reserved(&self, id: &str) -> bool {
        self.reservations
            .values()
            .any(|r| r.ids.iter().any(|member| member == id))
    }
}

#[derive(Serialize, Deserialize)]
pub struct SetupIntent {
    pub join: bool,
    pub watch: bool,
    pub request: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub git_only: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub format: u32,
    pub vault: String,
    pub initializing: Option<bool>, // true は既存の保管先に参加、false は初回の作成
    // 1Password への保存を確かめるまで、同じ同期キーで初期化を再開する。
    // 登録がないときも null を保存する。項目の欠落を「登録なし」と解釈しない。
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub op_registration: Option<super::op::Registration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<SetupIntent>,
    // Local, encrypted metadata only. Do not copy this path to the shared catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_path: Option<std::path::PathBuf>,
    pub root: String,
    pub root_id: String,
    pub device: String,
    pub devices: BTreeMap<String, String>,
    pub settings: Settings,
    // 端末上のルールを開くたびに再評価する。
    #[serde(skip)]
    pub ignore: super::ignore::Rules,
    pub versions: Vec<Entry>,
    pub bindings: BTreeMap<String, Binding>,
    pub writes: BTreeMap<String, Write>,
    pub candidates: BTreeMap<String, Vec<Candidate>>,
    // 置換保存の保留設定は端末ごと。同期や復元では移さない。
    pub replacement_holds: Vec<super::replacement::Rule>,
    // 保留を取り下げた実体は別名で再発見しても初回の公開を自動で行わない。
    pub withdrawn: BTreeSet<String>,
    pub missing: BTreeSet<String>,
    pub holds: BTreeMap<String, String>,
    pub incomplete: bool,
    pub sync: Transfer,
    pub local_seals: u64,
    pub shared_seals: u64,
    pub epoch: String,
    #[serde(skip)]
    pub index: BTreeMap<String, usize>,
}

// 置換・別名保存でファイルIDや拡張子が変わっても、同じ原文の保護を外さない。
#[derive(Default)]
pub struct Protection {
    pub private: bool,
    pub detection: Option<Detection>,
}

impl State {
    pub const FORMAT: u32 = 4;

    /// この端末でまだ隔離の処理を待っているファイルIDだけを返す。
    pub fn quarantines(&self) -> BTreeSet<&str> {
        let open = |id: &str| !self.sync.quarantine_resolved.contains(id);
        let local = self
            .versions
            .iter()
            .filter(|e| e.sent.is_none() && e.received.is_none() && open(&e.h.id))
            .map(|e| e.h.file.as_str());
        let candidates = self
            .candidates
            .iter()
            .filter(|(_, items)| items.iter().any(|item| open(&item.id)))
            .map(|(file, _)| file.as_str());
        let pending = self
            .pending_writes()
            .filter(|w| (!w.incoming && open(&w.h.id)) || w.observed.as_deref().is_some_and(open))
            .map(|w| w.h.file.as_str());
        local
            .chain(candidates)
            .chain(pending)
            .filter(|f| self.sync.retired.contains(*f))
            .collect()
    }
    pub fn protections(&self, file: &str) -> BTreeMap<String, Protection> {
        let mut by_digest = BTreeMap::<String, Protection>::new();
        for e in self
            .versions
            .iter()
            .filter(|e| e.h.file == file && e.h.change != Change::Deleted)
        {
            let private = e.private || !self.in_scope(&e.h.path);
            if private || e.detection.is_some() {
                let p = by_digest.entry(e.h.digest.clone()).or_default();
                p.private |= private;
                if p.detection.is_none() {
                    p.detection.clone_from(&e.detection);
                }
            }
        }
        by_digest
    }
    pub fn reindex(&mut self) -> Result<()> {
        if self.format != Self::FORMAT
            || !valid_id(&self.vault)
            || !self.devices.contains_key(&self.device)
        {
            return Err(Error::Corrupt);
        }
        self.index.clear();
        for (i, v) in self.versions.iter().enumerate() {
            v.h.validate()?;
            if !self.devices.contains_key(&v.h.author)
                || v.h
                    .parents
                    .keys()
                    .any(|p| self.entry(p).is_none_or(|prev| prev.h.file != v.h.file))
                || self.index.insert(v.h.id.clone(), i).is_some()
            {
                return Err(Error::Corrupt);
            }
        }
        Ok(())
    }
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.index.get(id).map(|i| &self.versions[*i])
    }
    pub fn push(&mut self, v: Entry) -> Result<()> {
        v.h.validate()?;
        if self.index.contains_key(&v.h.id)
            || !self.devices.contains_key(&v.h.author)
            || v.h
                .parents
                .keys()
                .any(|p| self.entry(p).is_none_or(|parent| parent.h.file != v.h.file))
        {
            return Err(Error::Corrupt);
        }
        self.index.insert(v.h.id.clone(), self.versions.len());
        self.versions.push(v);
        Ok(())
    }
    pub fn heads(&self, file: &str) -> Vec<String> {
        let mut ids = BTreeSet::new();
        for v in self
            .versions
            .iter()
            .map(|e| &e.h)
            .filter(|h| h.file == file)
        {
            for p in v.parents.keys() {
                ids.remove(p);
            }
            ids.insert(&v.id);
        }
        ids.into_iter().cloned().collect()
    }
    // 現在位置の照合には未確定の書き込みと移動した分岐も含める。
    // 過去にその場所にあっただけのバージョンは含めない。
    pub fn files_at(&self, path: &str) -> BTreeSet<&str> {
        let mut files = BTreeSet::new();
        for (file, b) in &self.bindings {
            if same_path(path, &b.path) {
                files.insert(file.as_str());
            }
        }
        for (file, candidates) in &self.candidates {
            if candidates.iter().any(|c| same_path(path, &c.path)) {
                files.insert(file.as_str());
            }
        }
        let writes = self.pending_writes().map(|w| &w.h);
        for h in writes.chain(self.sync.awaiting.values()) {
            if same_path(path, &h.path) {
                files.insert(&h.file);
            }
        }
        let parents = self
            .versions
            .iter()
            .flat_map(|e| e.h.parents.keys())
            .collect::<BTreeSet<_>>();
        for h in self.versions.iter().map(|e| &e.h) {
            if !parents.contains(&h.id) && same_path(path, &h.path) {
                files.insert(&h.file);
            }
        }
        files
    }
    pub fn binding_by_path(&self, path: &str) -> Option<(&str, &Binding)> {
        self.bindings
            .iter()
            .find(|(_, b)| same_path(&b.path, path))
            .map(|(f, b)| (f.as_str(), b))
    }
    /// 原本を保護し、別の操作を待たせる書き込み。自動回復の対象は
    /// このうち準備中・書き込み中のものだけで、判断待ちは含めない。
    pub fn pending_writes(&self) -> impl Iterator<Item = &Write> {
        self.writes.values().filter(|w| match w.step {
            Step::Prepared | Step::Writing | Step::Blocked => true,
            Step::Done | Step::Cancelled => false,
        })
    }
    pub fn pending(&self, file: &str) -> bool {
        self.pending_writes().any(|w| w.h.file == file)
    }
    pub fn waiting(&self, file: &str) -> bool {
        self.sync.awaiting.values().any(|h| h.file == file)
    }
    pub fn visible(&self, v: &Entry) -> bool {
        v.detection.is_none() && !self.suppressed(&v.h.file) && !self.sync.pruned.contains(&v.h.id)
    }
    pub fn suppressed(&self, file: &str) -> bool {
        self.sync.retired.contains(file) || self.sync.stopping.contains(file)
    }
    pub fn quarantined(&self, file: &str) -> bool {
        self.sync.retired.contains(file) && self.quarantines().contains(file)
    }
    pub fn in_scope(&self, path: &str) -> bool {
        !self.ignore.ignored(path) && self.settings.in_scope(path)
    }
    pub fn device_name(&self) -> &str {
        &self.devices[&self.device]
    }
}

impl Settings {
    pub fn in_scope(&self, path: &str) -> bool {
        let p = path.to_lowercase();
        !self.excluded.iter().any(|x| {
            let x = x.to_lowercase();
            p == x || p.strip_prefix(&x).is_some_and(|s| s.starts_with('/'))
        })
    }
}

pub fn same_path(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}
pub fn is_hex(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
pub fn valid_id(s: &str) -> bool {
    s.len() == 32 && is_hex(s)
}
pub fn id() -> Result<String> {
    let mut b = [0; 16];
    getrandom::fill(&mut b).map_err(|_| Error::Io)?;
    Ok(format!("{:032x}", u128::from_be_bytes(b)))
}
pub fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}
pub fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
pub fn stamp(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_zoned(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}
pub fn valid_device(v: &str) -> bool {
    !v.trim().is_empty()
        && v.len() <= 120
        && !v.chars().any(char::is_control)
        && scan::detect_text(v).is_none()
}
pub fn direct(ids: &[String]) -> Parents {
    ids.iter().map(|s| (s.clone(), true)).collect()
}
