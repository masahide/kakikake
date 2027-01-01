//! 通知はヒントに限る。読めた実体と全バイトで判断し、不明な置換は別に保全する。
use super::{Error, Result, fs, ledger::Vault, model::*, quarantine, replacement::Blocked};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Eq, PartialEq)]
pub enum Format {
    Text,
    Image,
    Pdf,
}
pub(super) fn supported_directory(path: &str) -> bool {
    path.split('/')
        .all(|name| !name.starts_with('.') || super::ignore::is_vscode(name))
}

pub fn format(path: &str) -> Option<Format> {
    if path == super::ignore::FILE {
        return Some(Format::Text);
    }
    let leaf = path.rsplit('/').next()?;
    if leaf.starts_with(['~', '.'])
        || leaf.ends_with('~')
        || path
            .rsplit_once('/')
            .is_some_and(|(dir, _)| !supported_directory(dir))
    {
        return None;
    }
    Some(
        match leaf.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "txt" | "md" | "markdown" | "mdown" | "org" | "rst" | "adoc" | "text" | "csv"
            | "tsv" | "log" | "json" | "yaml" | "yml" => Format::Text,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" => Format::Image,
            "pdf" => Format::Pdf,
            _ => return None,
        },
    )
}
pub fn supported(path: &str) -> bool {
    format(path).is_some()
}

// 既知の形式のみを端末内で調べる。本文・一致した断片は判定の戻り値に含めない。
pub fn detect_text(text: &str) -> Option<Detection> {
    static RULES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
        [
        ("test",r"(?i)TEST_WITHHOLD|KAKIKAKE_TEST_SECRET"),
        ("private_key",r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----"),
        ("token",r"(?:gh[pousr]_|github_pat_|glpat-|sk-(?:proj-)?|xox[baprs]-|AIza|AKIA|ASIA)[a-zA-Z0-9._-]{12,}"),
        ("credential",r#"(?i)(?:\b(?:api[._ -]?key|client[._ -]?secret|secret[._ -]?access[._ -]?key|(?:access[._ -]?|refresh[._ -]?|auth[._ -]?)?token|password|passwd|secret|authorization)|パスワード|APIキー)["']?\s*[:=]\s*["']?[^\s"']+"#),
        ("bearer",r"(?i)\bbearer\s+[a-z0-9_./+=-]{8,}"),
        ("url",r"(?i)[a-z]+://[^/@:\s]+:[^/@\s]+@"),
    ].into_iter().map(|(k,v)|(k,Regex::new(v).unwrap())).collect()
    });
    RULES
        .iter()
        .filter_map(|(k, r)| r.find(text).map(|m| (*k, m.start())))
        .min_by_key(|(_, i)| *i)
        .map(|(kind, pos)| Detection {
            category: kind.to_string(),
            line: 1 + text.as_bytes()[..pos]
                .iter()
                .filter(|v| **v == b'\n')
                .count(),
        })
}
pub fn detect(path: &str, b: &[u8]) -> Option<Detection> {
    if let Some(mut d) = detect_text(path) {
        d.line = 0;
        return Some(d);
    }
    if b.starts_with(b"KKR1") || b.starts_with(b"KKD1") || b.starts_with(b"KKU1") {
        return Some(Detection {
            category: "vault_key".into(),
            line: 0,
        });
    }
    match format(path) {
        Some(Format::Text) => match std::str::from_utf8(b) {
            Ok(s) if !s.contains('\0') => detect_text(s),
            _ => Some(Detection {
                category: "encoding".into(),
                line: 0,
            }),
        },
        // 拡張子を変えたテキストと、画像・PDF内の既知の平文マーカーも保留する。
        // 圧縮データの展開や画像中の文字の認識はここでは行わない。
        Some(Format::Image | Format::Pdf) => {
            static MARKER: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
                regex::bytes::Regex::new(
                    r"(?i-u)TEST_WITHHOLD|KAKIKAKE_TEST_SECRET|-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----|KKR1.{96}|(?:gh[pousr]_|github_pat_|glpat-|sk-(?:proj-)?|xox[baprs]-|AIza|AKIA|ASIA)[a-z0-9._-]{12,}"
                ).unwrap()
            });
            match std::str::from_utf8(b) {
                Ok(text) => detect_text(text),
                Err(_) if MARKER.is_match(b) => Some(Detection {
                    category: "binary_marker".into(),
                    line: 0,
                }),
                Err(_) => None,
            }
        }
        None => Some(Detection {
            category: "format".into(),
            line: 0,
        }),
    }
}
pub fn check_text(path: &str, b: &[u8]) -> Result<()> {
    if format(path) != Some(Format::Text)
        || b.len() > fs::MAX_BYTES
        || b.contains(&0)
        || std::str::from_utf8(b).is_err()
    {
        return Err(Error::Invalid);
    }
    if detect(path, b).is_some() {
        return Err(Error::Withheld);
    }
    Ok(())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    #[serde(rename = "recorded")]
    pub captured: usize,
    pub held: usize,
    pub incomplete: bool,
    pub content_withheld: usize,
    pub identity_unknown: usize,
    pub deletion_pending: usize,
    pub identity_conflict: usize,
    /// 今回、置換を保留した理由。ログには固定の分類だけを渡す。
    pub replacement_blocked: BTreeSet<Blocked>,
}

