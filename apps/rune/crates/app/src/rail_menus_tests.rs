use client::ws::{Command, Output};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::State;
use crate::rail::*;
use crate::tests::{loaded, present, runtime_at, runtime_with, tap};

fn desktop() -> Runtime<State> {
    runtime_at((1280.0, 800.0))
}

fn calls(rt: &Runtime<State>, kind: WsRequestType) -> Vec<Value> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                kind: k, payload, ..
            } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn secondary(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    rt.frame(0.032);
}

/// A system back press, as `poll` handles it.
fn back(rt: &mut Runtime<State>) -> bool {
    let closed = rt.update_if(|s, _| s.close_top());
    rt.frame(0.016);
    closed
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    rt.frame(0.016);
}

fn enter(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

#[test]
fn the_project_menu_recolours_and_deletes_on_the_server() {
    let mut rt = desktop();
    secondary(&mut rt, "project-item-p-b");
    assert_eq!(rt.state.overlays.top(), Some(PROJECT_MENU));
    tap(&mut rt, "project-menu-item2");
    assert_eq!(rt.state.overlays.top(), Some(COLOUR));
    tap(&mut rt, "swatch-red");
    assert!(!rt.state.overlays.is_open(COLOUR));
    let updates = calls(&rt, WsRequestType::UpdateProject);
    assert_eq!(updates, [json!({ "projectId": "p-b", "color": "red" })]);

    secondary(&mut rt, "project-item-p-c");
    // Delete sits in its own group, after a separator under Archive.
    tap(&mut rt, "project-menu-item9");
    assert_eq!(rt.state.overlays.top(), Some(DELETE_PROJECT));
    tap(&mut rt, "confirm");
    assert_eq!(rt.state.overlays.top(), None);
    assert_eq!(
        calls(&rt, WsRequestType::RemoveProject),
        [json!({ "projectId": "p-c" })]
    );
}

#[test]
fn rename_turns_the_row_into_a_field_and_return_saves_it() {
    let mut rt = desktop();
    secondary(&mut rt, "project-item-p-b");
    tap(&mut rt, "project-menu-item1");
    assert!(present(&rt, RENAME_FIELD_KEY));
    typed(&mut rt, "omega");
    enter(&mut rt);
    assert!(rt.state.rail.rename.is_none());
    assert_eq!(
        calls(&rt, WsRequestType::UpdateProject),
        [json!({ "projectId": "p-b", "name": "omega" })]
    );
}

const RENAME_FIELD_KEY: &str = crate::rail_forms::RENAME_FIELD;

#[test]
fn the_add_menu_creates_a_project_and_a_group() {
    let mut rt = desktop();
    tap(&mut rt, "rail-add-project");
    assert_eq!(rt.state.overlays.top(), Some(ADD_MENU));
    tap(&mut rt, "add-project-menu-item0");
    assert_eq!(rt.state.overlays.top(), Some(NEW_PROJECT));
    typed(&mut rt, "/w/omega");
    enter(&mut rt);
    assert_eq!(rt.state.overlays.top(), None);
    // The creation run makes the folder first, then registers it.
    let run = rt.state.new_project.runs[0].id;
    rt.state.answer_run(run, Ok(Value::Null));
    rt.invalidate();
    let added = calls(&rt, WsRequestType::AddProject);
    assert_eq!(added.len(), 1);
    assert_eq!(
        (added[0]["name"].clone(), added[0]["path"].clone()),
        (json!("omega"), json!("/w/omega"))
    );

    tap(&mut rt, "rail-add-project");
    tap(&mut rt, "add-project-menu-item1");
    assert_eq!(rt.state.overlays.top(), Some(NEW_GROUP));
    typed(&mut rt, "Work");
    tap(&mut rt, "create");
    let groups: Vec<&str> = rt
        .state
        .session.projects
        .store
        .groups
        .iter()
        .map(|g| g.name.as_str())
        .collect();
    assert_eq!(groups, ["Work"]);
    let prefs = calls(&rt, WsRequestType::StoreWrite)
        .into_iter()
        .filter(|p| {
            p["key"]
                .as_str()
                .is_some_and(|k| k.ends_with("/project-prefs"))
        })
        .count();
    assert!(prefs >= 1, "the group layout was saved");
    let group = rt.state.session.projects.store.groups[0].id.clone();
    assert!(present(&rt, &format!("rail-group-{group}")));
}

#[test]
fn the_chat_menu_copies_the_reference_and_deletes_after_confirming() {
    let mut rt = desktop();
    secondary(&mut rt, "rail-chat-chat-1");
    assert_eq!(rt.state.overlays.top(), Some(CHAT_MENU));
    let reference = crate::rail_menus::chat_reference(&rt.state, &rt.state.menu_row().expect("the menu's row"));
    assert_eq!(
        reference,
        "Troupe chat: How does the web client decide\nChat ID: chat-1\nProject: alpha (ID p-a)\nRead it with the Troupe read_chat tool."
    );
    tap(&mut rt, "chat-menu-item11");
    assert_eq!(rt.state.overlays.top(), Some(DELETE_CHAT));
    tap(&mut rt, "confirm");
    let sent = call_ids(&rt, WsRequestType::DeleteSession);
    assert_eq!(sent.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), [json!({ "sessionId": "chat-1" })]);
    // React drops the row once the host confirms the delete, not before.
    assert!(present(&rt, "rail-chat-chat-1"));
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    assert_eq!(crate::phone_recents::open_chat_tabs(&rt.state).len(), 1);
    answer(&mut rt, sent[0].0, Ok(json!(true)));
    assert!(!present(&rt, "rail-chat-chat-1"));
    assert!(crate::phone_recents::open_chat_tabs(&rt.state).is_empty(), "the chat's tab closes with it");
}

