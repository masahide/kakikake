//! Kakikake の履歴、閲覧、同期を扱うライブラリ。

pub mod history;
pub mod policy;
pub mod query;

// 設計書のコード例も cargo test で検証し、公開APIの文書からは除く。
#[cfg(doctest)]
#[doc = include_str!("../docs/design/rust-design.md")]
mod rust_design {}
