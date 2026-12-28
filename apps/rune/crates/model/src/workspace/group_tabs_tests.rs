use super::*;
use crate::persistence::{record, Files};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        String::from("unused")
    }
}

fn editor(path: &str) -> Tab {
    Tab::Editor {
        id: editor_tab_id(path),
        file_path: path.to_owned(),
    }
}

fn group(id: &str) -> Tab {
    Tab::CrewGroup {
        id: format!("crew-group-{id}"),
        group_id: id.to_owned(),
    }
}

fn leaf(id: &str, tabs: Vec<Tab>, active: usize) -> PaneNode {
    let active_tab_id = tabs.get(active).map(|tab| tab.id().to_owned());
    PaneNode::Leaf(Leaf {
        id: id.to_owned(),
        tabs,
        active_tab_id,
    })
}

/// Two panes side by side, the left one active.
fn panes(left: PaneNode, right: PaneNode) -> State {
    let mut state = State::new(&mut NoIds);
    state.tree.root = PaneNode::Split(Split {
        id: "s1".into(),
        direction: Direction::Horizontal,
        children: vec![left, right],
        sizes: vec![50.0, 50.0],
    });
    state.tree.active_pane_id = "left".into();
    state
}

fn tabs(state: &State, pane: &str) -> (Vec<String>, Option<String>) {
    let leaf = find_leaf(&state.tree.root, pane).expect("the pane");
    (
        leaf.tabs.iter().map(|tab| tab.id().to_owned()).collect(),
        leaf.active_tab_id.clone(),
    )
}

fn send(state: &mut State, event: Event) {
    step(state, event, &mut NoIds);
}

#[test]
fn a_group_has_one_tab_and_a_second_press_shows_it() {
    let mut state = panes(
        leaf("left", vec![editor("/a")], 0),
        leaf("right", vec![editor("/b")], 0),
    );
    send(
        &mut state,
        Event::AddCrewGroupTab("shop".into(), Some("right".into())),
    );
    send(
        &mut state,
        Event::SetActiveTab("right".into(), editor_tab_id("/b")),
    );
    send(&mut state, Event::SetActivePane("left".into()));
    state.tree.fullscreen_pane_id = Some("left".into());
    send(&mut state, Event::AddCrewGroupTab("shop".into(), None));
    assert_eq!(
        tabs(&state, "left").0,
        [editor_tab_id("/a")],
        "no second tab"
    );
    let (right, active) = tabs(&state, "right");
    assert_eq!(right, [editor_tab_id("/b"), "crew-group-shop".to_owned()]);
    assert_eq!(active.as_deref(), Some("crew-group-shop"));
    assert_eq!(
        (
            state.tree.active_pane_id.as_str(),
            state.tree.fullscreen_pane_id.as_deref()
        ),
        ("right", None)
    );
}

#[test]
fn group_tabs_come_back_where_they_stood() {
    let open = panes(
        leaf("left", vec![group("shop"), editor("/a"), group("month")], 1),
        leaf("right", vec![editor("/b"), group("launch")], 1),
    );
    let places = group_places(&open.tree.root);
    let mut state = panes(
        leaf("left", vec![editor("/a")], 0),
        leaf("right", vec![editor("/b")], 0),
    );
    send(&mut state, Event::RestoreCrewGroupTabs(places.clone()));
    assert_eq!(state.tree.root, open.tree.root);
    assert_eq!(state.tree.active_pane_id, "left");
    send(&mut state, Event::RestoreCrewGroupTabs(places));
    assert_eq!(state.tree.root, open.tree.root, "twice is as once");
}

#[test]
fn a_group_whose_pane_is_gone_goes_to_the_active_pane_behind_its_tab() {
    let place = |group: &str, pane: &str, at| GroupPlace {
        group: group.into(),
        pane: pane.into(),
        at,
        active: true,
    };
    let mut state = panes(
        leaf("left", vec![editor("/a")], 0),
        leaf("right", vec![editor("/b")], 0),
    );
    send(
        &mut state,
        Event::RestoreCrewGroupTabs(vec![place("shop", "gone", 9), place("month", "right", 9)]),
    );
    assert_eq!(
        tabs(&state, "left"),
        (
            vec![editor_tab_id("/a"), "crew-group-shop".into()],
            Some(editor_tab_id("/a"))
        )
    );
    assert_eq!(
        tabs(&state, "right"),
        (
            vec![editor_tab_id("/b"), "crew-group-month".into()],
            Some("crew-group-month".into())
        )
    );
    // An empty pane shows what it gets.
    let mut state = panes(
        leaf("left", vec![], 0),
        leaf("right", vec![editor("/b")], 0),
    );
    send(
        &mut state,
        Event::RestoreCrewGroupTabs(vec![place("shop", "gone", 0)]),
    );
    assert_eq!(tabs(&state, "left").1.as_deref(), Some("crew-group-shop"));
}

#[test]
fn the_shared_record_says_nothing_of_groups() {
    let state = panes(
        leaf("left", vec![editor("/a"), group("shop")], 1),
        leaf("right", vec![editor("/b")], 0),
    );
    let stored = serde_json::to_value(record(&state.tree, &Files::default())).expect("a record");
    assert!(!stored.to_string().contains("shop"), "{stored}");
    assert!(
        stored.to_string().contains("/a"),
        "the other tabs are there"
    );
}