fn call_ids(rt: &Runtime<State>, kind: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn answer(rt: &mut Runtime<State>, call: u64, result: Result<Value, &str>) {
    let result = result.map(Some).map_err(|message| troupe_protocol::ws::WsError {
        code: "FAILED".into(),
        message: message.into(),
        details: None,
    });
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn index_row(id: &str, from: Option<&str>, created: f64) -> serde_json::Map<String, Value> {
    let mut row = json!({ "id": id, "projectId": "p-a", "agentId": "agent-9", "createdAt": created });
    if let Some(from) = from {
        row["continuedFrom"] = json!(from);
    }
    let Value::Object(row) = row else { unreachable!() };
    row
}

#[test]
fn deleting_a_switched_chat_deletes_every_session_of_the_conversation() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        // chat-1 continues chat-0 after an agent switch; chat-1's agent can delete sessions.
        *s.session.chat.acp.session_index = vec![index_row("chat-0", None, 1.0), index_row("chat-1", Some("chat-0"), 2.0)];
        s.session.chat.acp.agents.insert("agent-9".into(), json!({ "capabilities": { "sessionCapabilities": { "delete": {} } } }));
        true
    });
    rt.frame(0.016);
    secondary(&mut rt, "rail-chat-chat-1");
    tap(&mut rt, "chat-menu-item11");
    tap(&mut rt, "confirm");
    let forget = call_ids(&rt, WsRequestType::DeleteAgentSession);
    assert_eq!(
        forget.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(),
        [json!({ "agentId": "agent-9", "sessionId": "chat-0" }), json!({ "agentId": "agent-9", "sessionId": "chat-1" })]
    );
    assert!(calls(&rt, WsRequestType::DeleteSession).is_empty(), "the history waits for the agent");
    // A refused `session/delete` still deletes the history.
    answer(&mut rt, forget[0].0, Err("unsupported"));
    answer(&mut rt, forget[1].0, Ok(Value::Null));
    assert_eq!(
        calls(&rt, WsRequestType::DeleteSession),
        [json!({ "sessionId": "chat-0" }), json!({ "sessionId": "chat-1" })]
    );
}

