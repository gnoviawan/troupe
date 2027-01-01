use std::collections::BTreeMap;

use super::tree::leaves;
use super::*;
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::from("unused")
    }
}

fn editor(path: &str) -> Tab {
    Tab::Editor {
        id: format!("edit-{path}"),
        file_path: path.to_owned(),
    }
}

fn leaf(id: &str, tabs: Vec<Tab>, active: &str) -> PaneNode {
    PaneNode::Leaf(Leaf {
        id: id.to_owned(),
        tabs,
        active_tab_id: Some(active.to_owned()),
    })
}

fn two_pane_state(children: Vec<PaneNode>, active_pane: &str) -> State {
    State {
        active_project_id: String::new(),
        parked_trees: BTreeMap::new(),
        tree: ProjectWorkspace {
            root: PaneNode::Split(Split {
                id: String::from("s1"),
                direction: Direction::Horizontal,
                children,
                sizes: vec![50.0, 50.0],
            }),
            active_pane_id: active_pane.to_owned(),
            fullscreen_pane_id: None,
            agent_launcher_pane_id: None,
            agent_browser_pane_id: None,
        },
    }
}

#[test]
fn renames_the_tab_in_every_pane_holding_the_file() {
    let mut state = two_pane_state(
        vec![
            leaf(
                "pane-a",
                vec![editor("/p/a.ts"), editor("/p/b.ts")],
                "edit-/p/b.ts",
            ),
            leaf(
                "pane-b",
                vec![editor("/p/a.ts"), editor("/p/c.ts")],
                "edit-/p/a.ts",
            ),
        ],
        "pane-a",
    );

    step(
        &mut state,
        Event::RenameEditorTab(String::from("/p/a.ts"), String::from("/p/renamed.ts")),
        &mut NoIds,
    );

    let panes = leaves(&state.tree.root);
    assert_eq!(
        panes[0].tabs,
        vec![editor("/p/renamed.ts"), editor("/p/b.ts")]
    );
    assert_eq!(panes[0].active_tab_id.as_deref(), Some("edit-/p/b.ts"));
    assert_eq!(
        panes[1].tabs,
        vec![editor("/p/renamed.ts"), editor("/p/c.ts")]
    );
    assert_eq!(panes[1].active_tab_id.as_deref(), Some("edit-/p/renamed.ts"));
    assert_eq!(state.tree.active_pane_id, "pane-a");
}

#[test]
fn replaces_a_destination_tab_and_renames_every_pane_holding_the_source() {
    let mut state = two_pane_state(
        vec![
            leaf("pane-a", vec![editor("/p/a.ts")], "edit-/p/a.ts"),
            leaf(
                "pane-b",
                vec![editor("/p/a.ts"), editor("/p/c.ts")],
                "edit-/p/c.ts",
            ),
        ],
        "pane-a",
    );

    step(
        &mut state,
        Event::RenameEditorTab(String::from("/p/a.ts"), String::from("/p/c.ts")),
        &mut NoIds,
    );

    let panes = leaves(&state.tree.root);
    assert_eq!(panes.len(), 2);
    assert_eq!(panes[0].tabs, vec![editor("/p/c.ts")]);
    assert_eq!(panes[0].active_tab_id.as_deref(), Some("edit-/p/c.ts"));
    assert_eq!(panes[1].tabs, vec![editor("/p/c.ts")]);
    assert_eq!(panes[1].active_tab_id.as_deref(), Some("edit-/p/c.ts"));
}

#[test]
fn drops_a_destination_tab_in_every_pane_holding_it() {
    let mut state = two_pane_state(
        vec![
            leaf(
                "pane-a",
                vec![editor("/p/a.ts"), editor("/p/c.ts")],
                "edit-/p/a.ts",
            ),
            leaf(
                "pane-b",
                vec![editor("/p/a.ts"), editor("/p/c.ts")],
                "edit-/p/c.ts",
            ),
        ],
        "pane-b",
    );

    step(
        &mut state,
        Event::RenameEditorTab(String::from("/p/a.ts"), String::from("/p/c.ts")),
        &mut NoIds,
    );

    let panes = leaves(&state.tree.root);
    assert_eq!(panes.len(), 2);
    // Each pane held a.ts and c.ts: one c.ts per pane, never two.
    assert_eq!(panes[0].tabs, vec![editor("/p/c.ts")]);
    assert_eq!(panes[0].active_tab_id.as_deref(), Some("edit-/p/c.ts"));
    assert_eq!(panes[1].tabs, vec![editor("/p/c.ts")]);
    assert_eq!(panes[1].active_tab_id.as_deref(), Some("edit-/p/c.ts"));
    assert_eq!(state.tree.active_pane_id, "pane-b");
}

