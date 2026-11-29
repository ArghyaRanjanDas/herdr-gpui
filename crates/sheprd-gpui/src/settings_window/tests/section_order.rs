//! The 10-pane sidebar starts with General, runs cluster by cluster, and owns
//! every addressable Settings section.
use super::*;

#[test]
fn panes_run_cluster_by_cluster_and_own_every_section() {
    assert_eq!(Pane::ALL.first(), Some(&Pane::General));
    assert_eq!(Pane::General.nav_item(), 0);
    let clusters: Vec<_> = Pane::ALL.iter().map(|pane| pane.cluster()).collect();
    let mut sorted = clusters.clone();
    sorted.sort();
    assert_eq!(clusters, sorted);
    for &section in Section::ALL {
        assert!(
            Pane::ALL.contains(&section.pane()),
            "{section:?} maps to a pane outside Pane::ALL"
        );
    }
    let mut prev_item = None;
    for &pane in Pane::ALL {
        let item = pane.nav_item();
        if let Some(prev) = prev_item {
            assert!(item > prev, "{pane:?} nav_item must increase");
        }
        prev_item = Some(item);
    }
}
