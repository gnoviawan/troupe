use std::cmp::Ordering;

use serde_json::json;

use super::*;
use crate::sidebar_layout::{Op, apply, parse};

#[test]
fn set_view_keeps_only_values_off_their_default() {
    let mut layout = Layout::default();
    apply(&mut layout, &Op::SetView { project_sort: Some(ProjectSort::Name), chat_sort: None, show: Some(Show::Running) });
    assert_eq!(
        rail_view(Some(&layout)),
        RailView { project_sort: ProjectSort::Name, chat_sort: ChatSort::Activity, show: Show::Running }
    );
    assert_eq!(serde_json::to_value(&layout).unwrap()["view"], json!({ "projectSort": "name", "show": "running" }));
    apply(
        &mut layout,
        &Op::SetView { project_sort: Some(ProjectSort::Manual), chat_sort: Some(ChatSort::Activity), show: Some(Show::All) },
    );
    assert!(layout.view.is_none());
    assert!(rail_view(Some(&layout)).is_default());
    assert!(serde_json::to_value(&layout).unwrap().get("view").is_none());
}

#[test]
fn parse_reads_unknown_view_values_as_defaults() {
    let layout = parse(&json!({ "version": 1, "view": { "projectSort": "activity", "chatSort": "later", "show": 2 } }));
    assert_eq!(layout.view, Some(View { project_sort: Some(ProjectSort::Activity), chat_sort: None, show: None }));
    assert_eq!(parse(&json!({ "version": 1, "view": "name" })).view, None);
    assert_eq!(parse(&json!({ "version": 1 })).view, None);
}

#[test]
fn names_compare_case_insensitively_with_numbers() {
    assert_eq!(compare_names("chat 2", "chat 10"), Ordering::Less);
    assert_eq!(compare_names("Alpha", "alpha"), Ordering::Equal);
    assert_eq!(compare_names("v01", "v1"), Ordering::Equal);
    assert_eq!(compare_names("my app", "my_app"), Ordering::Less);
    assert_eq!(compare_names("item9", "Item10"), Ordering::Less);
    assert_eq!(compare_names("b", "a"), Ordering::Greater);
}

#[test]
fn project_sorts_keep_ties_in_the_given_order() {
    let p = |id: &str, name: &str, at: f64| SortableProject { id: id.into(), name: name.into(), last_activity_at: at };
    let projects = [p("a", "beta", 1.0), p("b", "Alpha", 5.0), p("c", "alpha", 5.0)];
    assert_eq!(sort_project_ids(&projects, ProjectSort::Manual), ["a", "b", "c"]);
    assert_eq!(sort_project_ids(&projects, ProjectSort::Activity), ["b", "c", "a"]);
    assert_eq!(sort_project_ids(&projects, ProjectSort::Name), ["b", "c", "a"]);
}

#[test]
fn hold_order_keeps_drawn_rows_and_places_new_ones() {
    let ids = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(hold_order(&ids(&["a", "b", "c"]), &ids(&["c", "a", "b"])), ids(&["a", "b", "c"]));
    assert_eq!(hold_order(&ids(&["a", "b", "c"]), &ids(&["n", "c", "m", "b"])), ids(&["n", "b", "c", "m"]));
}

#[test]
fn show_keeps_matching_chats_and_the_open_one() {
    let c = |id: &str, state| ShowChat { id: id.into(), state };
    let chats = [c("a", ChatState::NeedsYou), c("b", ChatState::Done), c("d", ChatState::Idle)];
    assert_eq!(match_show(Show::All, &chats, None), None);
    assert_eq!(match_show(Show::NeedsYou, &chats, Some("d")), Some(vec!["a".to_owned(), "d".to_owned()]));
    assert_eq!(match_show(Show::Unread, &chats, None), Some(vec!["b".to_owned()]));
    assert_eq!(match_show(Show::Running, &chats, None), Some(vec![]));
}
