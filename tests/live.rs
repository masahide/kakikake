//! 各 OS の実行ファイルで確認する。同期先はテスト専用のローカル bare のみ。
#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

#[path = "live/git.rs"]
mod git;
#[path = "live/github.rs"]
mod github;
#[path = "live/ignore.rs"]
mod ignore;
#[path = "live/lifecycle.rs"]
mod lifecycle;
#[path = "live/local.rs"]
mod local;
#[path = "live/op.rs"]
mod op;
#[path = "live/output_boundaries.rs"]
mod output_boundaries;
#[path = "live/packs.rs"]
mod packs;
#[path = "live/quarantine.rs"]
mod quarantine;
#[path = "live/read.rs"]
mod read;
#[path = "live/recovery.rs"]
mod recovery;
#[path = "live/replacement.rs"]
mod replacement;
#[path = "live/replacement_safety.rs"]
mod replacement_safety;
#[path = "live/resolve.rs"]
mod resolve;
#[path = "live/retention.rs"]
mod retention;
#[path = "live/scope.rs"]
mod scope;
#[path = "live/selection.rs"]
mod selection;
#[path = "live/support.rs"]
mod support;
#[path = "live/watch.rs"]
mod watch;
