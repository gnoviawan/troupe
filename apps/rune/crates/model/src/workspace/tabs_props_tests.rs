//! Property test for renaming an open file, from 5b65c4749 (#2776, #2817) (#3012, P1.2h).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::sample::{select, subsequence};

use super::tabs::rename_editor_tab;
use super::tree::leaves;
use super::*;
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::from("unused")
    }
}

const FILES: [&str; 4] = ["a", "b", "c", "d"];

fn editor(path: &str) -> Tab {
    Tab::Editor {
        id: format!("edit-{path}"),
        file_path: path.to_owned(),
    }
}

/// One pane: a non-empty set of open files and which one is active.
fn pane() -> impl Strategy<Value = (Vec<&'static str>, usize)> {
    subsequence(&FILES[..], 1..=FILES.len()).prop_flat_map(|files| {
        let n = files.len();
        (Just(files), 0..n)
    })
}

fn state(
    (left, left_active): (Vec<&str>, usize),
    (right, right_active): (Vec<&str>, usize),
) -> State {
    let leaf = |id: &str, files: &[&str], active: usize| {
        PaneNode::Leaf(Leaf {
            id: id.to_owned(),
            tabs: files.iter().map(|f| editor(f)).collect(),
            active_tab_id: Some(format!("edit-{}", files[active])),
        })
    };
    State {
        active_project_id: String::new(),
        parked_trees: BTreeMap::new(),
        tree: ProjectWorkspace {
            root: PaneNode::Split(Split {
                id: String::from("s1"),
                direction: Direction::Horizontal,
                children: vec![
                    leaf("p1", &left, left_active),
                    leaf("p2", &right, right_active),
                ],
                sizes: vec![50.0, 50.0],
            }),
            active_pane_id: String::from("p1"),
            fullscreen_pane_id: None,
            agent_launcher_pane_id: None,
            agent_browser_pane_id: None,
        },
    }
}

proptest! {
    /// From 5b65c4749 (#2776): a file open in two panes was renamed in one of them, and the
    /// other kept a tab for a path that no longer exists. After a rename, no tab names the old
    /// path; every pane that showed it shows the new path once; no pane holds a tab twice; and
    /// each pane's active tab is one of its own.
    #[test]
    fn a_rename_moves_the_file_in_every_pane_and_leaves_no_duplicates(left in pane(), right in pane(), from in select(&FILES[..]), to in select(&FILES[..])) {
        prop_assume!(from != to);
        let mut state = state(left.clone(), right.clone());
        let held_from: BTreeSet<String> = leaves(&state.tree.root)
            .iter()
            .filter(|leaf| leaf.tabs.iter().any(|t| t.id() == format!("edit-{from}")))
            .map(|leaf| leaf.id.clone())
            .collect();
        rename_editor_tab(&mut state, from, to, &mut NoIds);
        let from_id = format!("edit-{from}");
        let to_id = format!("edit-{to}");
        for leaf in leaves(&state.tree.root) {
            let ids: Vec<&str> = leaf.tabs.iter().map(|t| t.id()).collect();
            prop_assert!(!ids.contains(&from_id.as_str()), "pane {} still shows {}: {:?}", leaf.id, from, ids);
            let unique: BTreeSet<&str> = ids.iter().copied().collect();
            prop_assert_eq!(unique.len(), ids.len(), "pane {} holds a tab twice: {:?}", leaf.id, ids);
            if held_from.contains(&leaf.id) {
                prop_assert!(ids.contains(&to_id.as_str()), "pane {} lost the renamed file: {:?}", leaf.id, ids);
            }
            if let Some(active) = &leaf.active_tab_id {
                prop_assert!(ids.contains(&active.as_str()), "pane {}'s active tab {} isn't in it: {:?}", leaf.id, active, ids);
            }
        }
    }
}