struct ScanIndex {
    by_path: BTreeMap<String, String>,
    identities: BTreeMap<String, String>,
    pending: BTreeSet<String>,
}

impl ScanIndex {
    fn new(state: &State) -> Self {
        let mut by_path = BTreeMap::new();
        let mut identities = BTreeMap::new();
        for (file, b) in &state.bindings {
            by_path.insert(b.path.to_lowercase(), file.clone());
            identities.insert(fs::file_number(&b.identity).to_owned(), file.clone());
        }
        for (path, file) in &state.sync.quarantine_aliases {
            by_path.insert(path.clone(), file.clone());
        }
        // 置換済みの候補や中断した作成物を別名で見つけても、未確認のまま
        // 「新規ファイル」として配布しない。除外や配布停止の後も索引に残す。
        for (file, items) in &state.candidates {
            for item in items {
                identities.insert(fs::file_number(&item.identity).to_owned(), file.clone());
                by_path
                    .entry(item.path.to_lowercase())
                    .or_insert_with(|| file.clone());
            }
        }
        let mut pending = BTreeSet::new();
        for w in state.pending_writes() {
            if state.sync.retired.contains(&w.h.file) {
                by_path.insert(w.h.path.to_lowercase(), w.h.file.clone());
            } else {
                pending.insert(w.h.path.to_lowercase());
            }
            for id in [&w.identity, &w.observed_identity].into_iter().flatten() {
                identities.insert(fs::file_number(id).to_owned(), w.h.file.clone());
            }
        }
        Self {
            by_path,
            identities,
            pending,
        }
    }
}

impl Vault {
    pub fn scan(&mut self) -> Result<Stats> {
        self.scan_checked(&AtomicBool::new(false))
    }

    pub fn scan_checked(&mut self, gap: &AtomicBool) -> Result<Stats> {
        self.check_root()?;
        let mut listing = self.state.ignore.list(&self.root)?;
        // 保存中の一時的な欠落・連続置換をまとめる。通知以外からの同期でも同じ条件。
        if !gap.load(Ordering::Acquire)
            && self.state.bindings.iter().any(|(f, b)| {
                !b.absent
                    && !self.state.ignore.ignored(&b.path)
                    && !self.state.missing.contains(f)
                    && !self.state.candidates.contains_key(f)
                    && !self.state.suppressed(f)
                    && !self.state.hold_replacement(&b.path)
                    && listing.numbers.get(&b.path).map(String::as_str)
                        != Some(fs::file_number(&b.identity))
            })
        {
            for _ in 0..3 {
                std::thread::sleep(fs::SAVE_QUIET_TIME);
                let next = self.state.ignore.list(&self.root)?;
                if next == listing {
                    break;
                }
                listing = next;
            }
        }
        self.capture(listing, true, gap)
    }

