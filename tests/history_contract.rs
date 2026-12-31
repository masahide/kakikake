//! 4つのバージョンのすべての親子関係と閲覧方針を、辺を直接調べた結果と照合する。
use std::collections::BTreeSet;

use kakikake::history::{History, ParentEdge, Version, VersionId};
use kakikake::policy::ScanState;

#[test]
fn filtering_must_never_make_an_ancestor_current() {
    // 親から子の順。IDの昇順や降順にはしない。
    let ids = [97, 45, 152, 11].map(|byte| VersionId([byte; 16]));
    const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (1, 2), (0, 3), (1, 3), (2, 3)];
    let edges = [None, Some(ParentEdge::Direct), Some(ParentEdge::Gap)];
    let policies = [
        ScanState::Allowed,
        ScanState::Pending,
        ScanState::Held,
        ScanState::Failed,
    ];

    // 子のないバージョンは閲覧方針で変わらない。先にすべての辺から決める。
    for mut graph in 0..edges.len().pow(EDGES.len() as u32) {
        let links = EDGES.map(|(p, c)| {
            let edge = edges[graph % edges.len()];
            graph /= edges.len();
            (ids[p], ids[c], edge)
        });
        let heads: BTreeSet<_> = ids
            .into_iter()
            .filter(|id| !links.iter().any(|(p, _, edge)| p == id && edge.is_some()))
            .collect();
        for mut settings in 0..policies.len().pow(ids.len() as u32) {
            let mut allowed = BTreeSet::new();
            let versions = ids.map(|id| {
                let policy = policies[settings % policies.len()];
                settings /= policies.len();
                if policy == ScanState::Allowed {
                    allowed.insert(id);
                }
                let parents = links
                    .iter()
                    .filter(|(_, child, _)| *child == id)
                    .filter_map(|(p, _, edge)| edge.map(|edge| (*p, edge)))
                    .collect();
                Version {
                    id,
                    parents,
                    policy,
                }
            });
            let history = History::new(versions).unwrap();
            assert_eq!(history.heads(), &heads);
            assert_eq!(
                history.visible_heads().collect::<BTreeSet<_>>(),
                &heads & &allowed
            );
            for (p, c, edge) in links {
                let both = allowed.contains(&p) && allowed.contains(&c);
                assert_eq!(history.check_comparison(p, c).is_ok(), both);
                assert_eq!(history.check_comparison(c, p).is_ok(), both);
                assert_eq!(
                    history.can_excerpt(p, c),
                    both && edge == Some(ParentEdge::Direct)
                );
                assert!(!history.can_excerpt(c, p));
            }
        }
    }
}
