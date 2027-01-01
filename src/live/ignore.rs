//! 作業フォルダごとの記録対象。ルールは端末上のファイルから読む。
use super::{Error, Result, fs};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::{io::ErrorKind, path::Path};

pub(super) const FILE: &str = ".kakikakeignore";
pub(super) const DIRECTORIES: &[&str] = &[
    "__MACOSX",
    "$RECYCLE.BIN",
    "System Volume Information",
    "node_modules",
    "__pycache__",
];
pub(super) const FILES: &[&str] = &["Thumbs.db", "ehthumbs.db", "desktop.ini"];

#[derive(Default)]
pub struct Rules {
    matcher: Option<Gitignore>,
    sync_file: bool,
}

impl Rules {
    pub fn custom_count(&self) -> usize {
        self.matcher.as_ref().map_or(0, Gitignore::len)
    }

    pub(super) fn needs_shared_file(&self) -> bool {
        self.sync_file && self.matcher.is_none()
    }

    pub fn load(root: &Path, sync_file: bool) -> Result<Self> {
        // 通常の原本と同じくリンクをたどらず、読めない設定を「指定なし」と扱わない。
        let bytes = match fs::read(root, FILE) {
            Ok(snapshot) => snapshot.bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(Self {
                    matcher: None,
                    sync_file,
                });
            }
            Err(_) => return Err(Error::IgnoreFile),
        };
        Ok(Self {
            matcher: Some(Self::parse(&bytes)?),
            sync_file,
        })
    }

    fn parse(bytes: &[u8]) -> Result<Gitignore> {
        let text = std::str::from_utf8(bytes).map_err(|_| Error::IgnoreFile)?;
        let text = text.trim_start_matches('\u{feff}');
        if text.len() > 256 * 1024 || text.contains('\0') {
            return Err(Error::IgnoreFile);
        }
        let mut builder = GitignoreBuilder::new("");
        builder
            .case_insensitive(true)
            .map_err(|_| Error::IgnoreFile)?;
        builder.allow_unclosed_class(false);
        for (n, line) in text.lines().enumerate() {
            if n >= 4096 {
                return Err(Error::IgnoreFile);
            }
            builder
                .add_line(None, line)
                .map_err(|_| Error::IgnoreFile)?;
        }
        builder.build().map_err(|_| Error::IgnoreFile)
    }

    pub(super) fn validate_file(path: &str, bytes: &[u8]) -> Result<()> {
        if path == FILE {
            Self::parse(bytes)?;
        }
        Ok(())
    }

    /// 走査中は親が対象であることが確定済み。無視するディレクトリには入らない。
    fn entry(&self, path: &str, dir: bool) -> bool {
        if !dir && path == FILE {
            return !self.sync_file;
        }
        let name = path.rsplit('/').next().unwrap_or_default();
        let vscode = dir && is_vscode(name);
        // .vscode 以外の隠し項目と一時ファイルは、例外パターンでも記録しない。
        if (name.starts_with('.') && !vscode)
            || (!dir && (name.starts_with('~') || name.ends_with('~')))
        {
            return true;
        }
        if let Some(matcher) = &self.matcher {
            let result = matcher.matched(path, dir);
            if !result.is_none() {
                return result.is_ignore();
            }
        }
        let defaults = if dir { DIRECTORIES } else { FILES };
        vscode || defaults.iter().any(|s| name.eq_ignore_ascii_case(s))
    }

    /// 単独の通知や同期では、走査と同じ順で親の除外も適用する。
    pub fn ignored(&self, path: &str) -> bool {
        path.match_indices('/')
            .any(|(i, _)| self.entry(&path[..i], true))
            || self.entry(path, false)
    }

    pub fn require_tracked(&self, path: &str) -> Result<()> {
        if self.ignored(path) {
            return Err(Error::Ignored);
        }
        Ok(())
    }

    pub fn list(&self, root: &Path) -> std::io::Result<fs::Listing> {
        fs::list_filtered(root, |path, dir| self.entry(path, dir))
    }
}

pub(super) fn is_vscode(name: &str) -> bool {
    name.eq_ignore_ascii_case(".vscode")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_paths_and_walks_apply_the_same_parent_and_file_rules() {
        let rules = Rules {
            matcher: Some(Rules::parse(
                "/出力/*\n!/出力/見本.md\ncache/\n!cache/keep.md\n!node_modules/\n!.git/\n!.hidden/\n*.log\n!keep.log\n".as_bytes(),
            ).unwrap()),
            ..Rules::default()
        };
        for (path, ignored) in [
            ("出力/見本.md", false),
            ("出力/sub/見本.md", true),
            ("sub/出力/a.md", false),
            ("sub/CACHE/keep.md", true),
            ("cache/keep.md", true),
            ("node_modules/README.md", false),
            (".git/a.md", true),
            ("sub/.hidden/a.md", true),
            ("logs/Keep.LOG", false),
            ("logs/other.LOG", true),
            ("__pycache__/a.md", true),
            ("__pycache__-copy/a.md", false),
            ("notes/~draft.md", true),
            ("backup/手元.md", false),
        ] {
            assert_eq!(rules.ignored(path), ignored, "{path}");
        }
    }

    #[test]
    fn malformed_or_excessive_rules_never_turn_into_an_empty_allow_list() {
        for text in [
            "bad\0.md",
            "[bad",
            &"#\n".repeat(4097),
            &"x".repeat(256 * 1024 + 1),
        ] {
            assert!(matches!(
                Rules::parse(text.as_bytes()),
                Err(Error::IgnoreFile)
            ));
        }
    }
}