#[test]
fn deleting_a_conversation_never_opened_here_follows_the_host_list() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        // The host's chat list after a restart: chat-1 continues chat-0, neither opened here.
        let row = |id: &str, from: Option<&str>, at: f64| {
            let mut row = json!({ "sessionId": id, "projectId": "p-a", "title": "How does the web client decide", "runtimeAgentId": "agent-9", "createdAt": at, "lastActivityAt": at, "discovered": false });
            if let Some(from) = from {
                row["continuedFrom"] = json!(from);
            }
            row
        };
        s.chats_listed(Ok(Some(json!([row("chat-1", Some("chat-0"), 2.0), row("chat-0", None, 1.0)]))));
        s.session.chat.acp.agents.insert("agent-9".into(), json!({ "capabilities": { "sessionCapabilities": { "delete": {} } } }));
        true
    });
    rt.frame(0.016);
    assert!(rt.state.session.chat.acp.session_index.iter().all(|e| e["id"] != json!("chat-0")), "listing alone leaves the chat index as it was");
    secondary(&mut rt, "rail-chat-chat-1");
    tap(&mut rt, "chat-menu-item11");
    tap(&mut rt, "confirm");
    assert_eq!(
        calls(&rt, WsRequestType::DeleteAgentSession),
        [json!({ "agentId": "agent-9", "sessionId": "chat-0" }), json!({ "agentId": "agent-9", "sessionId": "chat-1" })]
    );
    assert!(
        rt.state.session.chat.acp.session_index.iter().all(|e| e["id"] != json!("chat-0")),
        "the listed rows stand in for the delete only; the index keeps no chat it never had"
    );
    // An empty answer clears the rows a later delete would adopt.
    assert!(!rt.state.rail.listed.is_empty());
    rt.state.chats_listed(Ok(None));
    assert!(rt.state.rail.listed.is_empty());
}

#[test]
fn a_refused_history_delete_keeps_the_row() {
    let mut rt = desktop();
    secondary(&mut rt, "rail-chat-chat-1");
    tap(&mut rt, "chat-menu-item11");
    tap(&mut rt, "confirm");
    let sent = call_ids(&rt, WsRequestType::DeleteSession);
    answer(&mut rt, sent[0].0, Err("disk full"));
    assert!(present(&rt, "rail-chat-chat-1"));
    let toasts: Vec<String> = rt.state.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert!(toasts.iter().any(|t| t == "Could not delete that chat. Try again."), "{toasts:?}");
    assert!(rt.state.rail.deleting.is_empty(), "a refused delete is no longer pending");
}

#[test]
fn a_retry_in_flight_survives_the_first_attempts_refusal() {
    let mut rt = desktop();
    for _ in 0..2 {
        secondary(&mut rt, "rail-chat-chat-1");
        tap(&mut rt, "chat-menu-item11");
        tap(&mut rt, "confirm");
    }
    let sent = call_ids(&rt, WsRequestType::DeleteSession);
    assert_eq!(sent.len(), 2);
    answer(&mut rt, sent[0].0, Err("busy"));
    assert!(present(&rt, "rail-chat-chat-1"));
    answer(&mut rt, sent[1].0, Ok(json!(true)));
    assert!(!present(&rt, "rail-chat-chat-1"), "the retry that succeeded still drops the row");
    assert!(rt.state.rail.deleting.is_empty());
}

#[test]
fn a_second_success_drops_a_row_an_older_list_put_back() {
    let mut rt = desktop();
    let listed = rt.state.session.chats.list().to_vec();
    for _ in 0..2 {
        secondary(&mut rt, "rail-chat-chat-1");
        tap(&mut rt, "chat-menu-item11");
        tap(&mut rt, "confirm");
    }
    let sent = call_ids(&rt, WsRequestType::DeleteSession);
    answer(&mut rt, sent[0].0, Ok(json!(true)));
    assert!(!present(&rt, "rail-chat-chat-1"));
    assert_eq!(rt.state.rail.deleting.get("chat-1"), Some(&1), "the other attempt is still counted");
    // A list read before the delete lands and puts the row back.
    rt.update_if(|s, _| {
        *s.session.chats.list_mut() = listed.clone();
        true
    });
    rt.frame(0.016);
    answer(&mut rt, sent[1].0, Ok(json!(false)));
    assert!(!present(&rt, "rail-chat-chat-1"), "the second success drops it again");
    assert!(rt.state.rail.deleting.is_empty());
}

#[test]
fn an_index_reload_closing_a_tab_keeps_the_row() {
    let mut rt = desktop();
    // `apply_session_index` closes the tab of a chat a snapshot lacks; nothing was deleted.
    rt.update_if(|s, _| {
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        s.run_agent_command(model::acp::Effect::CloseChatTab { session_id: "chat-1".into() });
        true
    });
    rt.frame(0.016);
    assert!(crate::phone_recents::open_chat_tabs(&rt.state).is_empty(), "the tab closes");
    assert!(present(&rt, "rail-chat-chat-1"), "the row stays");
}

