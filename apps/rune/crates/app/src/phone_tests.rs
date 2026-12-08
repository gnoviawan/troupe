//! The phone drawer's Chats tab (attention badge, search, empty states) and the project sheet
//! (`MobileShellDrawer`, `MobileRecentsList`, `ProjectSwitcherDrawer`).

use client::ws::Output;
use rune::{Key, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsWatchName;

use crate::State;
use crate::tests::{connected, present, read_reply, runtime_with, showing_alpha, tap};

const PHONE: (f32, f32) = (390.0, 844.0);

/// Alpha on a phone with `chats` (id, project) and `activity` as the `chat_activity` state.
fn seeded(chats: &[(&str, &str)], activity: Value) -> State {
    let mut s = showing_alpha();
    let list: Vec<Value> = chats
        .iter()
        .enumerate()
        .map(|(i, (id, project))| json!({ "sessionId": id, "projectId": project, "title": format!("Title {id}"), "createdAt": i as f64, "lastActivityAt": i as f64 }))
        .collect();
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!(list))) });
    s.apply(read_reply(7, Value::Null));
    s.apply(read_reply(8, Value::Null));
    s.apply(Output::WatchState { watch: WsWatchName::ChatActivity, scope: String::new(), state: json!({ "sessions": activity }) });
    s
}

fn needs_you(project: &str) -> Value {
    json!({ "busy": false, "needsYou": true, "unread": false, "turnEnd": null, "projectId": project })
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn drawer(s: State) -> Runtime<State> {
    let mut rt = runtime_with(s, PHONE);
    tap(&mut rt, "phone-menu");
    assert!(present(&rt, crate::DRAWER));
    rt
}

fn search(rt: &mut Runtime<State>, words: &str) {
    tap(rt, "drawer-search-field");
    for ch in words.chars() {
        rt.key(rune::KeyEvent { key: Key::Text(ch.to_string()), mods: rune::Mods::default() });
    }
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn the_chats_tab_carries_the_attention_count() {
    let rt = drawer(seeded(&[("c1", "p-a"), ("c2", "p-a"), ("c3", "p-b")], json!({ "c1": needs_you("p-a"), "c2": needs_you("p-a"), "c3": needs_you("p-b") })));
    assert_eq!(element(&rt, "drawer-tab-chats").label.as_deref(), Some("Chats, 2 need you"));
    assert!(present(&rt, "drawer-attention-badge"));
    assert!(texts(&rt).contains(&"2".to_owned()), "the badge shows the count");
}

#[test]
fn one_chat_needs_you_and_none_shows_no_badge() {
    let rt = drawer(seeded(&[("c1", "p-a")], json!({ "c1": needs_you("p-a") })));
    assert_eq!(element(&rt, "drawer-tab-chats").label.as_deref(), Some("Chats, 1 needs you"));
    let rt = drawer(seeded(&[("c1", "p-a")], json!({})));
    assert_eq!(element(&rt, "drawer-tab-chats").label.as_deref(), Some("Chats"));
    assert!(!present(&rt, "drawer-attention-badge"));
}

#[test]
fn the_search_placeholder_uses_an_ellipsis() {
    let rt = drawer(seeded(&[("c1", "p-a")], json!({})));
    assert_eq!(element(&rt, "drawer-search-field").label.as_deref(), Some("Search chats"));
    assert_eq!(crate::phone::SEARCH_PLACEHOLDER, "Search chats…");
    let heading = element(&rt, "drawer-recents-heading");
    assert_eq!((heading.role, heading.label.as_deref(), heading.level), ("heading", Some("Recents"), Some(2)), "React's sr-only h2");
}

#[test]
fn clear_search_empties_the_field_and_keeps_focus_there() {
    let mut rt = drawer(seeded(&[("c1", "p-a")], json!({})));
    assert!(!present(&rt, "drawer-search-clear"), "no Clear search on an empty field");
    search(&mut rt, "zz");
    assert_eq!(rt.state.phone.query.text, "zz");
    assert_eq!(element(&rt, "drawer-search-clear").label.as_deref(), Some("Clear search"));
    tap(&mut rt, "drawer-search-clear");
    assert_eq!(rt.state.phone.query.text, "");
    assert!(!present(&rt, "drawer-search-clear"));
    assert_eq!(focused(&rt).as_deref(), Some("drawer-search-field"), "focus goes back to the field");
}

#[test]
fn no_chats_says_how_to_start_one_and_keeps_quick_chats() {
    let rt = drawer(seeded(&[], json!({})));
    assert!(texts(&rt).contains(&"No chats yet. Start one with the New chat button.".to_owned()));
    assert!(present(&rt, "drawer-new-quick"), "the Quick chats heading keeps its +");
}

#[test]
fn a_search_with_no_hits_says_so_without_the_quick_chats_heading() {
    let mut rt = drawer(seeded(&[("c1", "p-a")], json!({})));
    assert!(!texts(&rt).iter().any(|t| t.starts_with("No chats")));
    search(&mut rt, "zz");
    let shown = texts(&rt);
    assert!(shown.contains(&"No chats match this search.".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"No chats yet. Start one with the New chat button.".to_owned()));
    assert!(!present(&rt, "drawer-new-quick"), "a search hides the empty Quick chats group");
}

fn projects_frame(projects: Value) -> Output {
    Output::WatchState { watch: WsWatchName::Projects, scope: String::new(), state: json!({ "projects": projects, "defaultProjectId": null }) }
}

#[test]
fn an_archived_project_shows_greyed_and_does_not_switch() {
    let mut s = showing_alpha();
    let project = |id: &str, name: &str, archived: bool| json!({ "id": id, "name": name, "color": "blue", "path": format!("/w/{name}"), "isArchived": archived, "isDefault": false });
    s.apply(projects_frame(json!([project("p-a", "alpha", false), project("p-z", "zeta", true)])));
    let mut rt = runtime_with(s, PHONE);
    rt.update_if(|s, _| {
        s.overlays.open(crate::phone::PROJECTS);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    let grey = rt.state.tokens().colors.disabled_foreground;
    let name = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("zeta")).expect("the archived project is listed");
    assert_eq!(name.text_color, Some(grey), "an archived project reads greyed out");
    assert!(present(&rt, "sheet-project-p-z"));
    let defaults = rt.elements().into_iter().filter(|e| e.label.as_deref() == Some("Set \"zeta\" as host default")).count();
    assert_eq!(defaults, 0, "an archived project cannot become the host default");
    tap(&mut rt, "sheet-project-p-z");
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-a"));
}

#[test]
fn no_projects_says_how_to_get_started() {
    let mut s = connected();
    s.apply(projects_frame(json!([])));
    let mut rt = runtime_with(s, PHONE);
    rt.update_if(|s, _| {
        s.overlays.open(crate::phone::PROJECTS);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(texts(&rt).contains(&"No projects available. Add one to get started.".to_owned()));
    assert!(present(&rt, "sheet-add-project"));
}
