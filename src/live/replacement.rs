//! 同じパスへの置換を編集として記録する。毎回保留する場所の指定はこの端末だけ。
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

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Blocked {
    Manual,
    ObservationGap,
    OtherName,
    UnverifiedBase,
    ParentChanged,
    ChangedAgain,
}

impl Blocked {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Manual => "この場所の置換保存は毎回確認する設定",
            Self::ObservationGap => "監視・読み取りの空白",
            Self::OtherName => "別名で旧ファイル番号を検出",
            Self::UnverifiedBase => "基準のバージョンまたは名前の競合",
            Self::ParentChanged => "元の親フォルダを確認できず",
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
    Hold(Target),
    Auto(Target),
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
    folder: bool,
}

// 開発ビルドで保存した旧形式の「許可」を、逆の意味の「保留」に読み替えない。
pub fn read_holds<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Rule>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Hold(Rule),
        Approval {
            #[serde(rename = "parent_id")]
            _parent: String,
        },
    }
    Ok(Vec::<Stored>::deserialize(d)?
        .into_iter()
        .filter_map(|r| match r {
            Stored::Hold(rule) => Some(rule),
            Stored::Approval { .. } => None,
        })
        .collect())
}

impl Rule {
    fn contains(&self, path: &str) -> bool {
        if self.folder {
            path.rsplit_once('/')
                .is_some_and(|(dir, _)| same_path(dir, &self.path))
        } else {
            same_path(path, &self.path)
        }
    }

    fn label(&self) -> &'static str {
        if self.folder { "folder" } else { "path" }
    }
}

impl State {
    pub fn hold_replacement(&self, path: &str) -> bool {
        self.replacement_holds.iter().any(|r| r.contains(path))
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
        if after.incomplete {
            stats.replacement_blocked.insert(Blocked::ObservationGap);
            stats.incomplete = true;
            self.state.incomplete = true;
            return self.save();
        }
        for (file, mut b) in proposals {
            let s = &self.state;
            let Some([item]) = s.candidates.get(&file).map(Vec::as_slice) else {
                continue;
            };
            // 別の場所で一時ファイルが増減しても、この保存の照合には影響しない。
            // ただし一方の列挙だけでも旧実体の別名があれば継続できない。
            if listing
                .numbers
                .iter()
                .chain(&after.numbers)
                .any(|(path, n)| path != &b.path && n == fs::file_number(&b.identity))
            {
                stats.replacement_blocked.insert(Blocked::OtherName);
                continue;
            }
            if after.numbers.get(&b.path) != listing.numbers.get(&b.path)
                || after
                    .paths
                    .iter()
                    .any(|p| p != &b.path && same_path(p, &b.path))
            {
                stats.replacement_blocked.insert(Blocked::ChangedAgain);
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
            // 以前のバージョンでも Vault 自体の ID は既知。サブフォルダで未確認なら保留する。
            let parent = b
                .parent_id
                .as_ref()
                .or_else(|| (!b.path.contains('/')).then_some(&s.root_id));
            if parent != Some(&current.parent_id) {
                stats.replacement_blocked.insert(Blocked::ParentChanged);
                continue;
            }
            if gap.load(Ordering::Acquire) {
                stats.replacement_blocked.insert(Blocked::ObservationGap);
                continue;
            }
            b.parent_id = Some(current.parent_id);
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

pub fn run(root: &Path, options: Replacement, json: bool, gap: &AtomicBool) -> Result<Output> {
    let dir = ledger::directory(root)?;
    let _lease = ledger::lease(&dir, "sync.lock", Duration::from_secs(10))?;
    let mut v = Vault::open(root)?;
    if v.state.initializing.is_some() {
        return Err(Error::NotReady);
    }
    let (target, hold) = match options.action {
        Action::Hold(t) => (t, true),
        Action::Auto(t) => (t, false),
        Action::List => {
            let mut text =
                String::from("この端末で置換保存を毎回保留する場所（フォルダは直下のみ）\n");
            let rules = v
                .state
                .replacement_holds
                .iter()
                .map(|r| {
                    text.push_str(&format!("  --{} {}\n", r.label(), safe(&r.path)));
                    json!({"scope":r.label(),"path":r.path})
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
    if path.split('/').any(|p| p.starts_with('.')) || (!folder && !scan::supported(&path)) {
        return Err(Error::Scope);
    }
    // ファイル作成前にも設定できる。改名・削除後もルールは指定した場所に残す。
    let rule = Rule { path, folder };
    let rules = &v.state.replacement_holds;
    if hold {
        if rules.iter().any(|r| {
            same_path(&r.path, &rule.path)
                || (!r.folder && rule.contains(&r.path))
                || (!folder && r.contains(&rule.path))
        }) {
            return Err(Error::Conflict);
        }
    } else if !rules
        .iter()
        .any(|r| r.folder == folder && same_path(&r.path, &rule.path))
    {
        return Err(Error::NotFound);
    }
    let action = digest(&serde_json::to_vec(&(
        hold,
        &rule,
        &v.state.device,
        &v.state.settings,
        rules,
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
        if hold {
            v.state.replacement_holds.push(rule.clone());
        } else {
            // 設定中の保存を次の自動判定に渡さない。プレビュー後の変更も
            // 従来の設定で記録し、読み取れなければ設定をそのままにする。
            v.recover()?;
            if v.scan_checked(gap)?.incomplete {
                return Err(Error::Partial);
            }
            v.state
                .replacement_holds
                .retain(|r| r.folder != folder || !same_path(&r.path, &rule.path));
        }
        v.state.settings.generation += 1;
        v.state.epoch = id()?;
        v.save()?;
        None
    };
    let verb = if hold {
        "毎回保留する"
    } else {
        "自動判定に戻す"
    };
    let mut text = format!(
        "この端末で置換保存を{verb}  --{} {}{}\n",
        rule.label(),
        safe(&rule.path),
        if folder { "（直下のみ）" } else { "" }
    );
    if let Some(id) = &token {
        text.push_str(&format!("確認ID  {id}\n"));
    } else {
        text.push_str("設定を更新しました。既存の保留は変わりません。\n");
    }
    Ok(success(
        "replacement",
        json,
        json!({"hold":hold,"scope":rule.label(),"path":rule.path,"confirmation_id":token}),
        text,
    ))
}
