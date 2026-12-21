//! The collapsed rail's groups and sections (`project-list.tsx` with `useRailCollapsed`,
//! `RailGroupIconRow`, `RailSectionDivider`, `QuickChatsGroup` collapsed). jsdom lays nothing
//! out, so React's geometry here is read from its classes: the list's `pt-0.5`, a 40 px divider
//! per section header, the Projects header's `mt-1`, an open group's `-mx-1 px-1 pb-1` block,
//! `gap-px` between rows and groups, and `RAIL_COLLAPSED_ROW_CLASS` (the 30 px square at x 13).

use client::ws::Output;
use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::tests::{connected, present, projects_frame, read_reply, runtime_with, tap};

fn quick_chat(id: &str) -> Value {
    json!({ "sessionId": id, "agentId": "a", "projectId": "__unassigned__", "kind": "quick", "title": format!("Quick {id}"), "lastActivityAt": 5.0 })
}

/// Alpha and beta in group Work (`folded` or not), gamma ungrouped, and `quick` quick chats,
/// on the collapsed rail.
fn grouped(folded: bool, quick: &[&str]) -> Runtime<State> {
    let mut s = connected();
    s.apply(read_reply(1, json!({ "version": 3, "railExpanded": false, "sidePanelVisible": true, "sidePanelWidth": 420 })));
    for call in [2, 4, 5] {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(read_reply(3, json!({
        "projects": {},
        "groups": [{ "id": "g-1", "name": "Work", "color": "green", "projectIds": ["p-a", "p-b"], "isCollapsed": folded }],
        "order": ["p-a", "p-b", "p-c"]
    })));
    s.apply(projects_frame());
    let chats: Vec<Value> = quick.iter().map(|id| quick_chat(id)).collect();
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(chats))) });
    runtime_with(s, (1280.0, 800.0))
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not on screen")).0
}

fn bottom(r: [f32; 4]) -> f32 {
    r[1] + r[3]
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

/// Collapsed with a group, the rail draws what React's does: the Groups divider, the group's
/// icon row on its faint block with its projects, the Projects divider 4 px under the block,
/// the ungrouped projects, then the Quick chats divider and their icons.
#[test]
fn the_collapsed_rail_draws_groups_and_every_section_divider() {
    let rt = grouped(false, &["q1"]);
    let nav = rect(&rt, "rail-automations");
    let groups = rect(&rt, "rail-section-groups");
    // The list's 2 px top pad, under the nav's 10 (the no-group Projects divider's y + 2).
    assert_eq!(groups[1], bottom(nav) + 12.0, "groups divider {groups:?} nav {nav:?}");
    assert_eq!(groups[3], 40.0);

    let block = element(&rt, "rail-group-block-g-1");
    assert_eq!([block.rect[0], block.rect[2]], [4.0, 48.0], "the block spans x 4 to 52: {:?}", block.rect);
    assert_eq!(block.rect[1], bottom(groups), "the block sits under the Groups divider");
    assert_ne!(block.fill, rune::Color::TRANSPARENT, "an open group's block is filled");

    let group = element(&rt, "rail-group-g-1");
    assert_eq!([group.rect[0], group.rect[2], group.rect[3]], [13.0, 30.0, 30.0], "the 30 px square at x 13: {:?}", group.rect);
    assert_eq!(group.rect[1], block.rect[1]);
    assert_eq!(group.label.as_deref(), Some("Work"), "the name is the accessible name");
    assert_eq!(group.expanded, Some(true));
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Work")), "no name drawn");

    let alpha = rect(&rt, "project-item-p-a");
    let beta = rect(&rt, "project-item-p-b");
    assert_eq!([alpha[0], alpha[2]], [13.0, 30.0], "member rows keep the icon column: {alpha:?}");
    assert_eq!(alpha[1], bottom(group.rect) + 1.0, "1 px under the group row");
    assert_eq!(beta[1], bottom(alpha) + 1.0);
    assert_eq!(bottom(block.rect), bottom(beta) + 4.0, "the block's 4 px bottom pad");

    let projects = rect(&rt, "rail-section-projects");
    assert_eq!(projects[1], bottom(block.rect) + 4.0, "the Projects divider's `mt-1`");
    let gamma = rect(&rt, "project-item-p-c");
    assert_eq!([gamma[0], gamma[1]], [13.0, bottom(projects)], "gamma under the Projects divider: {gamma:?}");

    let quick = rect(&rt, "rail-section-quick-chats");
    assert_eq!(quick[1], bottom(gamma), "the Quick chats divider under the last project");
    let q1 = rect(&rt, "rail-chat-q1");
    assert_eq!([q1[0], q1[1], q1[2]], [13.0, bottom(quick), 30.0], "the quick chat's icon: {q1:?}");
}

/// A folded group shows its folder alone on the collapsed rail, as on the expanded one; a press
/// unfolds it.
#[test]
fn a_folded_group_hides_its_projects_on_the_collapsed_rail_and_a_press_unfolds_it() {
    let mut rt = grouped(true, &[]);
    let group = element(&rt, "rail-group-g-1");
    assert_eq!(group.expanded, Some(false));
    assert!(!present(&rt, "project-item-p-a") && !present(&rt, "project-item-p-b"), "Work's projects are folded away");
    let block = element(&rt, "rail-group-block-g-1");
    assert_eq!(block.fill, rune::Color::TRANSPARENT, "a folded group has no block");
    assert_eq!(rect(&rt, "rail-section-projects")[1], bottom(block.rect) + 4.0);
    assert!(present(&rt, "project-item-p-c"));

    tap(&mut rt, "rail-group-g-1");
    rt.frame(0.5);
    assert_eq!(rt.state.session.projects.store.groups[0].is_collapsed, Some(false));
    assert!(present(&rt, "project-item-p-a") && present(&rt, "project-item-p-b"));
}

/// With no quick chat the collapsed rail draws no Quick chats section: it has no `+` to start
/// one (`UnassignedSection` returns nothing).
#[test]
fn the_collapsed_rail_has_no_quick_chats_section_without_quick_chats() {
    let rt = grouped(false, &[]);
    assert!(!present(&rt, "rail-section-quick-chats"));
    assert!(present(&rt, "rail-section-projects"));
}

/// Past five quick chats the collapsed list ends in "···", which shows the rest.
#[test]
fn the_collapsed_quick_chats_show_five_then_the_rest() {
    let ids = ["q1", "q2", "q3", "q4", "q5", "q6", "q7"];
    let mut rt = grouped(false, &ids);
    let shown = |rt: &Runtime<State>| ids.iter().filter(|id| present(rt, &format!("rail-chat-{id}"))).count();
    assert_eq!(shown(&rt), 5);
    assert_eq!(element(&rt, "rail-show-more-quick-chats").label.as_deref(), Some("Show 2 more chats"));
    tap(&mut rt, "rail-show-more-quick-chats");
    assert_eq!(shown(&rt), 7);
    assert_eq!(element(&rt, "rail-show-more-quick-chats").label.as_deref(), Some("Show fewer chats"));
}
