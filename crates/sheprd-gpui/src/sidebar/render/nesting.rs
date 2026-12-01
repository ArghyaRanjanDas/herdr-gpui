//! Where each listed workspace sits in the tree: its own guide, and whether
//! its parent's guide runs on past it to a later sibling. Depths come from
//! `visible_workspace_rows`: a linked worktree of a folder hub's child sits a
//! step under that child, so the hub's trunk has to pass through it.

use crate::sidebar::row::RowTree;

/// One row's guides: its own, and whether the trunk of the depth-1 row above
/// it carries on through it. Only a depth-2 row ever has the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) tree: RowTree,
    pub(super) passing: bool,
}

/// Each row's place, for rows at `depths` in display order. A row ends its
/// group when no later row at its own depth follows before a shallower one.
pub(super) fn places(depths: &[u8]) -> Vec<Place> {
    let mut places = Vec::with_capacity(depths.len());
    // Whether the depth-1 row the current depth-2 rows hang from has a later
    // sibling, so its trunk runs on past them.
    let mut parent_continues = false;
    for (position, &depth) in depths.iter().enumerate() {
        let tree = if depth == 0 {
            RowTree::None
        } else if closes(&depths[position + 1..], depth) {
            RowTree::LastChild
        } else {
            RowTree::Child
        };
        if depth <= 1 {
            parent_continues = tree == RowTree::Child;
        }
        places.push(Place {
            tree,
            passing: depth >= 2 && parent_continues,
        });
    }
    places
}

fn closes(after: &[u8], depth: u8) -> bool {
    after
        .iter()
        .find(|&&next| next <= depth)
        .is_none_or(|&next| next < depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trees(depths: &[u8]) -> Vec<(RowTree, bool)> {
        places(depths)
            .into_iter()
            .map(|place| (place.tree, place.passing))
            .collect()
    }

    #[test]
    fn a_plain_group_matches_the_two_level_tree() {
        assert_eq!(
            trees(&[0, 1, 1, 0]),
            [
                (RowTree::None, false),
                (RowTree::Child, false),
                (RowTree::LastChild, false),
                (RowTree::None, false),
            ]
        );
    }

    #[test]
    fn a_hub_childs_worktrees_nest_under_it_and_its_trunk_passes_them() {
        // code / ms-hub / two worktrees / sheprd / one worktree.
        assert_eq!(
            trees(&[0, 1, 2, 2, 1, 2]),
            [
                (RowTree::None, false),
                (RowTree::Child, false),
                (RowTree::Child, true),
                (RowTree::LastChild, true),
                (RowTree::LastChild, false),
                (RowTree::LastChild, false),
            ]
        );
    }
}
