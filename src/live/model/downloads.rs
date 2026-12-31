use super::State;
use std::collections::{BTreeMap, BTreeSet};

impl State {
    /// 同期範囲外の未ダウンロードのバージョンと、そのバージョンがないと履歴データベースへ登録できない子孫。
    /// 到着順や ID の大小に依存せず、取得済みの親は再取得しない。
    pub fn blocked_downloads(&self) -> BTreeSet<String> {
        let awaiting = &self.sync.awaiting;
        let mut children = BTreeMap::<&str, Vec<&str>>::new();
        let mut pending = Vec::new();
        for (id, h) in awaiting {
            if !self.in_scope(&h.path) {
                pending.push(id.as_str());
            }
            for parent in h.parents.keys() {
                if awaiting.contains_key(parent) {
                    children.entry(parent).or_default().push(id);
                }
            }
        }
        let mut blocked = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if blocked.insert(id.to_owned())
                && let Some(next) = children.remove(id)
            {
                pending.extend(next);
            }
        }
        blocked
    }
}