fn with_quick_chat() -> Runtime<State> {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        let chat = json!({ "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Scratch", "lastActivityAt": 0.0 });
        s.session.chats.list_mut().push(serde_json::from_value(chat).expect("a chat"));
        true
    });
    rt.frame(0.016);
    rt
}

/// The chat menu's item labelled `label`.
fn menu_item(rt: &Runtime<State>, label: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")))
        .find(|e| e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label))
        .and_then(|e| e.key)
}

#[test]
fn a_quick_chat_renames_from_the_rail_menu() {
    let mut rt = with_quick_chat();
    secondary(&mut rt, "rail-chat-q1");
    let rename = menu_item(&rt, "Rename").expect("a quick chat's menu offers Rename");
    tap(&mut rt, &rename);
    assert!(present(&rt, RENAME_FIELD_KEY));
    assert!(!present(&rt, "rail-chat-q1"), "the field takes the row's place");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods::default() });
    typed(&mut rt, "Plans");
    enter(&mut rt);
    assert!(rt.state.rail.rename.is_none());
    assert_eq!(rt.state.session.chats.get("q1").map(|c| c.title.as_str()), Some("Plans"), "the new title shows at once");
    assert_eq!(
        calls(&rt, WsRequestType::RenameSession),
        [json!({ "sessionId": "q1", "title": "Plans" })]
    );
}

#[test]
fn escape_renames_nothing() {
    let mut rt = with_quick_chat();
    secondary(&mut rt, "rail-chat-q1");
    let rename = menu_item(&rt, "Rename").expect("Rename");
    tap(&mut rt, &rename);
    typed(&mut rt, "Nope");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.016);
    assert!(rt.state.rail.rename.is_none());
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty());
    assert!(present(&rt, "rail-chat-q1"));
}

#[test]
fn a_project_chat_renames_from_the_rail_menu() {
    let mut rt = with_quick_chat();
    secondary(&mut rt, "rail-chat-chat-1");
    assert_eq!(rt.state.overlays.top(), Some(CHAT_MENU));
    let rename = menu_item(&rt, "Rename").expect("a project chat's menu offers Rename");
    tap(&mut rt, &rename);
    assert!(present(&rt, RENAME_FIELD_KEY));
    assert!(!present(&rt, "rail-chat-chat-1"), "the field takes the row's place");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods::default() });
    typed(&mut rt, "Login fix");
    enter(&mut rt);
    assert!(rt.state.rail.rename.is_none());
    assert_eq!(
        rt.state.session.chats.get("chat-1").map(|c| c.title.as_str()),
        Some("Login fix"),
        "the new title shows at once"
    );
    assert_eq!(
        calls(&rt, WsRequestType::RenameSession),
        [json!({ "sessionId": "chat-1", "title": "Login fix" })]
    );
}

#[test]
fn f2_on_a_focused_chat_row_opens_its_rename_field() {
    let mut rt = with_quick_chat();
    rt.update(|_, tx| tx.focus_when_shown("rail-chat-chat-1", false));
    rt.frame(0.016);
    rt.frame(0.032);
    rt.key(KeyEvent { key: Key::Function(2), mods: Mods::default() });
    rt.frame(0.048);
    let editing = rt.state.rail.rename.as_ref().map(|r| (r.target.clone(), r.edit.text.clone()));
    assert_eq!(
        editing,
        Some((Paint::Chat("chat-1".into()), "How does the web client decide".to_owned()))
    );
    assert!(present(&rt, RENAME_FIELD_KEY));
}

#[test]
fn the_rename_field_starts_from_the_title_the_row_shows() {
    let mut rt = with_quick_chat();
    rt.update(|s, tx| s.start_chat_rename("chat-1", "Plans", tx));
    rt.frame(0.016);
    assert_eq!(rt.state.rail.rename.as_ref().map(|r| r.edit.text.as_str()), Some("Plans"));
    // Saved unchanged: nothing is sent.
    enter(&mut rt);
    assert!(calls(&rt, WsRequestType::RenameSession).is_empty());
}

