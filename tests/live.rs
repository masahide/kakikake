//! Windows CLI による実ファイルの試験。同期先はテスト専用のローカル bare のみ。
#![cfg(windows)]

#[path = "live/git.rs"]
mod git;
#[path = "live/local.rs"]
mod local;
#[path = "live/resolve.rs"]
mod resolve;
#[path = "live/scope.rs"]
mod scope;
#[path = "live/support.rs"]
mod support;
#[path = "live/watch.rs"]
mod watch;