    // 通知で絞り込めるのは既知の原本の更新だけ。新規、移動、削除、
    // 置換の保留中や前回の読み取り失敗があるときは全体を再確認する。
    pub fn modified(&mut self, mut paths: Vec<String>, gap: &AtomicBool) -> Result<Stats> {
        paths.retain(|p| !self.state.ignore.ignored(p));
        if self.state.incomplete
            || !self.state.candidates.is_empty()
            || paths
                .iter()
                .any(|p| self.state.binding_by_path(p).is_none())
        {
            return self.scan_checked(gap);
        }
        self.check_root()?;
        self.capture(
            fs::Listing {
                paths,
                ..Default::default()
            },
            false,
            gap,
        )
    }

    fn capture(&mut self, listing: fs::Listing, full: bool, gap: &AtomicBool) -> Result<Stats> {
        let mut stats = Stats {
            incomplete: listing.incomplete,
            ..Stats::default()
        };
        let ScanIndex {
            by_path,
            identities,
            pending,
        } = ScanIndex::new(&self.state);
        let mut seen = BTreeSet::new();
        let mut collisions = BTreeSet::new();
        let mut names = BTreeSet::new();
        for path in &listing.paths {
            let name = path.to_lowercase();
            if !names.insert(name.clone())
                && let Some(f) = by_path.get(&name)
            {
                collisions.insert(f.clone());
            }
        }
        let mut proposals = Vec::new();
        let mut rescan = false;
        let generation = self.state.settings.generation;
        let continuous = full && !self.state.incomplete && !gap.load(Ordering::Acquire);
        let mut changed = false;
        let mut batch = Vec::new();
        let mut used = 0;
        for path in listing.paths.iter().filter(|p| supported(p)).cloned() {
            let norm = path.to_lowercase();
            if pending.contains(&norm) {
                continue;
            }
            let by_name = by_path.get(&norm);
            let observation = fs::observe_for_scan(&self.root, &path, |identity| {
                let Some(b) = by_name.and_then(|f| self.state.bindings.get(f)) else {
                    return false;
                };
                let previous = b.bases.first().and_then(|base| self.state.entry(base));
                b.absent
                    || b.identity != identity
                    || previous.is_none_or(|e| e.h.size != 0 || e.h.change == Change::Deleted)
            });
            let snapshot = match observation {
                Ok(s) => s,
                Err(_) => {
                    stats.incomplete = true;
                    continue;
                }
            };
            if super::ignore::Rules::validate_file(&path, &snapshot.bytes).is_err() {
                stats.incomplete = true;
                continue;
            }
            // 内容の変更通知だけでも実体が入れ替わることがある。部分走査の情報で
            // 判断せず、通常の更新を保存してから旧実体の別名などを全体で照合する。
            if !full
                && by_name
                    .and_then(|f| self.state.bindings.get(f))
                    .is_none_or(|b| b.identity != snapshot.identity || b.path != path || b.absent)
            {
                rescan = true;
                continue;
            }
            let by_identity = identities.get(fs::file_number(&snapshot.identity));
            if let (Some(a), Some(b)) = (by_name, by_identity)
                && a != b
            {
                collisions.extend([a.clone(), b.clone()]);
                continue;
            }
            let file = match by_name.or(by_identity) {
                Some(id) => id.clone(),
                None => id()?,
            };
            let stopped = self.state.sync.retired.contains(&file);
            // 旧名も残っていれば、別名を先に列挙しても改名とは断定できない。
            // 解放直後に別のファイルが同じ番号を再利用した可能性もある。
            if !stopped
                && by_name.is_none()
                && let Some(b) = self.state.bindings.get(&file)
                && (listing.incomplete || names.contains(&b.path.to_lowercase()))
            {
                collisions.insert(file);
                continue;
            }
            if !stopped && (self.state.sync.stopping.contains(&file) || self.state.pending(&file)) {
                continue;
            }
            if !stopped && !seen.insert(file.clone()) {
                collisions.insert(file);
                continue;
            }
            let was_missing = !stopped && self.state.missing.remove(&file);
            if was_missing {
                changed = true;
            }
            let bound = self.state.bindings.get(&file);
            let replaced = stopped
                || bound.is_some_and(|b| b.identity != snapshot.identity || b.absent)
                || self.state.candidates.contains_key(&file);
            let hash = digest(&snapshot.bytes);
            // 配布停止は原本の監視を止めない。同じ実体の改名を覚え、
            // 新しい保存は通常のバージョン・送信待ちにせず、暗号化した候補として隔離する。
            if stopped {
                if by_name.is_none() {
                    self.state
                        .sync
                        .quarantine_aliases
                        .insert(norm, file.clone());
                    changed = true;
                }
                if quarantine::recorded(&self.state, &file, &snapshot.identity, &hash) {
                    continue;
                }
            }
            let withdrawn = self
                .state
                .withdrawn
                .remove(fs::file_number(&snapshot.identity));
            changed |= withdrawn;
            let mut private = stopped || withdrawn || !self.state.in_scope(&path);
            let key = if replaced {
                if !self.state.candidates.contains_key(&file) && !self.state.suppressed(&file) {
                    if self.state.hold_replacement(&path) {
                        stats.replacement_blocked.insert(Blocked::Manual);
                    } else if !continuous || was_missing {
                        stats.replacement_blocked.insert(Blocked::ObservationGap);
                    } else if let Some(b) = bound
                        && !b.absent
                        && b.path == path
                        && b.bases.len() == 1
                        && !withdrawn
                        && !self.state.holds.contains_key(&file)
                    {
                        proposals.push((file.clone(), b.clone()));
                    } else {
                        stats.replacement_blocked.insert(Blocked::UnverifiedBase);
                    }
                }
                let old = self.state.candidates.entry(file.clone()).or_default();
                if old.last().is_some_and(|x| {
                    x.identity == snapshot.identity && x.digest == hash && x.path == path
                }) {
                    continue;
                }
                let key = id()?;
                old.push(Candidate {
                    private,
                    id: key.clone(),
                    path,
                    identity: snapshot.identity,
                    digest: hash,
                    at: now(),
                });
                stats.held += 1;
                key
            } else {
                let parents = bound.map(|b| b.bases.clone()).unwrap_or_default();
                if let Some(base) = parents.first() {
                    let prev = self.state.entry(base).ok_or(Error::Corrupt)?;
                    if prev.h.change != Change::Deleted
                        && prev.h.path == path
                        && prev.h.digest == hash
                        && self.bytes(&prev.h)? == snapshot.bytes
                    {
                        continue;
                    }
                }
                // 親だけでなく、同じファイルの旧稿へ戻した場合も保護を引き継ぐ。
                let mut detection = detect(&path, &snapshot.bytes);
                if bound.is_some()
                    && let Some(prior) = self.state.protections(&file).remove(&hash)
                {
                    private |= prior.private;
                    detection = detection.or(prior.detection);
                }
                let key = id()?;
                let h = Header {
                    id: key.clone(),
                    file: file.clone(),
                    path: path.clone(),
                    at: now(),
                    author: self.state.device.clone(),
                    change: if bound.is_none() {
                        Change::Created
                    } else {
                        Change::Modified
                    },
                    parents: direct(&parents),
                    size: snapshot.bytes.len(),
                    digest: hash,
                };
                if detection.is_some() {
                    stats.held += 1;
                    stats.content_withheld += 1;
                }
                self.state.push(Entry {
                    h,
                    detection,
                    private,
                    received: None,
                    sent: None,
                })?;
                self.state.bindings.insert(
                    file,
                    Binding {
                        path,
                        identity: snapshot.identity,
                        parent_id: snapshot.parent_id,
                        bases: vec![key.clone()],
                        absent: false,
                    },
                );
                stats.captured += 1;
                key
            };
            used += snapshot.bytes.len();
            batch.push((key, snapshot.bytes));
            changed = true;
            if used >= fs::MAX_BYTES || batch.len() >= 256 {
                self.check_root()?;
                self.commit_batch(&batch)?;
                batch.clear();
                changed = false;
                used = 0;
            }
        }
        self.check_root()?;
        if full && !stats.incomplete {
            let old_len = self.state.holds.len();
            self.state.holds.retain(|file, why| {
                why != "identity_conflict"
                    || collisions.contains(file)
                    || self
                        .state
                        .bindings
                        .get(file)
                        .is_some_and(|b| self.state.ignore.ignored(&b.path))
            });
            changed |= old_len != self.state.holds.len();
        }
        for file in &collisions {
            if self
                .state
                .holds
                .get(file)
                .is_none_or(|why| why != "identity_conflict")
            {
                self.state
                    .holds
                    .insert(file.clone(), "identity_conflict".into());
                changed = true;
                stats.held += 1;
            }
        }
        // 列挙に一度でも失敗した回は、見えなかったファイルを消失扱いしない。
        if full && !stats.incomplete {
            for (file, b) in &self.state.bindings {
                if !seen.contains(file)
                    && !b.absent
                    && !self.state.ignore.ignored(&b.path)
                    && !collisions.contains(file)
                    && !self.state.sync.stopping.contains(file)
                    && !self.state.pending(file)
                    && !self.state.sync.retired.contains(file)
                    && !self.state.candidates.contains_key(file)
                {
                    changed |= self.state.missing.insert(file.clone());
                }
            }
        }
        if self.state.incomplete != stats.incomplete {
            self.state.incomplete = stats.incomplete;
            changed = true;
        }
        if changed {
            self.commit_batch(&batch)?;
        }
        if rescan {
            let mut next = self.scan_checked(gap)?;
            next.captured += stats.captured;
            next.held += stats.held;
            next.content_withheld += stats.content_withheld;
            return Ok(next);
        }
        // 読み取り失敗や衝突は後続のファイルでも判明し得る。全体の照合後に
        // 今回初めて生じた候補だけを対象とする。途中で止まれば通常の保留が残る。
        if !proposals.is_empty() {
            if stats.incomplete {
                stats.replacement_blocked.insert(Blocked::ObservationGap);
            } else {
                self.continue_replacements(proposals, generation, &listing, gap, &mut stats)?;
            }
        }
        // 新しい保留がなくても、未解決の置換などは次回の照合でも分かるようにする。
        let s = &self.state;
        stats.identity_unknown = s.candidates.keys().filter(|f| !s.suppressed(f)).count();
        stats.deletion_pending = s.missing.iter().filter(|f| !s.suppressed(f)).count();
        stats.identity_conflict = s
            .holds
            .iter()
            .filter(|(f, why)| !s.suppressed(f) && *why == "identity_conflict")
            .count();
        Ok(stats)
    }
    fn commit_batch(&mut self, batch: &[(String, Vec<u8>)]) -> Result<()> {
        self.commit(
            &batch
                .iter()
                .map(|(id, b)| (id.as_str(), b.as_slice()))
                .collect::<Vec<_>>(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detect_before_output_or_sync() {
        for s in [
            "TEST_WITHHOLD",
            "password: sample",
            "Authorization: Bearer <example>",
            "-----BEGIN PRIVATE KEY-----",
            "\"api_key\": \"example\"",
            "パスワード=サンプル",
        ] {
            assert_eq!(detect_text(&format!("正常\n{s}")).unwrap().line, 2);
        }
        assert!(detect("TEST_WITHHOLD/a.png", b"").is_some());
        assert!(detect("memo.md", b"hello").is_none());
        assert!(detect("note.jpg", b"TEST_WITHHOLD").is_some());
        assert!(detect("note.pdf", b"\xffTEST_WITHHOLD").is_some());
        assert!(detect("note.png", b"KKR1\0").is_some());
        assert!(detect("note.png", b"\x89PNG\r\n").is_none());
        assert!(detect("note.md", &[0xff]).is_some());
        assert!(check_text("image.png", b"a").is_err());
    }
}