#[test]
fn an_older_chat_has_no_rename() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        // A legacy no-project chat: the unassigned sentinel with no `kind`.
        let chat = json!({ "sessionId": "o1", "projectId": "__unassigned__", "title": "Old", "lastActivityAt": 0.0 });
        let chat: model::chats::Chat = serde_json::from_value(chat).expect("a chat");
        assert!(!crate::rail_menus::can_rename(&chat), "an older chat is read-only");
        s.session.chats.list_mut().push(chat);
        true
    });
    let quick: model::chats::Chat = serde_json::from_value(
        json!({ "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Q", "lastActivityAt": 0.0 }),
    )
    .expect("a chat");
    assert!(crate::rail_menus::can_rename(&quick));
    let project = rt.state.session.chats.get("chat-1").cloned().expect("the seeded project chat");
    assert!(crate::rail_menus::can_rename(&project));
}

#[test]
fn the_theme_picker_previews_on_arrows_and_saves_on_return() {
    let mut rt = desktop();
    tap(&mut rt, "rail-color-themes");
    assert_eq!(rt.state.overlays.top(), Some(crate::theme_picker::KEY));
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(rt.state.preview, Some("termul-light"));
    assert!(!rt.state.tokens().dark, "the window paints the preview");
    enter(&mut rt);
    assert_eq!(
        (rt.state.theme, rt.state.dark, rt.state.preview),
        ("termul", false, None)
    );
    let saved: Vec<Value> = calls(&rt, WsRequestType::StoreWrite)
        .into_iter()
        .filter(|p| p["key"] == "shared/lww/settings/app")
        .collect();
    assert_eq!(saved.len(), 1);
    let data = &saved[0]["value"]["data"];
    assert_eq!(
        (&data["colorTheme"], &data["appearanceMode"]),
        (&json!("termul"), &json!("light"))
    );
    assert_eq!(data["uiZoomLevel"], json!(1), "the whole record, as the web client writes it");
}

#[test]
fn escape_puts_the_saved_theme_back() {
    let mut rt = desktop();
    tap(&mut rt, "rail-color-themes");
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(rt.state.preview, Some("termul-light"));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!((rt.state.preview, rt.state.dark), (None, true));
    assert!(!rt.state.overlays.is_open(crate::theme_picker::KEY));
}

#[test]
fn on_a_phone_back_closes_one_overlay_per_press() {
    let mut rt = runtime_at((390.0, 844.0));
    assert!(present(&rt, "phone-header"));
    tap(&mut rt, "phone-more-button");
    assert!(present(&rt, "phone-more-sheet"));
    assert!(back(&mut rt));
    tap(&mut rt, "phone-menu");
    assert!(present(&rt, crate::DRAWER));
    tap(&mut rt, "actions");
    assert_eq!(
        rt.state.overlays.keys(),
        [crate::DRAWER, crate::phone::RECENTS]
    );
    assert!(back(&mut rt));
    assert_eq!(rt.state.overlays.keys(), [crate::DRAWER]);
    assert!(back(&mut rt));
    assert!(rt.state.overlays.keys().is_empty());
    assert!(!back(&mut rt));
}

#[test]
fn the_phone_project_sheet_switches_projects() {
    let mut rt = runtime_at((390.0, 844.0));
    tap(&mut rt, "phone-project-line");
    assert!(present(&rt, "phone-projects-sheet"));
    tap(&mut rt, "sheet-project-p-b");
    assert_eq!(
        rt.state.active_project().map(|p| p.name.as_str()),
        Some("beta")
    );
    assert!(rt.state.overlays.keys().is_empty());
}



fn registry_with_import(id: &str) -> Output {
    let project = |id: &str, name: &str, path: &str| json!({
        "id": id,
        "name": name,
        "color": "blue",
        "path": path,
        "isArchived": false,
        "isDefault": id == "p-a"
    });
    Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({
            "projects": [
                project("p-a", "alpha", "/w/alpha"),
                project("p-b", "beta", "/w/beta"),
                project("p-c", "gamma", "/w/gamma"),
                project(id, "omega", "/w/omega")
            ],
            "defaultProjectId": "p-a"
        }),
    }
}

