use model::projects::Project;
use model::rail_peek::Target;

use crate::State;

fn project(id: &str) -> Project {
    serde_json::from_value(serde_json::json!({ "id": id, "name": id, "color": "blue" })).expect("a project")
}

/// A collapsed rail with project `p` open.
fn with_project() -> State {
    let mut s = State::default();
    s.rail.collapsed_drawn.set(true);
    s.session.projects.store.projects.push(project("p"));
    s
}

#[test]
fn a_rail_drawn_expanded_drops_a_pending_panel() {
    let mut s = State::default();
    s.rail.collapsed_drawn.set(true);
    s.now = 1.0;
    s.peek_hover(Target::Card("p".into()), true);
    assert!(s.rail.peek.next().is_some());
    s.rail.collapsed_drawn.set(false);
    let (changed, next) = s.rail_peek_tick(1.1, None);
    assert!(changed);
    assert_eq!(next, None);
    assert_eq!(s.rail.peek.shown(), None);
}

#[test]
fn a_project_menu_does_not_hold_the_project_card() {
    let mut s = with_project();
    s.peek_hover(Target::Card("p".into()), true);
    s.rail_peek_tick(1.0, None);
    assert!(s.rail.peek.shown().is_some());
    s.peek_panel_hover(false);
    s.rail.project = Some("p".into());
    s.overlays.open(crate::rail::PROJECT_MENU);
    s.rail_peek_tick(2.0, None);
    assert_eq!(s.rail.peek.shown(), None);
}

#[test]
fn an_archived_project_drops_its_shown_and_pending_panels() {
    let mut s = with_project();
    s.peek_hover(Target::Card("p".into()), true);
    s.rail_peek_tick(1.0, None);
    assert_eq!(s.rail.peek.shown(), Some(&Target::Card("p".into())));
    s.now = 1.0;
    s.peek_hover(Target::Chats("p".into()), true);
    s.session.projects.store.projects[0].is_archived = Some(true);
    let (changed, next) = s.rail_peek_tick(1.1, None);
    assert!(changed);
    assert_eq!(next, None);
    assert_eq!(s.rail.peek.shown(), None);
}

#[test]
fn a_removed_project_drops_its_shown_panel() {
    let mut s = with_project();
    s.peek_hover(Target::Card("p".into()), true);
    s.rail_peek_tick(1.0, None);
    assert_eq!(s.rail.peek.shown(), Some(&Target::Card("p".into())));
    s.session.projects.store.projects.clear();
    let (changed, next) = s.rail_peek_tick(1.1, None);
    assert!(changed);
    assert_eq!(next, None);
    assert_eq!(s.rail.peek.shown(), None);
}

#[test]
fn a_removed_project_drops_its_pending_panel() {
    let mut s = with_project();
    s.now = 1.0;
    s.peek_hover(Target::Card("p".into()), true);
    assert!(s.rail.peek.next().is_some());
    s.session.projects.store.projects.clear();
    let (changed, next) = s.rail_peek_tick(1.1, None);
    assert!(changed);
    assert_eq!(next, None);
    assert_eq!(s.rail.peek.next(), None);
    assert!(!s.rail_peek_tick(2.0, None).0);
    assert_eq!(s.rail.peek.shown(), None);
}

#[test]
fn a_chat_peek_with_no_chats_left_is_dropped() {
    let mut s = with_project();
    s.peek_hover(Target::Chats("p".into()), true);
    let (changed, _) = s.rail_peek_tick(1.0, None);
    assert!(changed);
    assert_eq!(s.rail.peek.shown(), None);
    assert_eq!(s.rail.peek.next(), None);
}
