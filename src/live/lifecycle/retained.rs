//! Report known locations only. Do not traverse note folders or read key contents.
use super::*;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Serialize)]
pub(super) struct Location {
    pub kind: &'static str,
    pub path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Inventory {
    retained: Vec<Location>,
    unverified: Vec<Location>,
    seen: BTreeSet<PathBuf>,
}

impl Inventory {
    fn unknown(&mut self, kind: &'static str, path: Option<PathBuf>, reason: &'static str) {
        self.unverified.push(Location {
            kind,
            path,
            reason: Some(reason),
        });
    }

    fn keep(&mut self, kind: &'static str, path: PathBuf) {
        if !self.seen.insert(path.clone()) {
            return;
        }
        match path.try_exists() {
            Ok(true) => self.retained.push(Location {
                kind,
                path: Some(path),
                reason: None,
            }),
            Ok(false) if matches!(kind, "notes" | "recovery_key") => {
                self.unknown(kind, Some(path), "not_found");
            }
            Ok(false) => (),
            Err(_) => self.unknown(kind, Some(path), "unreadable"),
        }
    }

    pub fn collect() -> Self {
        let mut result = Self::default();
        let Ok(dirs) = ledger::registered_dirs() else {
            result.unknown("storage", ledger::home().ok(), "unreadable");
            return result;
        };
        if let Ok(home) = ledger::home() {
            result.keep("storage", home.clone());
            result.keep("archive", home.join("archive"));
        }
        for dir in dirs {
            match ledger::registered_state(&dir) {
                Ok(state) => {
                    result.keep("notes", state.root.into());
                    if let Some(path) = state.recovery_path {
                        result.keep("recovery_key", path);
                    }
                }
                Err(_) => result.unknown("notes", Some(dir.clone()), "registration_unavailable"),
            }
            for (kind, file) in [
                ("history", "ledger.db"),
                ("local_key", "local.key"),
                ("vault_key", "vault.key"),
                ("watch_key", "watch.key"),
            ] {
                result.keep(kind, dir.join(file));
            }
            // Include local caches and the location of transient lock files,
            // without walking their contents or listing individual notes.
            match fs::read_dir(&dir) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(e) if e.file_type().is_ok_and(|ty| ty.is_dir()) => {
                                result.keep("cache", e.path());
                            }
                            Ok(_) => (),
                            Err(_) => result.unknown("cache", Some(dir.clone()), "unreadable"),
                        }
                    }
                }
                Err(_) => result.unknown("cache", Some(dir.clone()), "unreadable"),
            }
        }
        result
    }

    pub fn render(&self, body: &mut String, data: &mut serde_json::Value) {
        data["retained"] = json!(self.retained);
        data["unverified"] = json!(self.unverified);
        if self.retained.is_empty() && self.unverified.is_empty() {
            body.push_str(text(
                "この端末に残したデータはありません。\n",
                "No local data was found.\n",
            ));
        }
        for (heading, items) in [
            (
                text("この端末に残したもの", "Kept on this device"),
                &self.retained,
            ),
            (
                text("確認できなかったもの", "Could not verify"),
                &self.unverified,
            ),
        ] {
            if items.is_empty() {
                continue;
            }
            let _ = writeln!(body, "\n{heading}");
            for item in items {
                let label = match item.kind {
                    "notes" => text("メモのフォルダ", "Notes"),
                    "archive" => text("退避した登録", "Archived registrations"),
                    "recovery_key" => text("同期キーの控え", "Recovery file"),
                    "history" => text("履歴・設定", "History and settings"),
                    "local_key" => text("端末用キー", "Local key"),
                    "vault_key" => text("Vault キー", "Vault key"),
                    "watch_key" => text("自動記録の鍵", "Watch key"),
                    "cache" => text("キャッシュ", "Cache"),
                    _ => text("管理フォルダ", "Data directory"),
                };
                let path = item.path.as_deref().map(display).unwrap_or_default();
                let reason = match item.reason {
                    Some("not_found") => {
                        text(" (登録先に見つかりません)", " (missing at registered path)")
                    }
                    Some("registration_unavailable") => {
                        text(" (登録情報を読めません)", " (registration unavailable)")
                    }
                    Some(_) => text(" (読み取り不可)", " (unreadable)"),
                    None => "",
                };
                let _ = writeln!(body, "  {label}  {path}{reason}");
            }
        }
    }
}