fn grouped_desktop() -> Runtime<State> {
    let mut s = loaded();
    s.session.projects.store.groups.push(model::projects::Group {
        id: "g-1".into(),
        name: "Work".into(),
        project_ids: vec!["p-a".into()],
        is_collapsed: Some(false),
        color: None,
    });
    runtime_with(s, (1280.0, 800.0))
}

#[test]
fn the_groups_add_project_submenu_checks_projects_without_closing() {
    let mut rt = grouped_desktop();
    secondary(&mut rt, "rail-group-g-1");
    assert_eq!(rt.state.overlays.top(), Some(GROUP_MENU));
    tap(&mut rt, "group-menu-item2");
    assert_eq!(rt.state.overlays.top(), Some(GROUP_ADD_MENU));
    assert!(present(&rt, "group-add-project-menu-item0"));
    assert!(present(&rt, "group-add-project-menu-item4"), "the projects then Import project");

    tap(&mut rt, "group-add-project-menu-item1");
    assert_eq!(rt.state.overlays.top(), Some(GROUP_ADD_MENU), "a checkbox flip keeps the submenu open");
    assert_eq!(
        rt.state.session.projects.store.groups[0].project_ids,
        ["p-a".to_owned(), "p-b".to_owned()]
    );
    tap(&mut rt, "group-add-project-menu-item1");
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()]);
}

#[test]
fn importing_an_already_registered_active_folder_moves_it_and_toasts() {
    let mut rt = grouped_desktop();
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/beta");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert!(calls(&rt, WsRequestType::AddProject).is_empty(), "no duplicate registration");
    assert_eq!(
        rt.state.session.projects.store.groups[0].project_ids,
        ["p-a".to_owned(), "p-b".to_owned()]
    );
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"));
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.title, "Project moved");
    assert_eq!(toast.description.as_deref(), Some("\"beta\" was already a project. Moved it to the group."));
}

#[test]
fn importing_a_new_folder_registers_it_then_moves_it_once_the_watch_lists_it() {
    let mut rt = grouped_desktop();
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/omega");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    let added = calls(&rt, WsRequestType::AddProject);
    assert_eq!(added.len(), 1);
    assert_eq!((added[0]["name"].clone(), added[0]["path"].clone()), (json!("omega"), json!("/w/omega")));
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()], "the move waits for the host");
    let id = added[0]["id"].as_str().expect("the registered id").to_owned();

    let call = rt.state.session.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: Ok(None) });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()], "as in React, the reply still waits for the projects watch");

    let listed = registry_with_import(&id);
    rt.update_if(move |s, _| {
        s.apply(listed.clone());
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(
        rt.state.session.projects.store.groups[0].project_ids,
        ["p-a".to_owned(), id.clone()]
    );
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some(id.as_str()));
    assert!(rt.state.session.worktrees.list_reads.contains_key(&id), "git detection starts for the imported folder");
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.title, "Project created");
    assert_eq!(toast.description.as_deref(), Some("Created project \"omega\" and added to group."));
}

#[test]
fn a_second_import_of_the_same_folder_joins_the_first_registration() {
    let mut rt = grouped_desktop();
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/omega/");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(calls(&rt, WsRequestType::AddProject).len(), 1, "the folder registers once");
    let id = calls(&rt, WsRequestType::AddProject)[0]["id"].as_str().expect("the registered id").to_owned();

    let call = rt.state.session.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: Ok(None) });
        true
    });
    rt.frame(0.016);
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/omega");
        true
    });
    rt.frame(0.032);
    assert_eq!(calls(&rt, WsRequestType::AddProject).len(), 1, "a pick before the watch frame joins the first registration");

    let listed = registry_with_import(&id);
    rt.update_if(move |s, _| {
        s.apply(listed.clone());
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.toasts.visible().len(), 2, "each caller's continuation reports the move");
    assert!(rt.state.new_project.group_import_inflight.is_empty());
}

#[test]
fn a_failed_import_registration_does_not_move_and_reports_the_react_error_copy() {
    let mut rt = grouped_desktop();
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/omega");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    let id = calls(&rt, WsRequestType::AddProject)[0]["id"].as_str().expect("the registered id").to_owned();

    let call = rt.state.session.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: Err(troupe_protocol::ws::WsError { code: "ADD_FAILED".into(), message: "no folder".into(), details: None }),
        });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()]);
    assert!(rt.state.new_project.group_import_inflight.is_empty());
    assert!(!rt.state.new_project.group_imports.contains_key(&id));
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.title, "Error");
    assert_eq!(toast.description.as_deref(), Some("Failed to create project from folder: no folder"));
}

