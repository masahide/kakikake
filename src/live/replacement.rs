//! 置換保存を同じ文書の続きとみなす、端末内だけの明示的な承認。
use super::{
    super::Output,
    Error, Result,
    error::{safe, success},
    fs,
    ledger::{self, Vault},
    model::*,
    resolve, scan,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub const WARNING: &str = "同名の別文書への差し替えも編集として同期され得ます。文書が入れ替わる場所では承認しないでください。";

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Blocked {
    ObservationGap,
    OtherName,
    UnverifiedBase,
    ParentChanged,
    ChangedAgain,
}

impl Blocked {
    pub fn message(&self) -> &'static str {
        match self {
            Self::ObservationGap => "監視・読み取りの空白",
            Self::OtherName => "別名で旧ファイル番号を検出",
            Self::UnverifiedBase => "基準のバージョンまたは名前の競合",
            Self::ParentChanged => "承認時の親フォルダを確認できず",
            Self::ChangedAgain => "照合中に再変更",
        }
    }
}

#[derive(clap::Args)]
pub struct Replacement {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    Allow(Target),
    Revoke(Target),
    List,
}

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("scope").args(["path", "folder"]).required(true)))]
struct Target {
    #[arg(long)]
    path: Option<String>,
    #[arg(long)]
    folder: Option<String>,
    #[arg(long, conflicts_with = "confirm")]
    preview: bool,
    #[arg(long)]
    confirm: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rule {
    path: String,
    // 文書指定なら同名の別 ID には引き継がない。フォルダ指定は直下のみ。
    file: Option<String>,
    parent_id: String,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

impl Rule {
    fn contains(&self, path: &str) -> bool {
        if self.file.is_some() {
            self.path == path
        } else {
            self.path == parent(path)
        }
    }

    fn label(&self) -> &'static str {
        if self.file.is_some() {
            "path"
        } else {
            "folder"
        }
    }

    pub fn document(v: &Vault, file: &str, path: &str) -> Result<Self> {
        if scan::format(path) != Some(scan::Format::Text)
            || scan::detect_text(path).is_some()
            || !v.state.in_scope(path)
            || v.state.suppressed(file)
            || v.state
                .bindings
                .get(file)
                .is_none_or(|b| b.path != path || b.absent)
        {
            return Err(Error::Scope);
        }
        Ok(Self {
            path: path.into(),
            file: Some(file.into()),
            parent_id: fs::root_identity(&v.root.join(parent(path)))?,
        })
    }

    pub fn valid_for(&self, v: &Vault, file: &str, path: &str) -> bool {
        self.contains(path)
            && self.file.as_deref().is_none_or(|f| f == file)
            && fs::root_identity(&v.root.join(parent(path))).is_ok_and(|id| id == self.parent_id)
    }
}

impl State {
    pub fn approved(&self, file: &str, path: &str) -> bool {
        scan::format(path) == Some(scan::Format::Text)
            && !self.suppressed(file)
            && self
                .replacements
                .iter()
                .any(|rule| rule.contains(path) && rule.file.as_deref().is_none_or(|f| f == file))
    }

    pub fn can_remember(&self, file: &str, path: &str) -> bool {
        !self.incomplete
            && !self.holds.contains_key(file)
            && !self.pending(file)
            && !self.waiting(file)
            && !self.suppressed(file)
            && self.in_scope(path)
            && scan::format(path) == Some(scan::Format::Text)
            && scan::detect_text(path).is_none()
            && !self.replacements.iter().any(|r| r.contains(path))
            && self.bindings.get(file).is_some_and(|b| {
                !b.absent && b.path == path && b.bases.len() == 1 && b.bases == self.heads(file)
            })
    }

    pub fn forget_document(&mut self, file: &str) {
        self.replacements
            .retain(|r| r.file.as_deref() != Some(file));
    }

