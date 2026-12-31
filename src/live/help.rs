//! 登録や履歴データベースの読み込みを行わずに、選んだコマンドの使い方を返す。
mod en;
mod ja;

use crate::cli::i18n::text;

pub(super) fn usage(command: &str) -> &'static str {
    match command {
        "setup" => text(ja::SETUP, en::SETUP),
        "vault" => text(ja::VAULT, en::VAULT),
        "watch" => text(ja::WATCH, en::WATCH),
        "replacement" => text(ja::REPLACEMENT, en::REPLACEMENT),
        "sync" => text(ja::SYNC, en::SYNC),
        "scan" => text(ja::SCAN, en::SCAN),
        "status" => text(ja::STATUS, en::STATUS),
        "log" => text(ja::LOG, en::LOG),
        "search" => text(ja::SEARCH, en::SEARCH),
        "show" => text(ja::SHOW, en::SHOW),
        "add" => text(ja::ADD, en::ADD),
        "backup" => text(ja::BACKUP, en::BACKUP),
        "restore" => text(ja::RESTORE, en::RESTORE),
        _ => text(include_str!("help-ja.txt"), include_str!("help.txt")),
    }
}