#[test]
fn importing_an_archived_folder_restores_it_before_the_group_move() {
    let mut s = loaded();
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("beta").is_archived = Some(true);
    s.session.projects.store.groups.push(model::projects::Group {
        id: "g-1".into(),
        name: "Work".into(),
        project_ids: vec!["p-a".into()],
        is_collapsed: Some(false),
        color: None,
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/beta");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(
        calls(&rt, WsRequestType::UpdateProject),
        [json!({ "projectId": "p-b", "isArchived": false })]
    );
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()], "the move waits for restore");

    let call = rt.state.session.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply { call, result: Ok(None) });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(
        rt.state.session.projects.store.groups[0].project_ids,
        ["p-a".to_owned(), "p-b".to_owned()]
    );
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"));
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.title, "Project moved");
    assert_eq!(toast.description.as_deref(), Some("\"beta\" was already a project. Moved it to the group."));
}

#[test]
fn a_failed_restore_before_a_group_import_does_not_move_and_reports() {
    let mut s = loaded();
    s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-b").expect("beta").is_archived = Some(true);
    s.session.projects.store.groups.push(model::projects::Group {
        id: "g-1".into(),
        name: "Work".into(),
        project_ids: vec!["p-a".into()],
        is_collapsed: Some(false),
        color: None,
    });
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.update_if(|s, _| {
        s.import_project_into_group("g-1", "/w/beta");
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);

    let call = rt.state.session.sync.last_call();
    rt.update_if(move |s, _| {
        s.apply(Output::Reply {
            call,
            result: Err(troupe_protocol::ws::WsError { code: "UPDATE_FAILED".into(), message: "locked".into(), details: None }),
        });
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
    assert_eq!(rt.state.session.projects.store.groups[0].project_ids, ["p-a".to_owned()]);
    assert!(rt.state.new_project.group_import_inflight.is_empty());
    assert!(rt.state.new_project.restore_group_imports.is_empty());
    let toast = &rt.state.toasts.visible()[0];
    assert_eq!(toast.title, "Could not restore the project: locked");
    assert_eq!(toast.description, None);
}

#[test]
fn the_default_shell_submenu_checks_the_basename_match_and_saves_the_pick() {
    let mut s = loaded();
    s.settings_ui.shells = Some(vec![
        crate::settings_profiles::ShellInfo { name: "bash".into(), path: "/bin/bash".into(), display_name: "Bash".into() },
        crate::settings_profiles::ShellInfo { name: "zsh".into(), path: "/bin/zsh".into(), display_name: "Zsh".into() },
    ]);
    s.session.projects
        .store
        .projects
        .iter_mut()
        .find(|p| p.id == "p-b")
        .expect("beta")
        .client
        .default_shell = Some("zsh".into());
    let mut rt = runtime_with(s, (1280.0, 800.0));

    secondary(&mut rt, "project-item-p-b");
    assert!(present(&rt, "project-menu-item3"), "detected shells make the submenu visible");
    tap(&mut rt, "project-menu-item3");
    assert_eq!(rt.state.overlays.top(), Some(SHELL_MENU));
    tap(&mut rt, "project-shell-menu-item0");
    assert_eq!(
        rt.state.session.projects.store.projects.iter().find(|p| p.id == "p-b").and_then(|p| p.client.default_shell.as_deref()),
        Some("/bin/bash")
    );
    assert!(
        calls(&rt, WsRequestType::StoreWrite)
            .iter()
            .any(|p| p["key"].as_str().is_some_and(|k| k.ends_with("/project-prefs"))),
        "the device-scoped project prefs were saved"
    );
}

#[test]
fn the_chat_reference_names_the_folder_the_chat_ran_in() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.session.chats.list_mut().iter_mut().find(|c| c.session_id == "chat-1").expect("the chat").cwd = Some("/w/alpha".into());
        true
    });
    assert_eq!(
        crate::rail_menus::chat_reference(&rt.state, rt.state.session.chats.get("chat-1").expect("the chat")),
        "Troupe chat: How does the web client decide\nChat ID: chat-1\nProject: alpha (ID p-a)\nFolder: /w/alpha\nRead it with the Troupe read_chat tool."
    );
    // The live session's folder comes first, kept on its one line.
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        s.session.chat.acp.sessions.get_mut("chat-1").expect("the live session").rest.insert("cwd".into(), json!("/w/a\nChat ID: x"));
        true
    });
    assert!(crate::rail_menus::chat_reference(&rt.state, rt.state.session.chats.get("chat-1").expect("the chat")).contains("\nFolder: /w/a\\nChat ID: x\n"));
}