    pub fn remember(&mut self, rule: Rule) -> Result<()> {
        self.replacements.push(rule);
        self.settings.generation += 1;
        self.epoch = id()?;
        Ok(())
    }
}

impl Vault {
    // writer.lock は照合から確定まで保持。保存処理を妨げないように常駐中は
    // 排他オープンせず、最後の読み直しにも通常の observe を使う。
    pub fn continue_replacements(
        &mut self,
        proposals: Vec<(String, Binding)>,
        generation: u64,
        listing: &fs::Listing,
        gap: &AtomicBool,
        stats: &mut scan::Stats,
    ) -> Result<()> {
        if gap.load(Ordering::Acquire) {
            stats.replacement_blocked.insert(Blocked::ObservationGap);
            return Ok(());
        }
        self.check_root()?;
        let after = fs::list(&self.root)?;
        if &after != listing {
            stats.replacement_blocked.insert(if after.incomplete {
                Blocked::ObservationGap
            } else {
                Blocked::ChangedAgain
            });
            stats.incomplete = true;
            self.state.incomplete = true;
            return self.save();
        }
        for (file, mut b) in proposals {
            let s = &self.state;
            let Some([item]) = s.candidates.get(&file).map(Vec::as_slice) else {
                continue;
            };
            if listing
                .numbers
                .iter()
                .any(|(path, n)| path != &b.path && n == fs::file_number(&b.identity))
            {
                stats.replacement_blocked.insert(Blocked::OtherName);
                continue;
            }
            if s.settings.generation != generation
                || s.bindings.get(&file) != Some(&b)
                || s.heads(&file) != b.bases
                || s.pending(&file)
                || s.waiting(&file)
                || s.holds.contains_key(&file)
                || s.suppressed(&file)
                || s.entry(&b.bases[0]).is_none_or(|e| {
                    e.h.change == Change::Deleted
                        || e.h.path != b.path
                        || s.sync.pruned.contains(&e.h.id)
                })
                || listing.numbers.get(&b.path).map(String::as_str)
                    != Some(fs::file_number(&item.identity))
                || s.files_at(&b.path).len() != 1
            {
                stats.replacement_blocked.insert(Blocked::UnverifiedBase);
                continue;
            }
            let key = item.id.clone();
            let bytes = self.raw(&key)?;
            let mut prior = s
                .protections(&file)
                .remove(&item.digest)
                .unwrap_or_default();
            // 本文の復号と検出まで済ませてから、決定直前の原本を照合する。
            let entry = resolve::prepare_candidate(self, &file, &mut b, item, &bytes, &mut prior)?;
            let Ok(current) = fs::observe(&self.root, &b.path) else {
                stats.replacement_blocked.insert(Blocked::ObservationGap);
                stats.incomplete = true;
                self.state.incomplete = true;
                return self.save();
            };
            if !resolve::matches_current(item, &b.path, &current) || current.bytes != bytes {
                stats.replacement_blocked.insert(Blocked::ChangedAgain);
                continue;
            }
            if !s
                .replacements
                .iter()
                .any(|r| r.valid_for(self, &file, &b.path))
            {
                stats.replacement_blocked.insert(Blocked::ParentChanged);
                continue;
            }
            if gap.load(Ordering::Acquire) {
                stats.replacement_blocked.insert(Blocked::ObservationGap);
                continue;
            }
            self.state.candidates.remove(&file);
            self.state.bindings.insert(file, b);
            stats.held -= 1;
            if let Some(entry) = entry {
                self.state.push(entry)?;
                stats.captured += 1;
                if prior.detection.is_some() {
                    stats.held += 1;
                    stats.content_withheld += 1;
                }
                self.save()?;
            } else {
                // 同じ内容なら候補本文は不要。実体の付け替えと同じトランザクションで消す。
                self.remove_bodies(&[&key])?;
            }
        }
        Ok(())
    }
}

pub fn run(root: &Path, options: Replacement, json: bool) -> Result<Output> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::from_secs(10))?;
    let mut v = Vault::open(root)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    let (target, allow) = match options.action {
        Action::Allow(t) => (t, true),
        Action::Revoke(t) => (t, false),
        Action::List => {
            let mut text = String::from("この端末で置換保存を承認した対象（フォルダは直下のみ）\n");
            let rules = v
                .state
                .replacements
                .iter()
                .filter(|r| !r.file.as_ref().is_some_and(|f| v.state.suppressed(f)))
                .map(|r| {
                    text.push_str(&format!("  --{} {}\n", r.label(), safe(&r.path)));
                    json!({"scope":r.label(),"path":r.path,"file_id":r.file})
                })
                .collect::<Vec<_>>();
            return Ok(success("replacement", json, json!({"rules":rules}), text));
        }
    };
    let folder = target.folder.is_some();
    let path = fs::relative(&target.path.or(target.folder).ok_or(Error::Invalid)?)?;
    if scan::detect_text(&path).is_some() {
        return Err(Error::Withheld);
    }
    let rule = if !allow {
        // 取り消しは移動・削除後や原本が読めない場合にも可能。
        v.state
            .replacements
            .iter()
            .find(|r| r.path == path && r.file.is_none() == folder)
            .cloned()
            .ok_or(Error::NotFound)?
    } else if folder {
        if !v.state.in_scope(&path) || path.split('/').any(|p| p.starts_with('.')) {
            return Err(Error::Scope);
        }
        Rule {
            parent_id: fs::root_identity(&root.join(&path))?,
            path,
            file: None,
        }
    } else {
        let (file, _) = v.state.binding_by_path(&path).ok_or(Error::NotFound)?;
        Rule::document(&v, file, &path)?
    };
    // 承認前から存在する差分を次の自動処理に渡さない。プレビューと確定の両方で検査。
    let mut bases = Vec::new();
    if allow {
        if v.state.replacements.iter().any(|r| {
            r.path == rule.path
                || (r.file.is_some() && rule.contains(&r.path))
                || (!folder && r.contains(&rule.path))
        }) {
            return Err(Error::Conflict);
        }
        for (file, b) in &v.state.bindings {
            if !rule.contains(&b.path)
                || scan::format(&b.path) != Some(scan::Format::Text)
                || (folder && (b.absent || v.state.suppressed(file)))
            {
                continue;
            }
            if b.absent
                || v.state.suppressed(file)
                || v.state.pending(file)
                || v.state.waiting(file)
                || v.state.holds.contains_key(file)
                || v.state.missing.contains(file)
                || v.state.candidates.contains_key(file)
                || b.bases.len() != 1
                || b.bases != v.state.heads(file)
            {
                return Err(Error::Conflict);
            }
            v.check_binding(b)?;
            bases.push((file, b));
        }
    }
    let action = digest(&serde_json::to_vec(&(
        allow,
        &rule,
        bases,
        &v.state.device,
        &v.state.settings,
        &v.state.replacements,
    ))?);
    let token = if target.preview {
        v.reserve_ticket()?;
        Some(v.preview("replacement", &action)?)
    } else {
        v.confirm(
            "replacement",
            &action,
            target.confirm.as_deref().ok_or(Error::Confirm)?,
        )?;
        if allow {
            v.state.remember(rule.clone())?;
        } else {
            v.state.replacements.retain(|r| r != &rule);
            v.state.settings.generation += 1;
            v.state.epoch = id()?;
        }
        v.save()?;
        None
    };
    let verb = if allow { "承認" } else { "解除" };
    let mut text = format!(
        "この端末で置換保存の継続を{verb}  --{} {}{}\n",
        rule.label(),
        safe(&rule.path),
        if folder {
            "（直下のテキストのみ）"
        } else {
            ""
        }
    );
    if allow {
        text.push_str(&format!("{WARNING}\n"));
    }
    if let Some(id) = &token {
        text.push_str(&format!("確認ID  {id}\n"));
    } else {
        text.push_str("設定を更新しました。既存の保留は変わりません。\n");
    }
    Ok(success(
        "replacement",
        json,
        json!({"allow":allow,"scope":rule.label(),"path":rule.path,
        "file_id":rule.file,"confirmation_id":token,"warning":allow.then_some(WARNING)}),
        text,
    ))
}
