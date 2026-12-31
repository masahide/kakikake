use std::collections::{BTreeMap, BTreeSet};

use crate::policy::{ReadError, ScanState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VersionId(pub [u8; 16]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentEdge {
    Direct,
    /// 途中のバージョンが抜けている。祖先の判定には使えるが、変更箇所は抜粋できない。
    Gap,
}

pub struct Version {
    pub id: VersionId,
    pub parents: BTreeMap<VersionId, ParentEdge>,
    pub policy: ScanState,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HistoryError {
    DuplicateVersion,
    MissingParent,
}

/// 1ファイルについて、このPCで把握した履歴と閲覧方針のスナップショット。
#[derive(Default)]
pub struct History {
    versions: BTreeMap<VersionId, Version>,
    heads: BTreeSet<VersionId>,
    order: Vec<VersionId>,
    branched: BTreeSet<VersionId>,
}

impl History {
    /// 同じファイルのバージョンを親から子の順に受け取る。IDの重複や未登録の親は拒否する。
    pub fn new(versions: impl IntoIterator<Item = Version>) -> Result<Self, HistoryError> {
        let mut history = Self::default();
        for version in versions {
            history.insert(version)?;
        }
        Ok(history)
    }

    pub(crate) fn insert(&mut self, version: Version) -> Result<(), HistoryError> {
        if self.versions.contains_key(&version.id) {
            return Err(HistoryError::DuplicateVersion);
        }
        // 親を一つでも確認できない場合は、既存の候補を変更しない。
        if version
            .parents
            .keys()
            .any(|p| !self.versions.contains_key(p))
        {
            return Err(HistoryError::MissingParent);
        }
        for parent in version.parents.keys() {
            // 登録済みの親がすでに候補でなければ、別の子が存在する。
            if !self.heads.remove(parent) {
                self.branched.insert(*parent);
            }
        }
        self.order.push(version.id);
        self.heads.insert(version.id);
        self.versions.insert(version.id, version);
        Ok(())
    }

    pub(crate) fn parents(&self, id: VersionId) -> impl Iterator<Item = VersionId> + '_ {
        self.versions[&id].parents.keys().copied()
    }

    /// IDや時刻にかかわらず、すべての親が子より先に現れる。
    pub(crate) fn in_order(&self) -> &[VersionId] {
        &self.order
    }

    pub(crate) fn direct_parents(&self, id: VersionId) -> impl Iterator<Item = VersionId> + '_ {
        self.versions[&id]
            .parents
            .iter()
            .filter_map(|(&parent, &edge)| (edge == ParentEdge::Direct).then_some(parent))
    }

    /// 非表示や対象外の枝も含め、分岐・マージ・欠落のない1対1の辺に限る。
    pub(crate) fn linear_parent(&self, id: VersionId) -> Option<VersionId> {
        let parents = &self.versions[&id].parents;
        let (&parent, &edge) = parents.first_key_value()?;
        (parents.len() == 1 && edge == ParentEdge::Direct && !self.branched.contains(&parent))
            .then_some(parent)
    }

    pub(crate) fn children(&self, id: VersionId) -> impl Iterator<Item = VersionId> + '_ {
        self.versions
            .values()
            .filter(move |v| v.parents.contains_key(&id))
            .map(|v| v.id)
    }

    pub(crate) fn set_policy(&mut self, id: VersionId, policy: ScanState) -> Result<(), ReadError> {
        let version = self
            .versions
            .get_mut(&id)
            .ok_or(ReadError::UnknownVersion)?;
        // 検出済みの原文は保留のまま残し、修正後の原文は別のIDで判定する。
        if version.policy == ScanState::Held && policy != ScanState::Held {
            return Err(ReadError::Held);
        }
        version.policy = policy;
        Ok(())
    }

    /// 非表示のバージョンを含む内部の現在候補。表示用には [Self::visible_heads] を使う。
    pub fn heads(&self) -> &BTreeSet<VersionId> {
        &self.heads
    }

    /// 親子関係だけで判定した競合。原文の一致と代表IDはReaderが判定する。
    pub fn is_conflicted(&self) -> bool {
        self.heads.len() > 1
    }

    pub fn visible_heads(&self) -> impl Iterator<Item = VersionId> + '_ {
        self.heads
            .iter()
            .copied()
            .filter(|&id| self.check_read(id).is_ok())
    }

    pub fn check_read(&self, id: VersionId) -> Result<(), ReadError> {
        self.versions
            .get(&id)
            .ok_or(ReadError::UnknownVersion)?
            .policy
            .check_read()
    }

    /// 明示指定した2つのバージョンの原文を両方とも比較に使えるかを調べる。
    pub fn check_comparison(&self, left: VersionId, right: VersionId) -> Result<(), ReadError> {
        self.check_read(left)?;
        self.check_read(right)
    }

    /// 親から子への直接の変更として抜粋できるかを調べる。
    pub fn can_excerpt(&self, parent: VersionId, child: VersionId) -> bool {
        let edge = self
            .versions
            .get(&child)
            .and_then(|v| v.parents.get(&parent));
        edge == Some(&ParentEdge::Direct) && self.check_comparison(parent, child).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ParentEdge::{Direct, Gap};
    use ScanState::{Allowed, Held, Pending};

    // 親 A のIDを子 S1 より大きくして、ID順と親子関係を区別する。
    const A: VersionId = VersionId([3; 16]);
    const S1: VersionId = VersionId([1; 16]);
    const S2: VersionId = VersionId([4; 16]);
    const B: VersionId = VersionId([2; 16]);

    fn version(
        id: VersionId,
        policy: ScanState,
        parents: impl IntoIterator<Item = (VersionId, ParentEdge)>,
    ) -> Version {
        Version {
            id,
            policy,
            parents: parents.into_iter().collect(),
        }
    }

    fn pair(policy: ScanState) -> History {
        History::new([version(A, Allowed, []), version(S1, policy, [(A, Direct)])]).unwrap()
    }

    #[test]
    fn a_readable_child_replaces_parent_and_allows_diff() {
        let history = pair(Allowed);
        assert_eq!(history.heads(), &BTreeSet::from([S1]));
        assert!(!history.is_conflicted());
        assert_eq!(history.visible_heads().collect::<Vec<_>>(), [S1]);
        assert_eq!(history.check_read(A), Ok(()));
        assert_eq!(history.check_read(S1), Ok(()));
        assert_eq!(history.check_comparison(A, S1), Ok(()));
        assert!(history.can_excerpt(A, S1));
        assert!(!history.can_excerpt(S1, A));
    }

    fn assert_hidden_child(policy: ScanState, reason: ReadError) {
        let history = pair(policy);
        assert_eq!(history.check_read(S1), Err(reason));
        assert_eq!(history.heads(), &BTreeSet::from([S1]));
        assert!(!history.is_conflicted());
        assert_eq!(history.visible_heads().next(), None);
        assert_eq!(history.check_read(A), Ok(()));
        assert_eq!(history.check_comparison(A, S1), Err(reason));
        assert_eq!(history.check_comparison(S1, A), Err(reason));
        assert!(!history.can_excerpt(A, S1));
    }

    #[test]
    fn b1_pending_child_does_not_promote_parent() {
        assert_hidden_child(Pending, ReadError::Pending);
    }

    #[test]
    fn b2_held_child_does_not_promote_parent() {
        assert_hidden_child(Held, ReadError::Held);
    }

    #[test]
    fn c_correction_does_not_make_held_parent_or_its_diff_readable() {
        let history = History::new([
            version(A, Allowed, []),
            version(S1, Held, [(A, Direct)]),
            version(S2, Allowed, [(S1, Direct)]),
        ])
        .unwrap();
        assert_eq!(history.check_read(S2), Ok(()));
        assert_eq!(history.heads(), &BTreeSet::from([S2]));
        assert_eq!(history.visible_heads().collect::<Vec<_>>(), [S2]);
        assert_eq!(history.check_read(S1), Err(ReadError::Held));
        assert_eq!(history.check_comparison(S1, S2), Err(ReadError::Held));
        assert_eq!(history.check_comparison(S2, S1), Err(ReadError::Held));
        assert!(!history.can_excerpt(S1, S2));
        assert_eq!(history.check_read(A), Ok(()));
        assert!(!history.can_excerpt(A, S2));
    }

    #[test]
    fn d_hidden_branch_still_conflicts_in_either_registration_order() {
        for [first, second] in [[S1, B], [B, S1]] {
            let branch = |id| version(id, if id == S1 { Held } else { Allowed }, [(A, Direct)]);
            let history =
                History::new([version(A, Allowed, []), branch(first), branch(second)]).unwrap();
            assert!(history.is_conflicted());
            assert_eq!(history.heads(), &BTreeSet::from([S1, B]));
            assert_eq!(history.visible_heads().collect::<Vec<_>>(), [B]);
            assert_eq!(history.check_read(S1), Err(ReadError::Held));
            assert_eq!(history.check_comparison(S1, B), Err(ReadError::Held));
            assert_eq!(history.check_comparison(B, S1), Err(ReadError::Held));
            assert!(!history.can_excerpt(A, S1));
            assert!(history.can_excerpt(A, B));
        }
    }

    #[test]
    fn excerpt_requires_a_direct_edge_for_the_specific_parent() {
        let history = History::new([
            version(A, Allowed, []),
            version(B, Allowed, []),
            version(S2, Allowed, [(A, Gap), (B, Direct)]),
        ])
        .unwrap();
        assert_eq!(history.heads(), &BTreeSet::from([S2]));
        assert!(!history.can_excerpt(A, S2));
        assert!(history.can_excerpt(B, S2));
    }

    #[test]
    fn invalid_history_cannot_replace_a_known_version_or_skip_a_parent() {
        assert!(matches!(
            History::new([version(A, Held, []), version(A, Allowed, [])]),
            Err(HistoryError::DuplicateVersion)
        ));
        assert!(matches!(
            History::new([version(S1, Allowed, [(A, Direct)])]),
            Err(HistoryError::MissingParent)
        ));
    }

    #[test]
    fn unknown_version_cannot_be_read_or_compared() {
        let history = pair(Allowed);
        assert_eq!(history.check_read(B), Err(ReadError::UnknownVersion));
        assert_eq!(
            history.check_comparison(A, B),
            Err(ReadError::UnknownVersion)
        );
        assert!(!history.can_excerpt(A, B));
    }
}