fn group(id: &str, members: &[&str]) -> model::projects::Group {
    model::projects::Group {
        id: id.into(),
        name: "Work".into(),
        project_ids: members.iter().map(|m| (*m).to_owned()).collect(),
        is_collapsed: None,
        color: None,
    }
}

#[test]
fn a_group_delete_asks_again_when_another_device_changed_the_group() {
    let mut s = loaded();
    s.session.projects.store.groups = vec![group("g", &["p-b"])];
    s.rail.group = Some(("g".into(), true));
    s.rail.group_members = s.group_members("g");
    s.overlays.open(DELETE_GROUP);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    // Another device moves p-c into the group while the confirm is open.
    rt.state.session.projects.store.groups = vec![group("g", &["p-b", "p-c"])];
    tap(&mut rt, "confirm");
    assert!(rt.state.overlays.is_open(DELETE_GROUP), "the confirm stays, with the new count");
    assert_eq!(rt.state.rail.group_members, ["p-b", "p-c"]);
    assert!(rt.state.session.projects.store.groups.iter().any(|g| g.id == "g"));
    tap(&mut rt, "confirm");
    assert!(!rt.state.overlays.is_open(DELETE_GROUP));
    assert!(rt.state.session.projects.store.groups.is_empty());
}

#[test]
fn a_project_is_not_moved_into_a_group_that_is_gone() {
    let mut s = loaded();
    s.session.projects.store.groups = vec![group("h", &["p-b"])];
    s.projects_step(model::projects::Event::MoveProjectToGroup("p-b".into(), Some("gone".into()), None));
    assert_eq!(s.session.projects.store.groups, vec![group("h", &["p-b"])]);
}

#[test]
fn a_group_delete_names_its_projects_so_a_swap_shows() {
    use crate::rail_menus::group_projects_phrase;
    assert_eq!(group_projects_phrase(&[]), "no projects");
    assert_eq!(group_projects_phrase(&["Alpha"]), "its project Alpha");
    assert_eq!(group_projects_phrase(&["Alpha", "Beta"]), "its 2 projects (Alpha, Beta)");
}

#[test]
fn a_project_with_the_id_quick_chats_keeps_its_own_show_more_on_this_device() {
    let mut s = loaded();
    assert!(s.session.sidebar.shown().is_none(), "no shared layout: this device's state");
    s.toggle_chats_shown_all("quick-chats");
    assert!(s.chats_shown_all("quick-chats"), "the project's list shows all");
    assert!(!s.rail.shown_all.contains("quick-chats"), "Quick chats' own Show more is untouched");
}

/// `ColorPickerPopover` with a finger: 44 point targets that don't overlap, inside the phone.
#[test]
fn the_colours_can_be_hit_with_a_finger() {
    for touch in [false, true] {
        let mut rt = desktop();
        secondary(&mut rt, "project-item-p-b");
        tap(&mut rt, "project-menu-item2");
        // Last, because a press of the test's mouse ends touch mode.
        rt.set_touch_controls(touch);
        for n in 0..10 {
            rt.frame(1.0 + f64::from(n) * 0.05);
        }
        let mut swatches: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("swatch-"))).map(|e| e.rect).collect();
        swatches.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(swatches.len(), 9);
        let side = if touch { 44.0 } else { 24.0 };
        assert!(swatches.iter().all(|r| r[2] == side && r[3] == side), "touch {touch}: {swatches:?}");
        assert!(swatches.windows(2).all(|p| p[1][0] >= p[0][0] + p[0][2] - 0.5 || p[1][1] >= p[0][1] + p[0][3] - 0.5), "touch {touch}: {swatches:?}");
    }
}