#[test]
fn ignores_a_path_with_no_open_tab() {
    let mut state = two_pane_state(
        vec![
            leaf("pane-a", vec![editor("/p/a.ts")], "edit-/p/a.ts"),
            leaf("pane-b", vec![editor("/p/b.ts")], "edit-/p/b.ts"),
        ],
        "pane-a",
    );
    let before = state.tree.root.clone();

    step(
        &mut state,
        Event::RenameEditorTab(String::from("/p/missing.ts"), String::from("/p/other.ts")),
        &mut NoIds,
    );

    assert_eq!(state.tree.root, before);
}

/// An agent can close a pane while the user drags a divider. The sizes of the old row would leave one pane without a size.
#[test]
fn a_divider_released_after_its_row_changed_keeps_the_rows_own_sizes() {
    let mut state = two_pane_state(vec![leaf("pane-a", vec![editor("a")], "edit-a"), leaf("pane-b", vec![editor("b")], "edit-b")], "pane-a");
    let sizes = |state: &State| find_split(&state.tree.root, "s1").expect("the split").sizes.clone();
    step(&mut state, Event::UpdatePaneSizes("s1".into(), vec![20.0, 30.0, 50.0], None), &mut NoIds);
    assert_eq!(sizes(&state), [50.0, 50.0], "three sizes for two panes");
    step(&mut state, Event::UpdatePaneSizes("s1".into(), vec![20.0, 80.0], None), &mut NoIds);
    assert_eq!(sizes(&state), [20.0, 80.0]);
}

fn chat(session: &str) -> Tab {
    Tab::AgentChat { id: format!("chat-{session}"), session_id: session.to_owned(), mount_key: Some(format!("chat-{session}")) }
}

/// A chat went on under another session, which is open in a second pane already. It must not show in both: closing one would
/// leave the user with a copy, and a close from outside would take the wrong one.
#[test]
fn a_chat_that_goes_on_as_one_open_in_another_pane_is_shown_once() {
    let old = || leaf("pane-a", vec![editor("a"), chat("old")], "edit-a");
    let remap_from = |active: &str, right: PaneNode, fullscreen: Option<&str>| {
        let mut state = two_pane_state(vec![old(), right], active);
        state.tree.fullscreen_pane_id = fullscreen.map(str::to_owned);
        step(&mut state, Event::RemapAgentChatSession("old".into(), "new".into(), None), &mut NoIds);
        state.tree
    };
    let remap = |right, fullscreen| remap_from("pane-b", right, fullscreen);
    // The tab of the old session stays, with what the user typed in it.
    let moved = Tab::AgentChat { id: "chat-new".into(), session_id: "new".into(), mount_key: Some("chat-old".into()) };

    let tree = remap(leaf("pane-b", vec![chat("new"), editor("b")], "chat-new"), None);
    let panes = leaves(&tree.root);
    assert_eq!(panes[0].tabs, [editor("a"), moved.clone()]);
    assert_eq!((&panes[1].tabs, panes[1].active_tab_id.as_deref()), (&vec![editor("b")], Some("edit-b")));
    assert_eq!(panes[0].active_tab_id.as_deref(), Some("chat-new"), "the user looked at it, and still does");

    // The same in fullscreen, whose pane has another tab left.
    let tree = remap(leaf("pane-b", vec![chat("new"), editor("b")], "chat-new"), Some("pane-b"));
    assert_eq!((tree.active_pane_id.as_str(), &tree.fullscreen_pane_id), ("pane-a", &None));

    // Another tab in front, or another pane in use: what the user sees stays.
    for (active, front) in [("pane-b", "edit-b"), ("pane-a", "chat-new")] {
        let tree = remap_from(active, leaf("pane-b", vec![chat("new"), editor("b")], front), None);
        assert_eq!(leaves(&tree.root)[0].active_tab_id.as_deref(), Some("edit-a"), "{active} {front}");
    }

    // A pane that held nothing else closes, and fullscreen ends with it.
    let tree = remap(leaf("pane-b", vec![chat("new")], "chat-new"), Some("pane-b"));
    let panes = leaves(&tree.root);
    assert_eq!(panes.len(), 1);
    assert_eq!(panes[0].tabs, [editor("a"), moved]);
    assert_eq!((tree.active_pane_id.as_str(), tree.fullscreen_pane_id), ("pane-a", None));

    // Both in one pane: the one in front stays in front.
    let both = leaf("pane-a", vec![chat("new"), editor("a"), chat("old")], "chat-new");
    let mut state = two_pane_state(vec![both, leaf("pane-b", vec![editor("b")], "edit-b")], "pane-a");
    step(&mut state, Event::RemapAgentChatSession("old".into(), "new".into(), None), &mut NoIds);
    let panes = leaves(&state.tree.root);
    assert_eq!((panes[0].tabs.len(), panes[0].active_tab_id.as_deref()), (2, Some("chat-new")));
}
